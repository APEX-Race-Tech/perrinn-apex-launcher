//! Keeps a local copy of the PERRINN 424 Unity project up to date with its GitHub repository.
//!
//! Rules:
//! - Fetch by URL into FETCH_HEAD; remotes and other branches of the project are not changed.
//! - Apply only as a fast-forward of the checked-out branch, only with no local edits to tracked
//!   files and no local commits. Anything else stops with a message; nothing is discarded.
//! - Never push.
//! - git runs with an argument list (no shell) and with terminal prompts turned off.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the game comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRepo {
    /// `https://github.com/<owner>/<repo>` or the same with `.git`.
    pub url: String,
    pub branch: String,
}

/// APEX Race Tech's fork carries the Live Link changes until they are merged upstream
/// (https://github.com/NicoPerrin424/project-424-unity/pull/1).
pub const DEFAULT_URL: &str = "https://github.com/APEX-Race-Tech/project-424-unity.git";
pub const DEFAULT_BRANCH: &str = "race-insight-live-link";

impl Default for GameRepo {
    fn default() -> Self {
        GameRepo { url: DEFAULT_URL.into(), branch: DEFAULT_BRANCH.into() }
    }
}

impl GameRepo {
    pub fn validate(&self) -> Result<(), String> {
        validate_url(&self.url)?;
        validate_branch(&self.branch)
    }
}

/// Only public GitHub HTTPS repository URLs: no other hosts, credentials, ports, paths or options.
pub fn validate_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .ok_or("The game repository must be an https://github.com/ address.")?;
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut parts = rest.split('/');
    let (owner, repo) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let owner_ok = (1..=39).contains(&owner.len())
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !owner.starts_with('-');
    let repo_ok = (1..=100).contains(&repo.len())
        && repo.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && repo != "."
        && repo != "..";
    if parts.next().is_some() || !owner_ok || !repo_ok {
        return Err("The game repository address is not valid.".into());
    }
    Ok(())
}

/// Branch names a user may pick: letters, digits, `-`, `_`, `.`, `/`; no option-like or relative names.
pub fn validate_branch(branch: &str) -> Result<(), String> {
    let ok = (1..=100).contains(&branch.len())
        && branch.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.ends_with(".lock");
    if ok { Ok(()) } else { Err("The branch name is not valid.".into()) }
}

fn git_command() -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GCM_INTERACTIVE", "never");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Runs git in `dir` and returns trimmed stdout, or stderr as the error.
pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("Git is not installed or could not start ({e}). Install Git for Windows."))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("git {} failed.", args.first().unwrap_or(&"")) } else { err })
    }
}

pub fn git_available() -> bool {
    git_command().arg("--version").output().map_or(false, |o| o.status.success())
}

/// Parses `git rev-list --left-right --count HEAD...FETCH_HEAD` output: "<ahead>\t<behind>".
pub fn parse_counts(text: &str) -> Option<(u32, u32)> {
    let mut it = text.split_whitespace();
    let ahead = it.next()?.parse().ok()?;
    let behind = it.next()?.parse().ok()?;
    Some((ahead, behind))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// New commits in the repository that the project does not have.
    pub behind: u32,
    /// Local commits the repository does not have.
    pub ahead: u32,
    /// Tracked files changed locally.
    pub dirty: bool,
    pub branch: String,
    /// Subjects of up to 5 newest incoming commits, newest first.
    pub incoming: Vec<String>,
    /// True when Update can fast-forward safely.
    pub can_apply: bool,
    /// Why Update is not possible, in plain words.
    pub blocked: Option<String>,
}

