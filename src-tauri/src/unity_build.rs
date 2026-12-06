//! Developer mode: rebuilds the Windows player with Unity in batch mode and follows its log.

use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TAIL_LINES: usize = 300;
pub const RESULT_TAG: &str = "PERRINN_LAUNCHER_BUILD_RESULT";

/// Unity arguments for one build. Every value is its own argument: no shell, no quoting.
/// `-forgetProjectPath` keeps build runs out of Unity Hub's project history (PERRINN project rule).
pub fn build_args(project: &Path, scene: &str, output: &Path, log: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-batchmode", "-quit", "-nographics", "-noaudio", "-forgetProjectPath", "-projectPath"]
        .iter()
        .map(OsString::from)
        .collect();
    a.push(project.as_os_str().to_owned());
    for s in ["-buildTarget", "StandaloneWindows64", "-executeMethod", crate::paths::BUILD_METHOD, "-launcherScene", scene, "-launcherOutput"] {
        a.push(s.into());
    }
    a.push(output.as_os_str().to_owned());
    a.push("-logFile".into());
    a.push(log.as_os_str().to_owned());
    a
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Starting,
    Importing,
    Compiling,
    Building,
    Shaders,
    Packaging,
    Done,
    Failed,
}

impl Phase {
    fn rank(self) -> u8 {
        match self {
            Phase::Starting => 0,
            Phase::Importing => 1,
            Phase::Compiling => 2,
            Phase::Building => 3,
            Phase::Shaders => 4,
            Phase::Packaging => 5,
            Phase::Done | Phase::Failed => 6,
        }
    }
}

/// Maps a Unity log line to a build phase. Phases only move forward (see [`BuildState::push_line`]).
pub fn phase_for_line(line: &str) -> Option<Phase> {
    if line.starts_with(RESULT_TAG) {
        if line.contains(": Succeeded") {
            return Some(Phase::Done);
        }
        if line.contains(": Failed") || line.contains(": Cancelled") {
            return Some(Phase::Failed);
        }
        return Some(Phase::Building);
    }
    if line.contains("Scripts have compiler errors") || line.contains("Aborting batchmode due to failure") {
        return Some(Phase::Failed);
    }
    if line.contains("Compiling shader") || line.contains("Compiled shader") {
        return Some(Phase::Shaders);
    }
    if line.contains("Packaging assets") || line.contains("Creating streaming asset") || line.contains("Writing asset files") {
        return Some(Phase::Packaging);
    }
    if line.contains("- Starting script compilation") || line.contains("Compiling assemblies") || line.contains("ScriptCompilation") {
        return Some(Phase::Compiling);
    }
    if line.contains("Start importing") || line.contains("Refreshing native plugins") || line.starts_with("Refresh:") {
        return Some(Phase::Importing);
    }
    None
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildStatus {
    pub running: bool,
    pub track: Option<String>,
    pub phase: Phase,
    pub elapsed_secs: u64,
    pub log_path: Option<PathBuf>,
    pub lines: Vec<String>,
    /// Plain-language outcome of the last build, if any.
    pub message: Option<String>,
    pub ok: Option<bool>,
}

pub struct BuildState {
    pub running: bool,
    pub track: Option<String>,
    pub phase: Phase,
    pub started: Option<Instant>,
    pub finished_after: Option<Duration>,
    pub log_path: Option<PathBuf>,
    pub tail: VecDeque<String>,
    pub message: Option<String>,
    pub ok: Option<bool>,
    pub child: Option<Child>,
    pub cancel: bool,
}

impl Default for BuildState {
    fn default() -> Self {
        BuildState {
            running: false,
            track: None,
            phase: Phase::Starting,
            started: None,
            finished_after: None,
            log_path: None,
            tail: VecDeque::new(),
            message: None,
            ok: None,
            child: None,
            cancel: false,
        }
    }
}

impl BuildState {
    pub fn push_line(&mut self, line: &str) {
        if let Some(p) = phase_for_line(line) {
            if p.rank() >= self.phase.rank() {
                self.phase = p;
            }
        }
        if self.tail.len() >= TAIL_LINES {
            self.tail.pop_front();
        }
        self.tail.push_back(line.to_string());
    }

    pub fn status(&self) -> BuildStatus {
        let elapsed = match (self.finished_after, self.started) {
            (Some(d), _) => d,
            (None, Some(s)) => s.elapsed(),
            _ => Duration::ZERO,
        };
        BuildStatus {
            running: self.running,
            track: self.track.clone(),
            phase: self.phase,
            elapsed_secs: elapsed.as_secs(),
            log_path: self.log_path.clone(),
            lines: self.tail.iter().cloned().collect(),
            message: self.message.clone(),
            ok: self.ok,
        }
    }
}

/// Reads new complete lines appended to a log file since `offset`.
pub fn read_new_lines(path: &Path, offset: &mut u64, partial: &mut String) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut file) = std::fs::File::open(path) else { return out };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return out };
    if len < *offset {
        *offset = 0; // log was replaced
        partial.clear();
    }
    if file.seek(SeekFrom::Start(*offset)).is_err() {
        return out;
    }
    let mut buf = Vec::new();
    if file.take(4 * 1024 * 1024).read_to_end(&mut buf).is_err() {
        return out;
    }
    *offset += buf.len() as u64;
    partial.push_str(&String::from_utf8_lossy(&buf));
    while let Some(i) = partial.find('\n') {
        let line = partial[..i].trim_end_matches('\r').to_string();
        partial.drain(..=i);
        out.push(line);
    }
    out
}

