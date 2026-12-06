//! Launcher settings: what the user chose, how it is stored, and how values from the UI are checked.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where the game comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// A built Windows player (`Project 424.exe` or similar) the user points to.
    Player,
    /// Developer mode: the Unity project, rebuilt when it changed.
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowMode {
    /// Full screen window without a border. Default: screen capture (RACE Insight video) works.
    Borderless,
    /// Exclusive full screen. Can give lower latency; screen capture may record black frames.
    Exclusive,
    /// Normal window with a title bar.
    Windowed,
}

/// Graphics presets: the two quality levels defined in the project's QualitySettings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    /// Unity level "Fantastic": V-Sync on, 8x MSAA, 400 m shadows.
    High,
    /// Unity level "Editor - No Vsync": V-Sync off, 4x MSAA, 150 m shadows.
    Performance,
}

impl Quality {
    /// The quality level name as defined in ProjectSettings/QualitySettings.asset.
    pub fn unity_name(self) -> &'static str {
        match self {
            Quality::High => "Fantastic",
            Quality::Performance => "Editor - No Vsync",
        }
    }
}

/// Matches `VehiclePhysics.VRDisplayMode` (stored in PlayerPrefs `Drive424.DisplayMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DisplayTarget {
    /// Value 1: always on the monitor, VR start-up skipped even with a headset connected.
    Monitor,
    /// Value 0: use a VR headset when one is detected at launch.
    Auto,
}

impl DisplayTarget {
    pub fn pref_value(self) -> u32 {
        match self {
            DisplayTarget::Auto => 0,
            DisplayTarget::Monitor => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub const MIN: Resolution = Resolution { width: 640, height: 480 };
    pub const MAX: Resolution = Resolution { width: 7680, height: 4320 };

    pub fn is_valid(self) -> bool {
        (Self::MIN.width..=Self::MAX.width).contains(&self.width)
            && (Self::MIN.height..=Self::MAX.height).contains(&self.height)
    }
}

/// Everything the launcher remembers between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub source: Source,
    pub player_exe: Option<PathBuf>,
    pub project_dir: Option<PathBuf>,
    /// Track id from [`crate::tracks::TRACKS`].
    pub track: String,
    pub window_mode: WindowMode,
    /// 1-based monitor number, as Unity's `-monitor` expects. 1 is the primary monitor.
    pub monitor: u32,
    /// `None` means the monitor's own resolution.
    pub resolution: Option<Resolution>,
    pub quality: Quality,
    pub display_target: DisplayTarget,
    pub live_link: bool,
    /// Start RACE Insight in the background when the launcher opens, so it records the session.
    /// `None` until the driver chooses: then it is on when RACE Insight is installed.
    pub record_with_race_insight: Option<bool>,
    /// GitHub repository and branch the game project is downloaded and updated from.
    pub game_repo: crate::game_update::GameRepo,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            source: Source::Player,
            player_exe: None,
            project_dir: None,
            track: crate::tracks::DEFAULT_TRACK.to_string(),
            window_mode: WindowMode::Borderless,
            monitor: 1,
            resolution: None,
            quality: Quality::High,
            display_target: DisplayTarget::Monitor,
            live_link: true,
            record_with_race_insight: None,
            game_repo: crate::game_update::GameRepo::default(),
        }
    }
}

/// The settings the UI may change. Paths are not here: they are only set through the
/// native file dialogs in Rust, so the web view never supplies a path.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSettings {
    pub source: Source,
    pub track: String,
    pub window_mode: WindowMode,
    pub monitor: u32,
    pub resolution: Option<Resolution>,
    pub quality: Quality,
    pub display_target: DisplayTarget,
    pub live_link: bool,
    pub record_with_race_insight: Option<bool>,
    pub game_repo: crate::game_update::GameRepo,
}

impl Settings {
    /// Applies UI values after checking each one. Paths stay as they are.
    pub fn apply_ui(&mut self, ui: UiSettings, monitor_count: u32) -> Result<(), String> {
        if crate::tracks::find(&ui.track).is_none() {
            return Err(format!("Unknown track: {}", ui.track));
        }
        if ui.monitor < 1 || ui.monitor > monitor_count.max(1) {
            return Err(format!("Monitor {} is not connected.", ui.monitor));
        }
        if let Some(r) = ui.resolution {
            if !r.is_valid() {
                return Err(format!("Resolution {}x{} is out of range.", r.width, r.height));
            }
        }
        ui.game_repo.validate()?;
        self.source = ui.source;
        self.track = ui.track;
        self.window_mode = ui.window_mode;
        self.monitor = ui.monitor;
        self.resolution = ui.resolution;
        self.quality = ui.quality;
        self.display_target = ui.display_target;
        self.live_link = ui.live_link;
        if ui.record_with_race_insight.is_some() {
            self.record_with_race_insight = ui.record_with_race_insight;
        }
        self.game_repo = ui.game_repo;
        Ok(())
    }