pub fn is_repository(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// Fetches the configured branch and compares it with the project. Changes nothing in the project.
pub fn check(dir: &Path, repo: &GameRepo) -> Result<UpdateCheck, String> {
    repo.validate()?;
    if !is_repository(dir) {
        return Err("This project folder is not a Git checkout, so it cannot be updated.".into());
    }
    git(dir, &["fetch", "--quiet", "--no-tags", "--no-recurse-submodules", &repo.url, &repo.branch])
        .map_err(|e| format!("Could not reach the game repository: {e}"))?;
    let (ahead, behind) = parse_counts(&git(dir, &["rev-list", "--left-right", "--count", "HEAD...FETCH_HEAD"])?)
        .ok_or("Could not compare the project with the repository.")?;
    let dirty = !git(dir, &["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    let branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let incoming = if behind > 0 {
        git(dir, &["log", "--format=%s", "-n", "5", "HEAD..FETCH_HEAD"])?.lines().map(str::to_string).collect()
    } else {
        Vec::new()
    };
    let blocked = if behind == 0 {
        None
    } else if branch == "HEAD" {
        Some("The project is not on a branch. Check out a branch first.".to_string())
    } else if dirty {
        Some("The project has unsaved changes to its files. Commit or undo them first.".to_string())
    } else if ahead > 0 {
        Some(format!(
            "The project has {ahead} local commit{} that the repository does not have. Update it yourself (for example rebase), then try again.",
            if ahead == 1 { "" } else { "s" }
        ))
    } else {
        None
    };
    Ok(UpdateCheck { behind, ahead, dirty, branch, incoming, can_apply: behind > 0 && blocked.is_none(), blocked })
}

/// Fast-forwards the checked-out branch to the repository. Returns the number of new commits.
pub fn apply(dir: &Path, repo: &GameRepo) -> Result<u32, String> {
    let c = check(dir, repo)?;
    if c.behind == 0 {
        return Ok(0);
    }
    if let Some(why) = c.blocked {
        return Err(why);
    }
    git(dir, &["merge", "--ff-only", "--quiet", "FETCH_HEAD"]).map_err(|e| format!("Update stopped, nothing was changed: {e}"))?;
    Ok(c.behind)
}

/// Arguments for a first download of the game project.
pub fn clone_args(repo: &GameRepo, target: &Path) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> =
        ["clone", "--progress", "--single-branch", "--no-tags", "--branch"].iter().map(Into::into).collect();
    a.push(repo.branch.clone().into());
    a.push("--".into());
    a.push(repo.url.clone().into());
    a.push(target.as_os_str().to_owned());
    a
}

/// Starts `git clone`; the caller follows stderr for progress.
pub fn spawn_clone(repo: &GameRepo, target: &Path) -> Result<std::process::Child, String> {
    repo.validate()?;
    if target.exists() && std::fs::read_dir(target).map_or(true, |mut d| d.next().is_some()) {
        return Err("Choose an empty folder for the game.".into());
    }
    git_command()
        .args(clone_args(repo, target))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Git is not installed or could not start ({e}). Install Git for Windows."))
}

const BUILD_SCRIPT: &str = include_str!("../unity/LauncherBuild.cs");
const BUILD_SCRIPT_META: &str = include_str!("../unity/LauncherBuild.cs.meta");
const BUILD_FOLDER_META: &str = include_str!("../unity/Launcher.meta");
const EXCLUDE_LINE: &str = "/Assets/Editor/Launcher/";

/// Adds the launcher's Unity build script to a project that does not have it, and keeps it out of
/// Git's status through `.git/info/exclude` (local only; nothing is committed or pushed).
pub fn install_build_script(project: &Path) -> Result<bool, String> {
    let dir = project.join("Assets").join("Editor").join("Launcher");
    let file = dir.join("LauncherBuild.cs");
    if file.is_file() {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&file, BUILD_SCRIPT).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("LauncherBuild.cs.meta"), BUILD_SCRIPT_META).map_err(|e| e.to_string())?;
    let folder_meta = project.join("Assets").join("Editor").join("Launcher.meta");
    if !folder_meta.exists() {
        std::fs::write(&folder_meta, BUILD_FOLDER_META).map_err(|e| e.to_string())?;
    }
    let info = project.join(".git").join("info");
    if info.is_dir() {
        let exclude = info.join("exclude");
        let text = std::fs::read_to_string(&exclude).unwrap_or_default();
        if !text.lines().any(|l| l.trim() == EXCLUDE_LINE) {
            let mut next = text;
            if !next.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(EXCLUDE_LINE);
            next.push('\n');
            next.push_str("/Assets/Editor/Launcher.meta\n");
            std::fs::write(&exclude, next).map_err(|e| e.to_string())?;
        }
    }
    Ok(true)
}

