//! Checks every path the launcher uses before it runs or reads anything.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// A Unity Windows player that passed the checks in [`inspect_player`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerInfo {
    pub exe: PathBuf,
    pub data_dir: PathBuf,
    /// From `<Name>_Data/app.info`: line 1 company, line 2 product. Used for PlayerPrefs and logs.
    pub company: String,
    pub product: String,
    /// Circuit the build starts on, when it can be read from the build.
    pub track: Option<&'static str>,
}

/// Validates a file chosen as the game: an existing `.exe` next to a Unity `<Name>_Data` folder
/// and `UnityPlayer.dll`. Shortcuts, scripts and other programs are refused.
pub fn inspect_player(exe: &Path) -> Result<PlayerInfo, String> {
    if !exe.is_absolute() {
        return Err("Choose the game file with Browse.".into());
    }
    let ext_ok = exe.extension().map_or(false, |e| e.eq_ignore_ascii_case("exe"));
    if !ext_ok {
        return Err("The game file must be an .exe file.".into());
    }
    let meta = std::fs::metadata(exe).map_err(|_| "The game file was not found.".to_string())?;
    if !meta.is_file() {
        return Err("The game file was not found.".into());
    }
    let dir = exe.parent().ok_or("The game file has no folder.")?;
    let stem = exe.file_stem().and_then(|s| s.to_str()).ok_or("The game file name is not valid.")?;
    let data_dir = dir.join(format!("{stem}_Data"));
    if !data_dir.is_dir() || !dir.join("UnityPlayer.dll").is_file() {
        return Err(format!(
            "This is not a Unity game build: {stem}_Data and UnityPlayer.dll must be next to the .exe."
        ));
    }
    let (company, product) = read_app_info(&data_dir)?;
    Ok(PlayerInfo {
        exe: exe.to_path_buf(),
        track: crate::tracks::detect_in_player(&data_dir),
        data_dir,
        company,
        product,
    })
}

/// Reads `app.info` (two lines: company, product) written by Unity into every player build.
pub fn read_app_info(data_dir: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(data_dir.join("app.info"))
        .map_err(|_| "The build has no app.info file.".to_string())?;
    let mut lines = text.lines().map(str::trim);
    let company = lines.next().unwrap_or_default().to_string();
    let product = lines.next().unwrap_or_default().to_string();
    crate::prefs::registry_path(&company, &product).map_err(|_| "The build's app.info is not valid.".to_string())?;
    Ok((company, product))
}

/// A Unity project that passed the checks in [`inspect_project`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub dir: PathBuf,
    pub unity_version: String,
    pub company: String,
    pub product: String,
    pub tracks: Vec<&'static str>,
    pub has_build_script: bool,
}

/// Path of the launcher build script inside the Unity project (see README).
pub const BUILD_SCRIPT: &str = "Assets/Editor/Launcher/LauncherBuild.cs";
pub const BUILD_METHOD: &str = "Perrinn424.Launcher.Editor.LauncherBuild.BuildWindows";

pub fn inspect_project(dir: &Path) -> Result<ProjectInfo, String> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("The project folder was not found.".into());
    }
    if !dir.join("Assets").is_dir() {
        return Err("This folder is not a Unity project: it has no Assets folder.".into());
    }
    let version_text = std::fs::read_to_string(dir.join("ProjectSettings/ProjectVersion.txt"))
        .map_err(|_| "This folder is not a Unity project: ProjectSettings/ProjectVersion.txt is missing.".to_string())?;
    let unity_version = parse_editor_version(&version_text).ok_or("ProjectVersion.txt has no editor version.")?;
    let settings = std::fs::read_to_string(dir.join("ProjectSettings/ProjectSettings.asset")).unwrap_or_default();
    let company = yaml_value(&settings, "companyName").unwrap_or_else(|| "DefaultCompany".into());
    let product = yaml_value(&settings, "productName").unwrap_or_else(|| "Project".into());
    let tracks = crate::tracks::available_in_project(dir);
    if tracks.is_empty() {
        return Err("No PERRINN 424 circuit scenes were found in this project.".into());
    }
    Ok(ProjectInfo {
        dir: dir.to_path_buf(),
        unity_version,
        company,
        product,
        tracks,
        has_build_script: dir.join(BUILD_SCRIPT).is_file(),
    })
}