pub struct BuildJob {
    pub unity: PathBuf,
    pub project: PathBuf,
    pub track: String,
    pub scene: String,
    pub output: PathBuf,
    pub exe: PathBuf,
    pub unity_version: String,
}

/// Starts Unity and follows the log on a background thread. `on_success` runs after the build
/// stamp is written (used to start the game straight away).
pub fn start(
    state: Arc<Mutex<BuildState>>,
    job: BuildJob,
    on_success: Box<dyn FnOnce(PathBuf) + Send>,
) -> Result<(), String> {
    std::fs::create_dir_all(&job.output).map_err(|e| format!("Could not create the build folder: {e}"))?;
    let log = job.output.with_file_name(format!("{}-build.log", job.track));
    let _ = std::fs::remove_file(&log);
    let mut cmd = Command::new(&job.unity);
    cmd.args(build_args(&job.project, &job.scene, &job.output, &log));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().map_err(|e| format!("Could not start Unity: {e}"))?;
    {
        let mut s = state.lock().unwrap();
        *s = BuildState {
            running: true,
            track: Some(job.track.clone()),
            started: Some(Instant::now()),
            log_path: Some(log.clone()),
            child: Some(child),
            ..Default::default()
        };
    }
    std::thread::spawn(move || follow(state, job, log, on_success));
    Ok(())
}

fn follow(state: Arc<Mutex<BuildState>>, job: BuildJob, log: PathBuf, on_success: Box<dyn FnOnce(PathBuf) + Send>) {
    let mut offset = 0u64;
    let mut partial = String::new();
    let exit = loop {
        std::thread::sleep(Duration::from_millis(400));
        let lines = read_new_lines(&log, &mut offset, &mut partial);
        let mut s = state.lock().unwrap();
        for l in &lines {
            s.push_line(l);
        }
        let done = match s.child.as_mut().map(|c| c.try_wait()) {
            Some(Ok(Some(status))) => Some(status.code()),
            Some(Ok(None)) => None,
            Some(Err(_)) | None => Some(None),
        };
        if let Some(code) = done {
            break code;
        }
    };
    for l in read_new_lines(&log, &mut offset, &mut partial) {
        state.lock().unwrap().push_line(&l);
    }

    let mut s = state.lock().unwrap();
    s.child = None;
    s.running = false;
    s.finished_after = s.started.map(|t| t.elapsed());
    let succeeded = exit == Some(0) && job.exe.is_file() && s.phase == Phase::Done;
    if s.cancel {
        s.phase = Phase::Failed;
        s.ok = Some(false);
        s.message = Some("Build stopped.".into());
        return;
    }
    if !succeeded {
        s.phase = Phase::Failed;
        s.ok = Some(false);
        let reason = if s.tail.iter().any(|l| l.contains("Scripts have compiler errors")) {
            "the project has script errors"
        } else if s.tail.iter().any(|l| l.contains("another Unity instance is running")) {
            "the project is open in another Unity Editor"
        } else {
            "see the build log"
        };
        s.message = Some(format!("Build failed: {reason}."));
        return;
    }
    drop(s);

    // Fingerprint after the build: Unity may touch project files while importing.
    let stamp = crate::fingerprint::compute(&job.project, &job.scene, &job.unity_version).map(|fp| {
        crate::fingerprint::BuildStamp {
            fingerprint: fp.hash,
            scene: job.scene.clone(),
            unity_version: job.unity_version.clone(),
            recipe: crate::fingerprint::BUILD_RECIPE,
            files: fp.files,
            built_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        }
    });
    let mut s = state.lock().unwrap();
    match stamp.and_then(|st| crate::fingerprint::write_stamp(&job.output, &st)) {
        Ok(()) => {
            s.ok = Some(true);
            s.message = Some("Build finished.".into());
            drop(s);
            on_success(job.exe);
        }
        Err(e) => {
            s.ok = Some(false);
            s.message = Some(format!("Build finished but could not be recorded: {e}"));
        }
    }
}

