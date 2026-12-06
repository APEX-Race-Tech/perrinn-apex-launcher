//! Unity PlayerPrefs on Windows.
//!
//! A Windows standalone player stores PlayerPrefs in `HKCU\Software\<company>\<product>`.
//! Each value name is the key plus `_h` plus a hash of the key (djb2 with XOR), and integers
//! are REG_DWORD values. Example: `UnityGraphicsQuality` becomes `UnityGraphicsQuality_h1669003810`.

/// Unity's PlayerPrefs value-name hash: djb2 with XOR over the key's UTF-8 bytes.
pub fn key_hash(key: &str) -> u32 {
    key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ u32::from(b))
}

/// Registry value name Unity uses for a PlayerPrefs key.
pub fn value_name(key: &str) -> String {
    format!("{key}_h{}", key_hash(key))
}

/// Registry sub key under HKEY_CURRENT_USER for a player's PlayerPrefs.
pub fn registry_path(company: &str, product: &str) -> Result<String, String> {
    for part in [company, product] {
        if part.is_empty() || part.len() > 128 || part.contains(['\\', '/', '\0']) || part.trim() != part {
            return Err(format!("Unexpected company or product name: {part:?}"));
        }
    }
    Ok(format!(r"Software\{company}\{product}"))
}

/// Writes integer PlayerPrefs for the player. Only the given keys are touched.
#[cfg(windows)]
pub fn write_ints(company: &str, product: &str, values: &[(&str, u32)]) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let path = registry_path(company, product)?;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(&path)
        .map_err(|e| format!("Could not open HKCU\\{path}: {e}"))?;
    for (name, value) in values {
        key.set_value(value_name(name), value)
            .map_err(|e| format!("Could not save {name}: {e}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn write_ints(_company: &str, _product: &str, _values: &[(&str, u32)]) -> Result<(), String> {
    Err("PlayerPrefs are only written on Windows.".into())
}

#[cfg(windows)]
pub fn read_int(company: &str, product: &str, key: &str) -> Option<u32> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;
    let path = registry_path(company, product).ok()?;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(&path, KEY_READ)
        .ok()?
        .get_value::<u32, _>(value_name(key))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_unity_registry_names() {
        // Names observed in HKCU\Software\Unity\UnityEditor\Perrinn\Project 424.
        assert_eq!(value_name("UnityGraphicsQuality"), "UnityGraphicsQuality_h1669003810");
        assert_eq!(value_name("Drive424.SteeringTests.UnityFeedback"), "Drive424.SteeringTests.UnityFeedback_h1660141373");
        assert_eq!(value_name("unity.player_session_count"), "unity.player_session_count_h922449978");
    }

    #[test]
    fn launcher_keys() {
        assert_eq!(value_name("Perrinn424.LiveLink.Enabled"), "Perrinn424.LiveLink.Enabled_h1219253336");
        assert_eq!(value_name("Drive424.DisplayMode"), "Drive424.DisplayMode_h2007048716");
    }

    #[test]
    fn registry_path_rejects_odd_names() {
        assert_eq!(registry_path("Perrinn", "Project 424").unwrap(), r"Software\Perrinn\Project 424");
        assert!(registry_path("Perrinn", r"..\..\Microsoft").is_err());
        assert!(registry_path("", "Project 424").is_err());
        assert!(registry_path("Perrinn", " padded").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn writes_and_reads_back_in_a_test_key() {
        use winreg::enums::HKEY_CURRENT_USER;
        let company = "PERRINN424LauncherTests";
        let product = format!("run-{}", std::process::id());
        write_ints(company, &product, &[("Perrinn424.LiveLink.Enabled", 0)]).unwrap();
        assert_eq!(read_int(company, &product, "Perrinn424.LiveLink.Enabled"), Some(0));
        write_ints(company, &product, &[("Perrinn424.LiveLink.Enabled", 1)]).unwrap();
        assert_eq!(read_int(company, &product, "Perrinn424.LiveLink.Enabled"), Some(1));
        winreg::RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey_all(format!(r"Software\{company}"))
            .unwrap();
    }
}
