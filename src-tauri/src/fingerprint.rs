//! Change detection for developer mode.
//!
//! A fingerprint is a SHA-256 over the relative path, size and modified time of every file in
//! the folders Unity builds from (`Assets`, `Packages`, `ProjectSettings`), plus the Unity
//! version and scene. Reading metadata only keeps a check of ~8,600 files to well under a second once cached.
//! After a successful build the fingerprint is saved next to the build; a later check that
//! gives a different value means the project changed and needs a rebuild.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const WATCHED: &[&str] = &["Assets", "Packages", "ProjectSettings"];
pub const STAMP_FILE: &str = "launcher-build.json";
/// Bump when the build script or its arguments change, so old builds are rebuilt.
pub const BUILD_RECIPE: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildStamp {
    pub fingerprint: String,
    pub scene: String,
    pub unity_version: String,
    pub recipe: u32,
    pub files: usize,
    /// Seconds since 1970 when the build finished.
    pub built_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub hash: String,
    pub files: usize,
}

/// Unity skips hidden files/folders and names ending in `~`; so do we.
fn ignored(name: &str) -> bool {
    name.starts_with('.') || name.ends_with('~')
}

pub fn compute(project: &Path, scene: &str, unity_version: &str) -> std::io::Result<Fingerprint> {
    let mut entries: Vec<(String, u64, u128)> = Vec::new();
    for root in WATCHED {
        let dir = project.join(root);
        if dir.is_dir() {
            walk(&dir, project, &mut entries)?;
        }
    }
    entries.sort();
    let mut hasher = Sha256::new();
    hasher.update(format!("recipe={BUILD_RECIPE}\nunity={unity_version}\nscene={scene}\n"));
    for (rel, size, mtime) in &entries {
        hasher.update(format!("{rel}\t{size}\t{mtime}\n"));
    }
    let hash = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(Fingerprint { hash, files: entries.len() })
}

fn walk(dir: &Path, project: &Path, out: &mut Vec<(String, u64, u128)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if ignored(&name) {
            continue;
        }
        let kind = entry.file_type()?;
        // Symbolic links are not followed, so a link cannot pull outside folders into the check.
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(&entry.path(), project, out)?;
        } else if kind.is_file() {
            let meta = entry.metadata()?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            let rel = entry
                .path()
                .strip_prefix(project)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            out.push((rel, meta.len(), mtime));
        }
    }
    Ok(())
}

