//! Turns launcher settings into Unity standalone player arguments and PlayerPrefs values.
//!
//! Arguments are passed to the player as a list (never through a shell), so values with
//! spaces such as the quality name "Editor - No Vsync" need no quoting here.

use crate::settings::{Resolution, Settings, WindowMode};

/// PlayerPrefs key read by `Perrinn424.LiveLink.LiveLinkBootstrap` (1 = on, 0 = off; default on).
pub const LIVE_LINK_KEY: &str = "Perrinn424.LiveLink.Enabled";
/// PlayerPrefs key read by `VehiclePhysics.VRDisplayModeSettings` (0 Auto, 1 Monitor, 2 VR).
pub const DISPLAY_MODE_KEY: &str = "Drive424.DisplayMode";

/// Command-line arguments for the Unity player.
///
/// `native` is the chosen monitor's resolution in physical pixels; it is used when the user
/// keeps "monitor resolution", so Unity does not fall back to a size it saved earlier.
pub fn player_args(settings: &Settings, native: Resolution) -> Vec<String> {
    let size = settings.resolution.unwrap_or(native);
    let mut args: Vec<String> = Vec::new();
    match settings.window_mode {
        WindowMode::Borderless => {
            args.extend(["-screen-fullscreen", "1", "-window-mode", "borderless"].map(String::from));
        }
        WindowMode::Exclusive => {
            args.extend(["-screen-fullscreen", "1", "-window-mode", "exclusive"].map(String::from));
        }
        WindowMode::Windowed => {
            args.extend(["-screen-fullscreen", "0"].map(String::from));
        }
    }
    args.push("-screen-width".into());
    args.push(size.width.to_string());
    args.push("-screen-height".into());
    args.push(size.height.to_string());
    args.push("-monitor".into());
    args.push(settings.monitor.max(1).to_string());
    args.push("-screen-quality".into());
    args.push(settings.quality.unity_name().into());
    args
}

/// Integer PlayerPrefs the launcher writes before each start.
pub fn player_prefs(settings: &Settings) -> Vec<(&'static str, u32)> {
    vec![
        (LIVE_LINK_KEY, u32::from(settings.live_link)),
        (DISPLAY_MODE_KEY, settings.display_target.pref_value()),
    ]
}

/// One-line summary for the UI and logs, e.g. "Borderless full screen · 2560 × 1440 · Monitor 1".
pub fn describe(settings: &Settings, native: Resolution) -> String {
    let size = settings.resolution.unwrap_or(native);
    let mode = match settings.window_mode {
        WindowMode::Borderless => "Borderless full screen",
        WindowMode::Exclusive => "Exclusive full screen",
        WindowMode::Windowed => "Window",
    };
    format!("{mode} · {} × {} · Monitor {}", size.width, size.height, settings.monitor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{DisplayTarget, Quality};

    const NATIVE: Resolution = Resolution { width: 2560, height: 1440 };

    fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
    }

    #[test]
    fn default_is_borderless_at_native_size_on_primary() {
        let args = player_args(&Settings::default(), NATIVE);
        assert_eq!(
            args,
            [
                "-screen-fullscreen", "1", "-window-mode", "borderless", "-screen-width", "2560",
                "-screen-height", "1440", "-monitor", "1", "-screen-quality", "Fantastic"
            ]
        );
    }

    #[test]
    fn exclusive_and_windowed_modes() {
        let s = Settings { window_mode: WindowMode::Exclusive, ..Default::default() };
        let args = player_args(&s, NATIVE);
        assert_eq!(value_after(&args, "-window-mode"), Some("exclusive"));
        assert_eq!(value_after(&args, "-screen-fullscreen"), Some("1"));

        let s = Settings {
            window_mode: WindowMode::Windowed,
            resolution: Some(Resolution { width: 1280, height: 720 }),
            ..Default::default()
        };
        let args = player_args(&s, NATIVE);
        assert_eq!(value_after(&args, "-screen-fullscreen"), Some("0"));
        assert!(!args.contains(&"-window-mode".to_string()));
        assert_eq!(value_after(&args, "-screen-width"), Some("1280"));
        assert_eq!(value_after(&args, "-screen-height"), Some("720"));
    }

    #[test]
    fn monitor_and_quality_values() {
        let s = Settings { monitor: 2, quality: Quality::Performance, ..Default::default() };
        let args = player_args(&s, NATIVE);
        assert_eq!(value_after(&args, "-monitor"), Some("2"));
        // One argument with spaces: passed as a single argv entry, no shell quoting.
        assert_eq!(value_after(&args, "-screen-quality"), Some("Editor - No Vsync"));
    }

    #[test]
    fn every_flag_has_a_value_and_nothing_is_a_shell_string() {
        let args = player_args(&Settings::default(), NATIVE);
        assert_eq!(args.len() % 2, 0);
        for pair in args.chunks(2) {
            assert!(pair[0].starts_with('-'));
            assert!(!pair[1].starts_with('-'));
        }
        assert!(args.iter().all(|a| !a.contains('"') && !a.contains('&') && !a.contains('|')));
    }

    #[test]
    fn prefs_follow_settings() {
        let s = Settings { live_link: false, display_target: DisplayTarget::Auto, ..Default::default() };
        assert_eq!(player_prefs(&s), vec![(LIVE_LINK_KEY, 0), (DISPLAY_MODE_KEY, 0)]);
        let s = Settings::default();
        assert_eq!(player_prefs(&s), vec![(LIVE_LINK_KEY, 1), (DISPLAY_MODE_KEY, 1)]);
    }

    #[test]
    fn summary_text() {
        assert_eq!(describe(&Settings::default(), NATIVE), "Borderless full screen · 2560 × 1440 · Monitor 1");
    }
}