/// Unity versions look like `2021.3.45f2`. Anything else is refused, as the value becomes part of a path.
pub fn parse_editor_version(text: &str) -> Option<String> {
    let v = yaml_value(text, "m_EditorVersion")?;
    let ok = !v.is_empty()
        && v.len() <= 32
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        && v.chars().next().map_or(false, |c| c.is_ascii_digit());
    ok.then_some(v)
}

fn yaml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(key)?.strip_prefix(':')?;
        Some(rest.trim().to_string())
    })
}

/// Where Unity Hub keeps editors, most likely first. Hub stores a custom install folder in
/// `%APPDATA%\UnityHub\secondaryInstallPath.json` and older/located editors in `editors-v2.json`.
pub fn editor_candidates(version: &str, appdata: Option<&Path>, program_files: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = appdata {
        let hub = appdata.join("UnityHub");
        if let Ok(text) = std::fs::read_to_string(hub.join("secondaryInstallPath.json")) {
            if let Ok(serde_json::Value::String(dir)) = serde_json::from_str::<serde_json::Value>(&text) {
                if !dir.is_empty() {
                    out.push(PathBuf::from(dir).join(version).join("Editor").join("Unity.exe"));
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(hub.join("editors-v2.json")) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                collect_editor_paths(&json, version, &mut out);
            }
        }
    }
    for pf in program_files {
        out.push(pf.join("Unity").join("Hub").join("Editor").join(version).join("Editor").join("Unity.exe"));
        out.push(pf.join("Unity ".to_string() + version).join("Editor").join("Unity.exe"));
    }
    out.dedup();
    out
}

fn collect_editor_paths(value: &serde_json::Value, version: &str, out: &mut Vec<PathBuf>) {
    match value {
        serde_json::Value::String(s) if s.contains(version) && s.to_ascii_lowercase().ends_with("unity.exe") => {
            out.push(PathBuf::from(s))
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| collect_editor_paths(v, version, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| collect_editor_paths(v, version, out)),
        _ => {}
    }
}

/// The first candidate that exists and is named Unity.exe.
pub fn find_editor(version: &str) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let mut pf = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(p) = std::env::var_os(var) {
            pf.push(PathBuf::from(p));
        }
    }
    editor_candidates(version, appdata.as_deref(), &pf).into_iter().find(|p| {
        p.is_file() && p.file_name().map_or(false, |n| n.eq_ignore_ascii_case("Unity.exe"))
    })
}

/// True while a Unity Editor has the project open (it holds `Temp/UnityLockfile` exclusively).
pub fn project_open_in_editor(project: &Path) -> bool {
    let lock = project.join("Temp").join("UnityLockfile");
    if !lock.is_file() {
        return false;
    }
    std::fs::OpenOptions::new().write(true).open(&lock).is_err()
}

/// Folder with `Player.log`: `%USERPROFILE%\AppData\LocalLow\<company>\<product>`.
pub fn player_log_dir(company: &str, product: &str) -> Option<PathBuf> {
    crate::prefs::registry_path(company, product).ok()?;
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join("AppData").join("LocalLow").join(company).join(product))
}

