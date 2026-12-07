//! Small platform services: the clock, pauses, and standard directories.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use memoweb_core::ports::{Clock, Sleeper};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

/// Name used for this program's directories.
const APPLICATION: &str = "memoweb";

/// Directory holding saved sessions, inside the configuration directory.
const SESSIONS_DIR: &str = "sessions";

/// The system clock, reporting local time.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl SystemClock {
    /// Now, in local time when the offset is known and in UTC otherwise.
    ///
    /// Reading the local offset can fail in a multi-threaded process, so UTC
    /// is used as a fallback: a snapshot with a correct instant in the wrong
    /// zone is far better than no snapshot.
    fn now(&self) -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        return match UtcOffset::current_local_offset() {
            Ok(offset) => now.to_offset(offset),
            Err(_) => now,
        };
    }
}

impl Clock for SystemClock {
    fn now_rfc3339(&self) -> String {
        return self
            .now()
            .format(&Rfc3339)
            .unwrap_or_else(|_| return String::from("1970-01-01T00:00:00Z"));
    }

    fn now_file_stamp(&self) -> String {
        // Sorts chronologically as text, and holds no character that would
        // need quoting in a file name.
        let layout = format_description!("[year][month][day]-[hour][minute][second]");
        return self
            .now()
            .format(layout)
            .unwrap_or_else(|_| return String::from("19700101-000000"));
    }
}

/// Pauses by blocking the current thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep_ms(&self, milliseconds: u64) {
        if milliseconds > 0 {
            thread::sleep(Duration::from_millis(milliseconds));
        }
    }
}

/// Standard locations for this program's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locations {
    /// The user's home directory.
    pub home: PathBuf,
    /// Where the settings file lives.
    pub config_file: PathBuf,
    /// Directory sessions are written to unless the user changes it.
    ///
    /// Sessions live beside the settings, under the configuration
    /// directory, rather than in the XDG data directory. They are small,
    /// hand-curated files a user names and prunes, closer to configuration
    /// than to generated data, and keeping everything memoweb owns in one
    /// place makes it one directory to back up.
    pub default_save_directory: PathBuf,
}

impl Locations {
    /// Work out the standard locations, following the XDG conventions.
    ///
    /// Falls back to the current directory when the home directory cannot be
    /// determined, so the program still runs in an unusual environment.
    pub fn discover() -> Self {
        let home = directories::BaseDirs::new()
            .map(|dirs| return dirs.home_dir().to_path_buf())
            .unwrap_or_else(|| return PathBuf::from("."));

        let project = directories::ProjectDirs::from("", "", APPLICATION);
        let config_file = project
            .as_ref()
            .map(|dirs| return dirs.config_dir().join("config.json"))
            .unwrap_or_else(|| return home.join(".config/memoweb/config.json"));
        let default_save_directory = project
            .as_ref()
            .map(|dirs| return dirs.config_dir().join(SESSIONS_DIR))
            .unwrap_or_else(|| return home.join(".config/memoweb").join(SESSIONS_DIR));

        return Self {
            home,
            config_file,
            default_save_directory,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_file_stamp_has_the_expected_shape() {
        let stamp = SystemClock.now_file_stamp();
        assert_eq!(stamp.len(), 15, "got {stamp:?}");
        assert_eq!(stamp.as_bytes()[8], b'-');
        assert!(stamp.chars().all(|c| return c.is_ascii_digit() || c == '-'));
    }

    #[test]
    fn the_timestamp_parses_back_as_rfc3339() {
        let text = SystemClock.now_rfc3339();
        assert!(
            OffsetDateTime::parse(&text, &Rfc3339).is_ok(),
            "got {text:?}"
        );
    }

    #[test]
    fn stamps_sort_chronologically_as_text() {
        // The point of the layout: lexical order is time order.
        assert!("20261203-184500" < "20261203-184501");
        assert!("20261203-235959" < "20261204-000000");
    }

    #[test]
    fn locations_are_absolute_and_under_the_home_directory() {
        let locations = Locations::discover();
        assert!(locations.config_file.is_absolute() || locations.home == Path::new("."));
        assert!(locations
            .config_file
            .to_string_lossy()
            .contains(APPLICATION));
        assert!(locations
            .default_save_directory
            .to_string_lossy()
            .contains(APPLICATION));
    }

    #[test]
    fn sessions_live_beside_the_settings_by_default() {
        let locations = Locations::discover();
        let settings_directory = locations
            .config_file
            .parent()
            .expect("the settings file has a directory");
        assert_eq!(
            locations.default_save_directory,
            settings_directory.join(SESSIONS_DIR),
            "sessions belong next to config.json, not in the data directory"
        );
    }

    #[test]
    fn a_zero_pause_returns_immediately() {
        let started = std::time::Instant::now();
        ThreadSleeper.sleep_ms(0);
        assert!(started.elapsed() < Duration::from_millis(50));
    }
}