    /// Repairs values a hand-edited or old settings file may hold.
    pub fn sanitized(mut self) -> Self {
        if crate::tracks::find(&self.track).is_none() {
            self.track = crate::tracks::DEFAULT_TRACK.to_string();
        }
        if self.monitor < 1 {
            self.monitor = 1;
        }
        if matches!(self.resolution, Some(r) if !r.is_valid()) {
            self.resolution = None;
        }
        if self.game_repo.validate().is_err() {
            self.game_repo = crate::game_update::GameRepo::default();
        }
        self
    }

    /// Whether to start RACE Insight with the launcher: the driver's choice, else on when installed.
    pub fn records_with_race_insight(&self, installed: bool) -> bool {
        installed && self.record_with_race_insight.unwrap_or(true)
    }

    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> UiSettings {
        let s = Settings::default();
        UiSettings {
            source: s.source,
            track: s.track,
            window_mode: s.window_mode,
            monitor: 1,
            resolution: None,
            quality: s.quality,
            display_target: s.display_target,
            live_link: true,
            record_with_race_insight: None,
            game_repo: s.game_repo,
        }
    }

    #[test]
    fn defaults_are_borderless_monitor_live_link_on() {
        let s = Settings::default();
        assert_eq!(s.window_mode, WindowMode::Borderless);
        assert_eq!(s.display_target, DisplayTarget::Monitor);
        assert!(s.live_link);
        assert_eq!(s.monitor, 1);
    }

    #[test]
    fn rejects_unknown_track_and_missing_monitor() {
        let mut s = Settings::default();
        let mut bad = ui();
        bad.track = "monaco".into();
        assert!(s.apply_ui(bad, 1).is_err());
        let mut bad = ui();
        bad.monitor = 3;
        assert!(s.apply_ui(bad, 2).is_err());
        let mut bad = ui();
        bad.monitor = 0;
        assert!(s.apply_ui(bad, 2).is_err());
    }

    #[test]
    fn rejects_out_of_range_resolution() {
        let mut s = Settings::default();
        let mut bad = ui();
        bad.resolution = Some(Resolution { width: 100, height: 100 });
        assert!(s.apply_ui(bad, 1).is_err());
        let mut ok = ui();
        ok.resolution = Some(Resolution { width: 1920, height: 1080 });
        assert!(s.apply_ui(ok, 1).is_ok());
        assert_eq!(s.resolution, Some(Resolution { width: 1920, height: 1080 }));
    }

    #[test]
    fn rejects_unsafe_game_repo() {
        let mut s = Settings::default();
        let mut bad = ui();
        bad.game_repo.url = "https://github.com/a/b --upload-pack=x".into();
        assert!(s.apply_ui(bad, 1).is_err());
        let mut bad = ui();
        bad.game_repo.branch = "-x".into();
        assert!(s.apply_ui(bad, 1).is_err());
        let mut ok = ui();
        ok.game_repo.url = "https://github.com/NicoPerrin424/project-424-unity".into();
        ok.game_repo.branch = "master".into();
        assert!(s.apply_ui(ok, 1).is_ok());
        assert_eq!(s.game_repo.branch, "master");
    }

    #[test]
    fn race_insight_recording_defaults_to_installed() {
        let mut s = Settings::default();
        assert!(s.records_with_race_insight(true), "on by default when installed");
        assert!(!s.records_with_race_insight(false), "never when not installed");
        let mut off = ui();
        off.record_with_race_insight = Some(false);
        s.apply_ui(off, 1).unwrap();
        assert!(!s.records_with_race_insight(true));
        s.apply_ui(ui(), 1).unwrap();
        assert_eq!(s.record_with_race_insight, Some(false), "no value from the UI keeps the choice");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).record_with_race_insight, Some(false), "persisted");
    }

    #[test]
    fn ui_cannot_change_paths() {
        let mut s = Settings { player_exe: Some(PathBuf::from(r"C:\Games\424\Project 424.exe")), ..Default::default() };
        s.apply_ui(ui(), 1).unwrap();
        assert_eq!(s.player_exe, Some(PathBuf::from(r"C:\Games\424\Project 424.exe")));
    }

    #[test]
    fn round_trips_and_repairs_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings { track: "silverstone".into(), quality: Quality::Performance, ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);

        std::fs::write(&path, r#"{"track":"nowhere","monitor":0,"resolution":{"width":5,"height":5}}"#).unwrap();
        let repaired = Settings::load(&path);
        assert_eq!(repaired.track, crate::tracks::DEFAULT_TRACK);
        assert_eq!(repaired.monitor, 1);
        assert_eq!(repaired.resolution, None);
        assert_eq!(repaired.game_repo, crate::game_update::GameRepo::default());

        std::fs::write(&path, r#"{"gameRepo":{"url":"https://evil.example/x.git","branch":"--upload-pack=x"}}"#).unwrap();
        assert_eq!(Settings::load(&path).game_repo, crate::game_update::GameRepo::default());

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }
}
