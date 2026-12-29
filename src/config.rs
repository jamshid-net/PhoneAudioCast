//! `%APPDATA%\PhoneAudioCast\config.json`

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Open the audio connection automatically and keep retrying.
    pub auto_open: bool,
    /// Show a notification on connect / disconnect.
    pub notifications: bool,
    /// Whether a phone seen for the first time is enabled.
    pub enable_new_devices: bool,
    /// Key: WinRT device id.
    pub devices: BTreeMap<String, DeviceConfig>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub name: String,
    pub enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_open: true,
            notifications: true,
            enable_new_devices: true,
            devices: BTreeMap::new(),
        }
    }
}

pub fn default_path() -> Result<PathBuf> {
    let base = std::env::var_os("APPDATA").context("%APPDATA% is not set")?;
    Ok(Path::new(&base).join("PhoneAudioCast").join("config.json"))
}

impl Config {
    /// Never fails: a broken file is set aside and defaults are used.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                warn!("cannot read {}: {e}; using defaults", path.display());
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            let backup = path.with_extension("json.bad");
            warn!("{} is invalid ({e}); moved to {}", path.display(), backup.display());
            if let Err(e) = fs::rename(path, &backup) {
                warn!("moving the invalid config failed: {e}");
            }
            Self::default()
        })
    }

    /// Writes to a temporary file first, so a crash cannot truncate the config.
    pub fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("config path has no parent")?;
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("phone-audio-cast-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn round_trip_with_real_looking_device_id() {
        let path = temp("roundtrip");
        let mut config = Config { auto_open: false, ..Config::default() };
        config.devices.insert(
            r"\\?\BTHENUM#{0000110a-0000-1000-8000-00805f9b34fb}#x".into(),
            DeviceConfig { name: "Jamoa \"iPhone\"".into(), enabled: false },
        );
        config.save(&path).unwrap();
        config.save(&path).unwrap(); // overwriting works too
        assert_eq!(Config::load(&path), config);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_partial_and_broken_files() {
        let path = temp("broken");
        assert_eq!(Config::load(&path), Config::default());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"notifications": false}"#).unwrap();
        assert_eq!(Config::load(&path), Config { notifications: false, ..Config::default() });
        fs::write(&path, "{oops").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert!(path.with_extension("json.bad").exists());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