pub fn read_stamp(build_dir: &Path) -> Option<BuildStamp> {
    let text = std::fs::read_to_string(build_dir.join(STAMP_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_stamp(build_dir: &Path, stamp: &BuildStamp) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(stamp).map_err(std::io::Error::other)?;
    std::fs::write(build_dir.join(STAMP_FILE), text)
}

/// Why a rebuild is or is not needed, in words for the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BuildNeed {
    UpToDate { exe: PathBuf, built_at: u64 },
    NoBuild,
    Changed { files: usize },
    DifferentUnity { built_with: String },
}

impl BuildNeed {
    pub fn needs_build(&self) -> bool {
        !matches!(self, BuildNeed::UpToDate { .. })
    }
}

/// Compares the project now with the stamp saved at the last successful build.
pub fn check(build_dir: &Path, exe: &Path, current: &Fingerprint, unity_version: &str) -> BuildNeed {
    let stamp = match read_stamp(build_dir) {
        Some(s) if exe.is_file() => s,
        _ => return BuildNeed::NoBuild,
    };
    if stamp.unity_version != unity_version {
        return BuildNeed::DifferentUnity { built_with: stamp.unity_version };
    }
    if stamp.recipe != BUILD_RECIPE || stamp.fingerprint != current.hash {
        return BuildNeed::Changed { files: current.files };
    }
    BuildNeed::UpToDate { exe: exe.to_path_buf(), built_at: stamp.built_at }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    const SCENE: &str = "Assets/Scenes/424 Nordschleife Scene.unity";

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir_all(p.join("Assets/Scenes")).unwrap();
        std::fs::create_dir_all(p.join("ProjectSettings")).unwrap();
        std::fs::create_dir_all(p.join("Library")).unwrap();
        std::fs::write(p.join(SCENE), "scene").unwrap();
        std::fs::write(p.join("Assets/Car.cs"), "class Car {}").unwrap();
        std::fs::write(p.join("ProjectSettings/ProjectSettings.asset"), "a").unwrap();
        dir
    }

    fn set_mtime(path: &Path, secs: u64) {
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    #[test]
    fn same_project_same_fingerprint() {
        let dir = project();
        let a = compute(dir.path(), SCENE, "2021.3.45f2").unwrap();
        let b = compute(dir.path(), SCENE, "2021.3.45f2").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.files, 3);
    }

    #[test]
    fn edits_new_files_and_deletions_change_it() {
        let dir = project();
        let p = dir.path();
        let base = compute(p, SCENE, "2021.3.45f2").unwrap();

        set_mtime(&p.join("Assets/Car.cs"), 1_700_000_000);
        let touched = compute(p, SCENE, "2021.3.45f2").unwrap();
        assert_ne!(base, touched, "modified time");

        std::fs::write(p.join("Assets/Car.cs"), "class Car { int speed; }").unwrap();
        set_mtime(&p.join("Assets/Car.cs"), 1_700_000_000);
        let resized = compute(p, SCENE, "2021.3.45f2").unwrap();
        assert_ne!(touched, resized, "size");

        std::fs::write(p.join("Assets/New.cs"), "").unwrap();
        let added = compute(p, SCENE, "2021.3.45f2").unwrap();
        assert_ne!(resized, added);
        std::fs::remove_file(p.join("Assets/New.cs")).unwrap();
        assert_eq!(compute(p, SCENE, "2021.3.45f2").unwrap(), resized, "deleting restores it");
    }

    #[test]
    fn ignores_library_hidden_and_tilde_folders() {
        let dir = project();
        let p = dir.path();
        let base = compute(p, SCENE, "2021.3.45f2").unwrap();
        std::fs::write(p.join("Library/ArtifactDB"), "cache").unwrap();
        std::fs::create_dir_all(p.join("Assets/Samples~")).unwrap();
        std::fs::write(p.join("Assets/Samples~/x.cs"), "").unwrap();
        std::fs::write(p.join("Assets/.DS_Store"), "").unwrap();
        std::fs::create_dir_all(p.join("Builds/Launcher")).unwrap();
        std::fs::write(p.join("Builds/Launcher/x.exe"), "").unwrap();
        assert_eq!(compute(p, SCENE, "2021.3.45f2").unwrap(), base);
    }

    #[test]
    fn scene_and_unity_version_are_part_of_it() {
        let dir = project();
        let a = compute(dir.path(), SCENE, "2021.3.45f2").unwrap();
        assert_ne!(a, compute(dir.path(), "Assets/Scenes/424 Silverstone Scene.unity", "2021.3.45f2").unwrap());
        assert_ne!(a, compute(dir.path(), SCENE, "2021.3.46f1").unwrap());
    }

    #[test]
    fn check_reports_why() {
        let dir = project();
        let p = dir.path();
        let build = p.join("Builds/Launcher/nordschleife");
        std::fs::create_dir_all(&build).unwrap();
        let exe = build.join("Project 424.exe");
        let now = compute(p, SCENE, "2021.3.45f2").unwrap();

        assert_eq!(check(&build, &exe, &now, "2021.3.45f2"), BuildNeed::NoBuild);

        std::fs::write(&exe, "MZ").unwrap();
        let stamp = BuildStamp {
            fingerprint: now.hash.clone(),
            scene: SCENE.into(),
            unity_version: "2021.3.45f2".into(),
            recipe: BUILD_RECIPE,
            files: now.files,
            built_at: 1,
        };
        write_stamp(&build, &stamp).unwrap();
        assert!(!check(&build, &exe, &now, "2021.3.45f2").needs_build());

        std::fs::write(p.join("Assets/Car.cs"), "changed!").unwrap();
        let later = compute(p, SCENE, "2021.3.45f2").unwrap();
        assert_eq!(check(&build, &exe, &later, "2021.3.45f2"), BuildNeed::Changed { files: later.files });

        assert_eq!(
            check(&build, &exe, &now, "2022.3.1f1"),
            BuildNeed::DifferentUnity { built_with: "2021.3.45f2".into() }
        );

        std::fs::remove_file(&exe).unwrap();
        assert_eq!(check(&build, &exe, &now, "2021.3.45f2"), BuildNeed::NoBuild, "exe deleted");
    }
}