pub fn cancel(state: &Arc<Mutex<BuildState>>) {
    let mut s = state.lock().unwrap();
    s.cancel = true;
    if let Some(child) = s.child.as_mut() {
        let _ = child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_are_separate_values() {
        let a = build_args(
            Path::new(r"C:\PERRINN\project 424"),
            "Assets/Scenes/424 Le Mans Scene.unity",
            Path::new(r"C:\PERRINN\project 424\Builds\Launcher\le-mans"),
            Path::new(r"C:\PERRINN\project 424\Builds\Launcher\le-mans-build.log"),
        );
        let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let after = |flag: &str| s[s.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("-projectPath"), r"C:\PERRINN\project 424");
        assert_eq!(after("-executeMethod"), "Perrinn424.Launcher.Editor.LauncherBuild.BuildWindows");
        assert_eq!(after("-launcherScene"), "Assets/Scenes/424 Le Mans Scene.unity");
        assert_eq!(after("-buildTarget"), "StandaloneWindows64");
        assert!(s.contains(&"-batchmode".to_string()) && s.contains(&"-quit".to_string()));
        assert!(s.contains(&"-forgetProjectPath".to_string()));
        assert!(!s.iter().any(|x| x == "-useHub" || x == "-hubIPC"));
    }

    #[test]
    fn phases_move_forward_only() {
        let mut st = BuildState::default();
        st.push_line("Start importing Assets/Car.cs using Guid(…)");
        assert_eq!(st.phase, Phase::Importing);
        st.push_line("PERRINN_LAUNCHER_BUILD_RESULT: Building Assets/Scenes/x.unity to C:\\b\\Project 424.exe");
        assert_eq!(st.phase, Phase::Building);
        st.push_line("Compiling shader \"Standard\" pass \"FORWARD\" (vp)");
        assert_eq!(st.phase, Phase::Shaders);
        st.push_line("Start importing late.asset");
        assert_eq!(st.phase, Phase::Shaders, "does not go back");
        st.push_line("PERRINN_LAUNCHER_BUILD_RESULT: Succeeded; errors 0; size 1 bytes; time 9s; exe x");
        assert_eq!(st.phase, Phase::Done);
    }

    #[test]
    fn failure_lines() {
        assert_eq!(phase_for_line("Scripts have compiler errors."), Some(Phase::Failed));
        assert_eq!(phase_for_line("PERRINN_LAUNCHER_BUILD_RESULT: Failed: Scene not found"), Some(Phase::Failed));
        assert_eq!(phase_for_line("Hello"), None);
    }

    #[test]
    fn tail_is_bounded() {
        let mut st = BuildState::default();
        for i in 0..(TAIL_LINES + 50) {
            st.push_line(&format!("line {i}"));
        }
        assert_eq!(st.tail.len(), TAIL_LINES);
        assert_eq!(st.tail.back().unwrap(), &format!("line {}", TAIL_LINES + 49));
    }

    #[test]
    fn reads_only_complete_new_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("b.log");
        let (mut off, mut part) = (0u64, String::new());
        assert!(read_new_lines(&log, &mut off, &mut part).is_empty(), "no file yet");
        std::fs::write(&log, "one\r\ntwo\nthr").unwrap();
        assert_eq!(read_new_lines(&log, &mut off, &mut part), vec!["one", "two"]);
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"ee\n").unwrap();
        assert_eq!(read_new_lines(&log, &mut off, &mut part), vec!["three"]);
    }
}
