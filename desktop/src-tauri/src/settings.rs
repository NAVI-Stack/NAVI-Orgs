//! Persisted desktop settings, `settings.json` version 1 (decision 21).
//!
//! Two switches, both on by default so a fresh install behaves as before:
//! - `autoStartLocal`: when the app opens and the last server was the local one, start or connect
//!   to it. Off: the app opens on the server manager.
//! - `stopLocalOnClose`: when the app closes, stop the local server the app started. Off: that
//!   server keeps running after the app exits.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::logger;

pub const FILE_VERSION: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub auto_start_local: bool,
    pub stop_local_on_close: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { auto_start_local: true, stop_local_on_close: true }
    }
}

/// A change request. Unset fields keep their value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub auto_start_local: Option<bool>,
    pub stop_local_on_close: Option<bool>,
}

impl Settings {
    /// `autoStartLocal=true, stopLocalOnClose=true`, for `desktop.log`.
    pub fn summary(&self) -> String {
        format!("autoStartLocal={}, stopLocalOnClose={}", self.auto_start_local, self.stop_local_on_close)
    }

    pub fn apply(self, patch: SettingsPatch) -> Settings {
        Settings {
            auto_start_local: patch.auto_start_local.unwrap_or(self.auto_start_local),
            stop_local_on_close: patch.stop_local_on_close.unwrap_or(self.stop_local_on_close),
        }
    }
}

/// Where the settings live. An in-memory store has no file and never touches the disk.
#[derive(Debug, Clone, Default)]
pub struct SettingsFile {
    path: Option<PathBuf>,
}

impl SettingsFile {
    pub fn in_memory() -> Self {
        SettingsFile { path: None }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        SettingsFile { path: Some(path.into()) }
    }

    /// Reads the file. Missing: defaults. Unparseable JSON, a non-object or an unknown version:
    /// the file is renamed to `settings.json.invalid` and the defaults apply. A missing or
    /// non-boolean field falls back to its default.
    pub fn load(&self) -> Settings {
        let Some(path) = &self.path else {
            return Settings::default();
        };
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => return Settings::default(),
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                quarantine(path, "not valid UTF-8");
                return Settings::default();
            }
            Err(err) => {
                logger::warn(format!("could not read settings.json: {err}"));
                return Settings::default();
            }
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(err) => {
                quarantine(path, &format!("bad JSON: {err}"));
                return Settings::default();
            }
        };
        if value.get("version").and_then(Value::as_u64) != Some(FILE_VERSION) {
            quarantine(path, "unsupported version");
            return Settings::default();
        }
        let defaults = Settings::default();
        let flag = |key: &str, default: bool| value.get(key).and_then(Value::as_bool).unwrap_or(default);
        Settings {
            auto_start_local: flag("autoStartLocal", defaults.auto_start_local),
            stop_local_on_close: flag("stopLocalOnClose", defaults.stop_local_on_close),
        }
    }

    /// Atomic save: write `settings.json.tmp`, then rename over `settings.json`. IO errors are
    /// logged and swallowed; the in-memory value stays.
    pub fn save(&self, settings: &Settings) {
        let Some(path) = &self.path else { return };
        let body = json!({
            "version": FILE_VERSION,
            "autoStartLocal": settings.auto_start_local,
            "stopLocalOnClose": settings.stop_local_on_close,
        });
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(&body).map_err(std::io::Error::other)?;
            let mut tmp = path.as_os_str().to_owned();
            tmp.push(".tmp");
            let tmp = PathBuf::from(tmp);
            fs::write(&tmp, json)?;
            fs::rename(&tmp, path)
        })();
        if let Err(err) = result {
            logger::error(format!("could not save settings.json: {err}"));
        }
    }
}

fn quarantine(path: &Path, why: &str) {
    let mut invalid = path.as_os_str().to_owned();
    invalid.push(".invalid");
    match fs::rename(path, PathBuf::from(invalid)) {
        Ok(()) => logger::warn(format!("settings.json ignored ({why}); moved to settings.json.invalid")),
        Err(err) => logger::warn(format!("settings.json ignored ({why}); could not rename it: {err}")),
    }
}