/// RACE Insight's installed program, if present (per-user install first, then all-users).
pub fn find_race_insight() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs").join("RACE Insight").join("RACE Insight.exe"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("RACE Insight").join("RACE Insight.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Output folder for a developer build of one circuit: `<project>\Builds\Launcher\<track>`.
/// `Builds/` is ignored by the PERRINN project's .gitignore.
pub fn build_dir(project: &Path, track_id: &str) -> Result<PathBuf, String> {
    if !track_id.chars().all(|c| c.is_ascii_lowercase() || c == '-') || crate::tracks::find(track_id).is_none() {
        return Err(format!("Unknown track: {track_id}"));
    }
    Ok(project.join("Builds").join("Launcher").join(track_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_player(dir: &Path, name: &str, app_info: &str) -> PathBuf {
        let exe = dir.join(format!("{name}.exe"));
        std::fs::write(&exe, b"MZ").unwrap();
        std::fs::write(dir.join("UnityPlayer.dll"), b"MZ").unwrap();
        let data = dir.join(format!("{name}_Data"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("app.info"), app_info).unwrap();
        exe
    }

    #[test]
    fn accepts_a_unity_player_and_reads_app_info() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake_player(dir.path(), "Project 424", "Perrinn\nProject 424");
        let info = inspect_player(&exe).unwrap();
        assert_eq!(info.company, "Perrinn");
        assert_eq!(info.product, "Project 424");
        assert_eq!(info.track, None);
    }

    #[test]
    fn refuses_non_players() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        assert!(inspect_player(Path::new("Project 424.exe")).is_err(), "relative path");
        assert!(inspect_player(&p.join("missing.exe")).is_err(), "missing file");
        std::fs::write(p.join("run.bat"), "echo").unwrap();
        assert!(inspect_player(&p.join("run.bat")).is_err(), "not an exe");
        std::fs::write(p.join("notepad.exe"), b"MZ").unwrap();
        assert!(inspect_player(&p.join("notepad.exe")).is_err(), "no Unity data folder");
        let exe = fake_player(p, "Bad", "Perrinn\n..\\..\\Microsoft");
        assert!(inspect_player(&exe).is_err(), "bad app.info");
    }

    #[test]
    fn parses_editor_version_safely() {
        assert_eq!(
            parse_editor_version("m_EditorVersion: 2021.3.45f2\nm_EditorVersionWithRevision: x").as_deref(),
            Some("2021.3.45f2")
        );
        assert_eq!(parse_editor_version("m_EditorVersion: ..\\..\\evil"), None);
        assert_eq!(parse_editor_version("nothing here"), None);
    }

    #[test]
    fn inspects_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        assert!(inspect_project(p).is_err());
        std::fs::create_dir_all(p.join("Assets/Scenes")).unwrap();
        std::fs::create_dir_all(p.join("ProjectSettings")).unwrap();
        std::fs::write(p.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 2021.3.45f2\n").unwrap();
        std::fs::write(p.join("ProjectSettings/ProjectSettings.asset"), "  companyName: Perrinn\n  productName: Project 424\n").unwrap();
        assert!(inspect_project(p).is_err(), "no scenes yet");
        std::fs::write(p.join("Assets/Scenes/424 Nordschleife Scene.unity"), "x").unwrap();
        let info = inspect_project(p).unwrap();
        assert_eq!(info.unity_version, "2021.3.45f2");
        assert_eq!((info.company.as_str(), info.product.as_str()), ("Perrinn", "Project 424"));
        assert_eq!(info.tracks, vec!["nordschleife"]);
        assert!(!info.has_build_script);
    }

    #[test]
    fn editor_candidates_use_hub_files_and_program_files() {
        let dir = tempfile::tempdir().unwrap();
        let hub = dir.path().join("UnityHub");
        std::fs::create_dir_all(&hub).unwrap();
        std::fs::write(hub.join("secondaryInstallPath.json"), r#""E:\\Editors""#).unwrap();
        std::fs::write(
            hub.join("editors-v2.json"),
            r#"{"schema_version":"v2","data":[{"version":"2021.3.45f2","location":["F:\\Old\\2021.3.45f2\\Editor\\Unity.exe"]}]}"#,
        )
        .unwrap();
        let c = editor_candidates("2021.3.45f2", Some(dir.path()), &[PathBuf::from(r"C:\Program Files")]);
        assert_eq!(c[0], PathBuf::from(r"E:\Editors\2021.3.45f2\Editor\Unity.exe"));
        assert_eq!(c[1], PathBuf::from(r"F:\Old\2021.3.45f2\Editor\Unity.exe"));
        assert!(c.contains(&PathBuf::from(r"C:\Program Files\Unity\Hub\Editor\2021.3.45f2\Editor\Unity.exe")));
    }

    #[test]
    fn build_dir_only_for_known_tracks() {
        let p = Path::new(r"C:\PERRINN\project-424-unity");
        assert_eq!(build_dir(p, "le-mans").unwrap(), p.join(r"Builds\Launcher\le-mans"));
        assert!(build_dir(p, "../x").is_err());
        assert!(build_dir(p, "monaco").is_err());
    }

    #[test]
    fn unlocked_project_is_not_open() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!project_open_in_editor(dir.path()));
        std::fs::create_dir_all(dir.path().join("Temp")).unwrap();
        std::fs::write(dir.path().join("Temp/UnityLockfile"), "").unwrap();
        assert!(!project_open_in_editor(dir.path()), "stale lock file left by a crashed Editor");
    }
}
