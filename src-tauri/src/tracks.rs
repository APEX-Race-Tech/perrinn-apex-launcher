//! Circuits in the PERRINN 424 Unity project.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: &'static str,
    pub name: &'static str,
    /// Scene path inside the Unity project, as Unity writes it.
    pub scene: &'static str,
    /// A folder that must exist in the project too (assets kept out of Git).
    #[serde(skip)]
    pub requires: Option<&'static str>,
}

pub const DEFAULT_TRACK: &str = "nordschleife";

pub const TRACKS: &[Track] = &[
    Track { id: "nordschleife", name: "Nordschleife", scene: "Assets/Scenes/424 Nordschleife Scene.unity", requires: None },
    Track { id: "silverstone", name: "Silverstone", scene: "Assets/Scenes/424 Silverstone Scene.unity", requires: None },
    Track { id: "le-mans", name: "Le Mans", scene: "Assets/Scenes/424 Le Mans Scene.unity", requires: None },
    Track {
        id: "goodwood",
        name: "Goodwood",
        scene: "Assets/Scenes/424 Goodwood Scene.unity",
        requires: Some("Assets/Locations/Goodwood/Geometry"),
    },
];

pub fn find(id: &str) -> Option<&'static Track> {
    TRACKS.iter().find(|t| t.id == id)
}

/// Tracks whose scene (and required assets) exist in the given Unity project.
pub fn available_in_project(project: &Path) -> Vec<&'static str> {
    TRACKS
        .iter()
        .filter(|t| project.join(t.scene).is_file() && t.requires.map_or(true, |r| has_assets(&project.join(r))))
        .map(|t| t.id)
        .collect()
}

/// True when the folder holds at least one asset file (not only Unity `.meta` files).
/// Git keeps empty asset folders for circuits whose geometry is not in the repository.
fn has_assets(dir: &Path) -> bool {
    std::fs::read_dir(dir).map_or(false, |entries| {
        entries.flatten().any(|e| {
            let path = e.path();
            if path.is_dir() {
                has_assets(&path)
            } else {
                path.extension().map_or(true, |x| x != "meta")
            }
        })
    })
}

/// Finds which circuit a built player starts on. A standalone player always starts with the
/// first scene in its build; Unity stores the scene list as plain path strings in
/// `<Name>_Data/globalgamemanagers`. The earliest known scene path in that file is the start scene.
pub fn detect_in_player(data_dir: &Path) -> Option<&'static str> {
    let bytes = std::fs::read(data_dir.join("globalgamemanagers")).ok()?;
    TRACKS
        .iter()
        .filter_map(|t| find_bytes(&bytes, t.scene.as_bytes()).map(|at| (at, t.id)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, id)| id)
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_first_scene_in_player_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = vec![0u8; 64];
        bytes.extend_from_slice(b"Assets/Scenes/424 Silverstone Scene.unity\0\0");
        bytes.extend_from_slice(b"Assets/Scenes/424 Nordschleife Scene.unity\0");
        std::fs::write(dir.path().join("globalgamemanagers"), bytes).unwrap();
        assert_eq!(detect_in_player(dir.path()), Some("silverstone"));
    }

    #[test]
    fn no_data_means_unknown_track() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect_in_player(dir.path()), None);
    }

    #[test]
    fn goodwood_needs_its_geometry_folder() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir_all(p.join("Assets/Scenes")).unwrap();
        for t in TRACKS {
            std::fs::write(p.join(t.scene), "x").unwrap();
        }
        assert!(!available_in_project(p).contains(&"goodwood"));
        let geometry = p.join("Assets/Locations/Goodwood/Geometry");
        std::fs::create_dir_all(&geometry).unwrap();
        assert!(!available_in_project(p).contains(&"goodwood"), "empty folder kept by Git");
        std::fs::write(geometry.join("Track.fbx.meta"), "x").unwrap();
        assert!(!available_in_project(p).contains(&"goodwood"), "only .meta files");
        std::fs::create_dir_all(geometry.join("Meshes")).unwrap();
        std::fs::write(geometry.join("Meshes/Track.fbx"), "x").unwrap();
        assert!(available_in_project(p).contains(&"goodwood"));
        assert_eq!(available_in_project(p).len(), 4);
    }
}