/// Default folder for a downloaded game project: `%LOCALAPPDATA%\PERRINN APEX Launcher\project-424-unity`.
pub fn default_clone_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("PERRINN APEX Launcher").join("project-424-unity"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_rules() {
        assert!(validate_url("https://github.com/APEX-Race-Tech/project-424-unity.git").is_ok());
        assert!(validate_url("https://github.com/NicoPerrin424/project-424-unity").is_ok());
        for bad in [
            "http://github.com/a/b",
            "https://gitlab.com/a/b",
            "https://user:pw@github.com/a/b",
            "https://github.com/a/b/c",
            "https://github.com/a",
            "https://github.com/-a/b",
            "https://github.com/a/..",
            "https://github.com/a/b;rm",
            "file:///C:/x",
            "--upload-pack=evil",
        ] {
            assert!(validate_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn branch_rules() {
        for ok in ["master", "race-insight-live-link", "release/1.2", "v1_2"] {
            assert!(validate_branch(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-f", "--upload-pack=x", "a..b", "a b", "/x", "x/", "x.lock", "a//b", ".hidden", "a;b"] {
            assert!(validate_branch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn counts() {
        assert_eq!(parse_counts("0\t12"), Some((0, 12)));
        assert_eq!(parse_counts("3 0\n"), Some((3, 0)));
        assert_eq!(parse_counts("x"), None);
    }

    #[test]
    fn clone_args_keep_values_separate() {
        let repo = GameRepo::default();
        let a: Vec<String> = clone_args(&repo, Path::new(r"C:\Games\project 424"))
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        let i = a.iter().position(|x| x == "--").unwrap();
        assert_eq!(a[i + 1], DEFAULT_URL);
        assert_eq!(a[i + 2], r"C:\Games\project 424");
        assert_eq!(a[a.iter().position(|x| x == "--branch").unwrap() + 1], DEFAULT_BRANCH);
    }

    fn run(dir: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn commit(dir: &Path, file: &str, text: &str, msg: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        run(dir, &["add", "."]);
        run(dir, &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", msg]);
    }

    /// Checks and updates through a local repository standing in for GitHub.
    /// `check`/`apply` take a URL; for this test the URL rule is bypassed by fetching from a path.
    #[test]
    fn fast_forward_only_and_never_discards() {
        if !git_available() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let upstream = root.path().join("upstream");
        let local = root.path().join("local");
        std::fs::create_dir_all(&upstream).unwrap();
        run(&upstream, &["init", "-q", "-b", "main"]);
        commit(&upstream, "a.txt", "1", "first");
        run(root.path(), &["clone", "-q", upstream.to_str().unwrap(), local.to_str().unwrap()]);
        commit(&upstream, "a.txt", "2", "second");
        commit(&upstream, "b.txt", "x", "third");

        let fetch = |dir: &Path| run(dir, &["fetch", "-q", upstream.to_str().unwrap(), "main"]);
        fetch(&local);
        let counts = parse_counts(&git(&local, &["rev-list", "--left-right", "--count", "HEAD...FETCH_HEAD"]).unwrap()).unwrap();
        assert_eq!(counts, (0, 2));

        // Local edit to a tracked file: a fast-forward would be refused by our rule.
        std::fs::write(local.join("a.txt"), "mine").unwrap();
        assert!(!git(&local, &["status", "--porcelain", "--untracked-files=no"]).unwrap().is_empty());
        run(&local, &["checkout", "-q", "--", "a.txt"]);

        // Fast-forward works and brings both commits.
        run(&local, &["merge", "--ff-only", "-q", "FETCH_HEAD"]);
        assert_eq!(std::fs::read_to_string(local.join("a.txt")).unwrap(), "2");

        // A local commit plus a new upstream commit: --ff-only refuses and leaves the local commit.
        commit(&local, "c.txt", "local", "local work");
        commit(&upstream, "d.txt", "up", "fourth");
        fetch(&local);
        let counts = parse_counts(&git(&local, &["rev-list", "--left-right", "--count", "HEAD...FETCH_HEAD"]).unwrap()).unwrap();
        assert_eq!(counts, (1, 1));
        assert!(git(&local, &["merge", "--ff-only", "-q", "FETCH_HEAD"]).is_err());
        assert!(local.join("c.txt").is_file());
    }

    #[test]
    fn installs_build_script_once_and_excludes_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir_all(p.join(".git/info")).unwrap();
        std::fs::write(p.join(".git/info/exclude"), "# git ls-files --others --exclude-from=.git/info/exclude").unwrap();
        assert!(install_build_script(p).unwrap());
        assert!(p.join("Assets/Editor/Launcher/LauncherBuild.cs").is_file());
        assert!(p.join("Assets/Editor/Launcher/LauncherBuild.cs.meta").is_file());
        let exclude = std::fs::read_to_string(p.join(".git/info/exclude")).unwrap();
        assert!(exclude.lines().any(|l| l == EXCLUDE_LINE));
        assert!(!install_build_script(p).unwrap(), "second call does nothing");
        assert_eq!(std::fs::read_to_string(p.join(".git/info/exclude")).unwrap().matches(EXCLUDE_LINE).count(), 1);
    }

    #[test]
    fn embedded_script_matches_build_method() {
        assert!(BUILD_SCRIPT.contains("namespace Perrinn424.Launcher.Editor"));
        assert!(BUILD_SCRIPT.contains("public static void BuildWindows()"));
        assert!(crate::paths::BUILD_METHOD.ends_with("LauncherBuild.BuildWindows"));
    }
}

/// Checks a real clone against GitHub. Run by hand:
/// `set LAUNCHER_LIVE_REPO=<clone>` then `cargo test live_check -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn live_check() {
        let dir = std::path::PathBuf::from(std::env::var("LAUNCHER_LIVE_REPO").expect("LAUNCHER_LIVE_REPO"));
        let result = super::check(&dir, &super::GameRepo::default());
        println!("{result:?}");
        assert!(result.is_ok());
    }
}
