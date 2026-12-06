//! Finding RACE Insight and starting it in the background so it records the session.
//!
//! The installed program is found through the install folder its installer records in the
//! registry (`InstallLocation` under [`INSTALL_KEY`], per-user first, then all-users), and
//! otherwise in the default install folders. Only an existing `RACE Insight.exe` in an absolute
//! folder is accepted. It is started directly (no shell) with [`BACKGROUND_ARGS`], detached,
//! never waited on, and left running when the launcher closes.

use std::path::{Path, PathBuf};

pub const EXE_NAME: &str = "RACE Insight.exe";
/// Registry key written by the RACE Insight installer (HKCU for a per-user install, HKLM for all users).
pub const INSTALL_KEY: &str = r"Software\5b6e3a16-fb38-5bd8-a6b8-0aaeccac286f";
pub const INSTALL_VALUE: &str = "InstallLocation";
/// RACE Insight starts with no window, shows its tray icon and records the run.
/// A second start while it is running only turns recording on.
pub const BACKGROUND_ARGS: &[&str] = &["--background"];
/// Page shown when RACE Insight is not installed.
pub const PRODUCT_PAGE: &str = "https://apexracetech.in/race-insight";

/// Turns a registry `InstallLocation` value into the program path, or says why it is not usable.
/// The file itself is not checked here.
pub fn exe_from_install_location(value: &str) -> Result<PathBuf, String> {
    if value.chars().any(|c| c == '"' || c.is_control()) {
        return Err("contains quotes or control characters".into());
    }
    let value = value.trim();
    if value.is_empty() {
        return Err("empty".into());
    }
    let dir = Path::new(value);
    if !dir.is_absolute() {
        return Err("not an absolute path".into());
    }
    if dir.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("contains ..".into());
    }
    Ok(dir.join(EXE_NAME))
}

/// Default install folders, used when the registry has no usable value.
pub fn fallback_candidates(local_app_data: Option<&Path>, program_files: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = local_app_data {
        out.push(local.join("Programs").join("RACE Insight").join(EXE_NAME));
    }
    if let Some(pf) = program_files {
        out.push(pf.join("RACE Insight").join(EXE_NAME));
    }
    out
}

/// Picks the program: the first registry value that gives an existing file, then the first
/// existing fallback.
pub fn resolve(registry_values: &[String], fallbacks: &[PathBuf]) -> Option<PathBuf> {
    registry_values
        .iter()
        .filter_map(|v| exe_from_install_location(v).ok())
        .chain(fallbacks.iter().cloned())
        .find(|p| p.is_file())
}

#[cfg(windows)]
fn registry_values() -> Vec<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| RegKey::predef(root).open_subkey(INSTALL_KEY).ok())
        .filter_map(|key| key.get_value::<String, _>(INSTALL_VALUE).ok())
        .collect()
}

#[cfg(not(windows))]
fn registry_values() -> Vec<String> {
    Vec::new()
}

/// The installed RACE Insight program, if any.
pub fn find() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
    resolve(&registry_values(), &fallback_candidates(local.as_deref(), pf.as_deref()))
}

/// The command that starts RACE Insight in the background: program path and separate arguments.
pub fn background_command(exe: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(BACKGROUND_ARGS)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd
}

/// Starts RACE Insight in the background. Returns at once; the process is not waited on or stopped.
pub fn start_background(exe: &Path) -> Result<(), String> {
    if !exe.is_file() {
        return Err("RACE Insight is not installed.".into());
    }
    // Dropping the Child neither waits for nor kills the process.
    background_command(exe).spawn().map(drop).map_err(|e| format!("Could not start RACE Insight: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(dir: &Path) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let exe = dir.join(EXE_NAME);
        std::fs::write(&exe, "MZ").unwrap();
        exe
    }

    #[test]
    fn registry_value_rules() {
        let ok = exe_from_install_location(r"C:\Users\x\AppData\Local\Programs\RACE Insight").unwrap();
        assert_eq!(ok, PathBuf::from(r"C:\Users\x\AppData\Local\Programs\RACE Insight\RACE Insight.exe"));
        assert!(exe_from_install_location("  C:\\Apps\\RI  ").is_ok(), "surrounding spaces are trimmed");
        for bad in ["", "   ", r"RACE Insight", r"..\RACE Insight", r#""C:\Apps\RI""#, "C:\\Apps\\RI\n", r"C:\Apps\..\Windows"] {
            assert!(exe_from_install_location(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn found_through_registry_first() {
        let tmp = tempfile::tempdir().unwrap();
        let reg_exe = install(&tmp.path().join("Custom"));
        let fallback_exe = install(&tmp.path().join("Local/Programs/RACE Insight"));
        let fallbacks = fallback_candidates(Some(&tmp.path().join("Local")), None);
        assert_eq!(fallbacks[0], fallback_exe);
        let values = vec![tmp.path().join("Custom").to_string_lossy().into_owned()];
        assert_eq!(resolve(&values, &fallbacks), Some(reg_exe));
    }

    #[test]
    fn falls_back_when_registry_missing_bad_or_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let fallback_exe = install(&tmp.path().join("Local/Programs/RACE Insight"));
        let fallbacks = fallback_candidates(Some(&tmp.path().join("Local")), Some(&tmp.path().join("PF")));
        assert_eq!(resolve(&[], &fallbacks), Some(fallback_exe.clone()), "no registry value");
        let bad = vec!["relative\\path".to_string(), "\"quoted\"".to_string()];
        assert_eq!(resolve(&bad, &fallbacks), Some(fallback_exe.clone()), "bad values");
        let stale = vec![tmp.path().join("Uninstalled").to_string_lossy().into_owned()];
        assert_eq!(resolve(&stale, &fallbacks), Some(fallback_exe), "folder without the program");
    }

    #[test]
    fn missing_everywhere() {
        let tmp = tempfile::tempdir().unwrap();
        let fallbacks = fallback_candidates(Some(&tmp.path().join("Local")), Some(&tmp.path().join("PF")));
        let values = vec![tmp.path().join("Nothing").to_string_lossy().into_owned()];
        assert_eq!(resolve(&values, &fallbacks), None);
        assert!(start_background(&tmp.path().join("Nothing").join(EXE_NAME)).is_err());
    }

    #[test]
    fn background_command_is_program_and_separate_args() {
        let exe = PathBuf::from(r"C:\Programs\RACE Insight\RACE Insight.exe");
        let cmd = background_command(&exe);
        assert_eq!(cmd.get_program(), exe.as_os_str());
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, vec!["--background"]);
        assert_eq!(cmd.get_current_dir(), Some(Path::new(r"C:\Programs\RACE Insight")));
    }
}

/// Prints what this PC resolves. Run by hand: `cargo test live_find -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn live_find() {
        println!("registry: {:?}", super::registry_values());
        println!("found: {:?}", super::find());
    }
}
