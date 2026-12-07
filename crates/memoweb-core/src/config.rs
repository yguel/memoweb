//! User settings, persisted as JSON.
//!
//! The core holds the settings and knows how to read and write them, but not
//! where they live: the standard directory is a platform matter and is
//! supplied by the platform crate. That keeps this crate free of assumptions
//! about the host.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store::StoreError;

/// Delay used between two window launches when none is configured.
pub const DEFAULT_RESTORE_DELAY_MS: u64 = 900;

/// How long to wait for a launched window to appear, by default.
pub const DEFAULT_WINDOW_TIMEOUT_MS: u64 = 8_000;

/// Settings the user can change from the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Directory snapshots are written to.
    pub save_directory: PathBuf,

    /// Pause between two window launches while restoring.
    ///
    /// Opening many windows at once makes a browser drop some of them, so
    /// restores are paced. Raise this on a slow machine.
    pub restore_delay_ms: u64,

    /// How long to wait for a launched window to show up before giving up on
    /// placing it. The tab is open either way; only the placement is lost.
    pub window_timeout_ms: u64,

    /// Whether to send restored windows to the desktop they came from.
    pub restore_desktop: bool,

    /// Whether to also restore each window's position and size.
    pub restore_geometry: bool,
}

impl Default for Config {
    fn default() -> Self {
        return Self {
            save_directory: PathBuf::from("."),
            restore_delay_ms: DEFAULT_RESTORE_DELAY_MS,
            window_timeout_ms: DEFAULT_WINDOW_TIMEOUT_MS,
            restore_desktop: true,
            restore_geometry: true,
        };
    }
}

impl Config {
    /// Where the snapshot written before windows are closed goes.
    ///
    /// A folder of its own inside the save folder. These are rescue copies,
    /// written because something is about to be taken off the screen, not
    /// because the user wanted a session; mixing them into the library would
    /// bury the sessions they do curate under one file per close.
    pub fn rescue_directory(&self) -> PathBuf {
        return self.save_directory.join("rescue");
    }

    /// Settings with `save_directory` pointing at `directory`.
    pub fn with_save_directory(directory: PathBuf) -> Self {
        return Self {
            save_directory: directory,
            ..Self::default()
        };
    }

    /// Read settings from `path`, falling back to the defaults when the file
    /// does not exist yet. A damaged file is an error: silently resetting the
    /// user's save directory would be worse than refusing to start.
    pub fn load(path: &Path, fallback_directory: PathBuf) -> Result<Self, StoreError> {
        if !path.exists() {
            return Ok(Self::with_save_directory(fallback_directory));
        }
        let text = fs::read_to_string(path).map_err(|source| {
            return StoreError::Io {
                path: path.to_path_buf(),
                source,
            };
        })?;
        let config: Config = serde_json::from_str(&text).map_err(|source| {
            return StoreError::Malformed {
                path: path.to_path_buf(),
                source,
            };
        })?;
        return Ok(config);
    }

    /// Write the settings to `path`, creating the parent directory.
    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| {
                return StoreError::Io {
                    path: parent.to_path_buf(),
                    source,
                };
            })?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|source| {
            return StoreError::Malformed {
                path: path.to_path_buf(),
                source,
            };
        })?;
        fs::write(path, json.as_bytes()).map_err(|source| {
            return StoreError::Io {
                path: path.to_path_buf(),
                source,
            };
        })?;
        return Ok(());
    }

    /// Clamp values a user could set to something unusable.
    pub fn sanitised(mut self) -> Self {
        self.restore_delay_ms = self.restore_delay_ms.clamp(0, 30_000);
        self.window_timeout_ms = self.window_timeout_ms.clamp(500, 120_000);
        return self;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_yields_defaults_with_the_given_directory() {
        let path = std::env::temp_dir().join("memoweb-no-such-config-98765.json");
        let config = Config::load(&path, PathBuf::from("/tmp/snapshots")).unwrap();
        assert_eq!(config.save_directory, PathBuf::from("/tmp/snapshots"));
        assert_eq!(config.restore_delay_ms, DEFAULT_RESTORE_DELAY_MS);
        assert!(config.restore_desktop);
    }

    #[test]
    fn save_then_load_round_trips() {
        let path = std::env::temp_dir()
            .join(format!("memoweb-config-{}", std::process::id()))
            .join("config.json");
        let mut config = Config::with_save_directory(PathBuf::from("/home/u/sessions"));
        config.restore_delay_ms = 1_500;
        config.restore_geometry = false;

        config.save(&path).unwrap();
        let loaded = Config::load(&path, PathBuf::from("/unused")).unwrap();
        assert_eq!(loaded, config);

        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn unknown_fields_and_missing_fields_are_tolerated() {
        let path =
            std::env::temp_dir().join(format!("memoweb-partial-{}.json", std::process::id()));
        fs::write(&path, br#"{"save_directory":"/data","future_option":true}"#).unwrap();

        let loaded = Config::load(&path, PathBuf::from("/unused")).unwrap();
        assert_eq!(loaded.save_directory, PathBuf::from("/data"));
        assert_eq!(loaded.restore_delay_ms, DEFAULT_RESTORE_DELAY_MS);

        fs::remove_file(&path).ok();
    }

    #[test]
    fn a_damaged_config_is_an_error() {
        let path = std::env::temp_dir().join(format!("memoweb-broken-{}.json", std::process::id()));
        fs::write(&path, b"{ broken").unwrap();
        assert!(Config::load(&path, PathBuf::from("/unused")).is_err());
        fs::remove_file(&path).ok();
    }

    #[test]
    fn sanitising_clamps_an_unusable_timeout() {
        let config = Config {
            window_timeout_ms: 0,
            restore_delay_ms: 10_000_000,
            ..Config::default()
        }
        .sanitised();
        assert_eq!(config.window_timeout_ms, 500);
        assert_eq!(config.restore_delay_ms, 30_000);
    }
}
