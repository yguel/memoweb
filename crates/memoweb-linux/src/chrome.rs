//! Reading Chrome's open tabs, and reopening windows.
//!
//! Chrome offers no interface for listing its tabs. Its remote debugging
//! protocol would, but only if the browser had been started with
//! `--remote-debugging-port`, which cannot be arranged for a browser that is
//! already running and which would be an unpleasant thing to require. The
//! session files Chrome keeps for crash recovery are therefore the only source
//! that works on a live browser, and they are what [`ChromeTabSource`] reads.
//!
//! Those files are opened read only. Writing to them would race with the
//! running browser and could corrupt the state it falls back on after a crash,
//! so restoring is done by launching the browser with addresses on its command
//! line instead; see [`CommandLineLauncher`].

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use memoweb_core::model::{Browser, BrowserWindow};
use memoweb_core::ports::{BrowserLauncher, PortError, PortResult, TabSource};
use memoweb_core::snss;

/// Directory inside a profile that holds the session files.
const SESSIONS_DIR: &str = "Sessions";

/// Prefix of the files describing windows and tabs.
const SESSION_FILE_PREFIX: &str = "Session_";

/// Profile directory name Chrome uses unless told otherwise.
const DEFAULT_PROFILE: &str = "Default";

/// How far behind the freshest session file a profile may be and still count
/// as open.
///
/// Chrome rewrites the session file of a running profile as the user browses,
/// so a profile closed weeks ago keeps a file with an old timestamp. Reading
/// it would invent windows that are not open anywhere, which then show up as
/// unmatched. Half an hour is wide enough for a profile left idle and narrow
/// enough to exclude a profile that is simply not running.
const STALE_AFTER: Duration = Duration::from_secs(30 * 60);

/// Where a browser keeps its profiles, as absolute paths to try in order.
///
/// Both the packaged and the Snap layouts are listed because a Snap build
/// cannot see the ordinary location.
pub fn profile_roots(browser: Browser, home: &Path) -> Vec<PathBuf> {
    return match browser {
        Browser::Chrome => vec![
            home.join(".config/google-chrome"),
            home.join("snap/chromium/common/chrome"),
        ],
        Browser::Chromium => vec![
            home.join(".config/chromium"),
            home.join("snap/chromium/common/chromium"),
            home.join(".var/app/org.chromium.Chromium/config/chromium"),
        ],
        // Firefox does not use this format; it is handled by its own source.
        Browser::Firefox => Vec::new(),
    };
}

/// A profile directory that holds session files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeProfile {
    /// Path of the profile directory, for instance `.../google-chrome/Default`.
    pub directory: PathBuf,
    /// Profile name as it appears on disk, such as `Default` or `Profile 1`.
    pub name: String,
}

impl ChromeProfile {
    /// Every profile under `root` that has a `Sessions` directory.
    ///
    /// `Default` comes first when present, because that is the profile a user
    /// without a deliberate second profile is in.
    pub fn discover(root: &Path) -> Vec<Self> {
        if !root.is_dir() {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(root) else {
            return Vec::new();
        };

        let mut profiles: Vec<Self> = entries
            .flatten()
            .map(|entry| return entry.path())
            .filter(|path| return path.join(SESSIONS_DIR).is_dir())
            .map(|path| {
                let name = path
                    .file_name()
                    .map(|name| return name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Self {
                    directory: path,
                    name,
                };
            })
            .collect();

        profiles.sort_by(|a, b| {
            let rank = |profile: &Self| return u8::from(profile.name != DEFAULT_PROFILE);
            return rank(a).cmp(&rank(b)).then(a.name.cmp(&b.name));
        });
        return profiles;
    }

    /// Last modification time of this profile's current session file.
    pub fn last_written(&self) -> Option<SystemTime> {
        let path = self.current_session_file()?;
        return fs::metadata(&path)
            .and_then(|data| return data.modified())
            .ok();
    }

    /// The session file describing the windows open right now.
    ///
    /// A profile holds the current session and the previous one; the current
    /// one is the most recently written, so the newest file wins.
    pub fn current_session_file(&self) -> Option<PathBuf> {
        let entries = fs::read_dir(self.directory.join(SESSIONS_DIR)).ok()?;
        return entries
            .flatten()
            .map(|entry| return entry.path())
            .filter(|path| {
                return path
                    .file_name()
                    .and_then(|name| return name.to_str())
                    .is_some_and(|name| return name.starts_with(SESSION_FILE_PREFIX));
            })
            .max_by_key(|path| {
                return fs::metadata(path)
                    .and_then(|data| return data.modified())
                    .ok();
            });
    }
}

/// Reads the open windows of a Chromium-family browser from its session files.
pub struct ChromeTabSource {
    browser: Browser,
    profiles: Vec<ChromeProfile>,
}

impl ChromeTabSource {
    /// Find the profiles of `browser` under the user's home directory.
    pub fn discover(browser: Browser, home: &Path) -> Self {
        let profiles = profile_roots(browser, home)
            .iter()
            .flat_map(|root| return ChromeProfile::discover(root))
            .collect();
        return Self { browser, profiles };
    }

    /// Build a source over profiles already located.
    pub fn with_profiles(browser: Browser, profiles: Vec<ChromeProfile>) -> Self {
        return Self { browser, profiles };
    }

    /// The profiles this source will read.
    pub fn profiles(&self) -> &[ChromeProfile] {
        return &self.profiles;
    }

    /// Whether anything was found to read.
    pub fn is_available(&self) -> bool {
        return self
            .profiles
            .iter()
            .any(|profile| return profile.current_session_file().is_some());
    }

    /// The profiles that look like they belong to a running browser.
    ///
    /// Keeps every profile whose session file was written within
    /// [`STALE_AFTER`] of the freshest one, and all of them when no timestamp
    /// can be read at all, so an unreadable timestamp never hides a window.
    pub fn live_profiles(&self) -> Vec<&ChromeProfile> {
        let newest = self
            .profiles
            .iter()
            .filter_map(|profile| return profile.last_written())
            .max();
        let Some(newest) = newest else {
            return self.profiles.iter().collect();
        };
        return self
            .profiles
            .iter()
            .filter(|profile| {
                return match profile.last_written() {
                    Some(written) => {
                        newest
                            .duration_since(written)
                            .is_ok_and(|age| return age <= STALE_AFTER)
                            || written >= newest
                    }
                    // No timestamp: keep it rather than lose its windows.
                    None => true,
                };
            })
            .collect();
    }
}

impl TabSource for ChromeTabSource {
    fn browser(&self) -> Browser {
        return self.browser;
    }

    fn read_windows(&self) -> PortResult<Vec<BrowserWindow>> {
        if self.profiles.is_empty() {
            return Err(PortError::SessionUnreadable {
                browser: "Chromium family",
                reason: "no profile directory was found".to_string(),
            });
        }

        let mut windows = Vec::new();
        let mut failures = Vec::new();

        for profile in self.live_profiles() {
            let Some(path) = profile.current_session_file() else {
                continue;
            };
            // Chrome may be writing to this file; a short read is handled by
            // the decoder, which stops at the first incomplete command.
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    failures.push(format!("{}: {error}", path.display()));
                    continue;
                }
            };
            match snss::session::decode(&bytes) {
                Ok(session) => windows.extend(session.to_browser_windows(self.browser)),
                Err(error) => failures.push(format!("{}: {error}", path.display())),
            }
        }

        if windows.is_empty() && !failures.is_empty() {
            return Err(PortError::SessionUnreadable {
                browser: "Chromium family",
                reason: failures.join("; "),
            });
        }
        return Ok(windows);
    }
}

/// Opens browser windows by running the browser's own command.
///
/// Passing several addresses to `--new-window` puts them in one window, the
/// first as the active tab, which is exactly the shape a captured window has.
pub struct CommandLineLauncher {
    /// Executable to run instead of the browser's default name, if any.
    command_override: Option<String>,
}

impl Default for CommandLineLauncher {
    fn default() -> Self {
        return Self::new();
    }
}

impl CommandLineLauncher {
    /// A launcher that runs each browser's usual command.
    pub fn new() -> Self {
        return Self {
            command_override: None,
        };
    }

    /// A launcher that always runs `command`, for an unusual installation.
    pub fn with_command(command: impl Into<String>) -> Self {
        return Self {
            command_override: Some(command.into()),
        };
    }

    /// Command used for `browser`.
    fn command_for(&self, browser: Browser) -> String {
        return self
            .command_override
            .clone()
            .unwrap_or_else(|| return browser.command().to_string());
    }
}

impl BrowserLauncher for CommandLineLauncher {
    fn open_window(&self, browser: Browser, urls: &[String]) -> PortResult<()> {
        if urls.is_empty() {
            return Err(PortError::LaunchFailed {
                command: self.command_for(browser),
                reason: "no address to open".to_string(),
            });
        }

        let command = self.command_for(browser);
        let mut child = Command::new(&command);
        child.arg("--new-window");
        // Stop a leading "-" in a stored address from being read as a flag.
        child.arg("--");
        child.args(urls);
        // The browser keeps running after us; its output is not ours to show.
        child
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let spawned = child.spawn().map_err(|error| {
            return PortError::LaunchFailed {
                command: command.clone(),
                reason: error.to_string(),
            };
        })?;

        // The process we start hands the addresses to the running browser and
        // exits at once. Reaping it keeps no zombie behind; a browser that has
        // to start from scratch takes longer, so do not wait for it.
        drop(spawned);
        return Ok(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a fake profile tree under a temporary directory.
    fn temporary_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("memoweb-{tag}-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        return root;
    }

    #[test]
    fn default_profile_is_discovered_first() {
        let root = temporary_root("profiles");
        for name in ["Profile 1", "Default", "Profile 2"] {
            fs::create_dir_all(root.join(name).join(SESSIONS_DIR)).unwrap();
        }
        // A directory without Sessions is not a profile we can read.
        fs::create_dir_all(root.join("System Profile")).unwrap();

        let profiles = ChromeProfile::discover(&root);
        let names: Vec<&str> = profiles
            .iter()
            .map(|profile| return profile.name.as_str())
            .collect();
        assert_eq!(names, vec!["Default", "Profile 1", "Profile 2"]);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_missing_root_yields_no_profile() {
        assert!(ChromeProfile::discover(Path::new("/nonexistent/memoweb")).is_empty());
    }

    #[test]
    fn the_newest_session_file_is_the_current_one() {
        let root = temporary_root("sessions");
        let sessions = root.join(DEFAULT_PROFILE).join(SESSIONS_DIR);
        fs::create_dir_all(&sessions).unwrap();

        // Both files exist; only the newer one describes the live windows.
        fs::write(sessions.join("Session_1000"), b"old").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(sessions.join("Session_2000"), b"new").unwrap();
        // Tab restore files share the directory but not the prefix.
        fs::write(sessions.join("Tabs_3000"), b"other").unwrap();

        let profile = ChromeProfile {
            directory: root.join(DEFAULT_PROFILE),
            name: DEFAULT_PROFILE.to_string(),
        };
        let current = profile.current_session_file().unwrap();
        assert_eq!(current.file_name().unwrap(), "Session_2000");

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_profile_without_a_session_file_has_none() {
        let root = temporary_root("empty");
        fs::create_dir_all(root.join(DEFAULT_PROFILE).join(SESSIONS_DIR)).unwrap();
        let profile = ChromeProfile {
            directory: root.join(DEFAULT_PROFILE),
            name: DEFAULT_PROFILE.to_string(),
        };
        assert!(profile.current_session_file().is_none());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reading_with_no_profile_is_an_error() {
        let source = ChromeTabSource::with_profiles(Browser::Chrome, Vec::new());
        assert!(matches!(
            source.read_windows(),
            Err(PortError::SessionUnreadable { .. })
        ));
        assert!(!source.is_available());
    }

    #[test]
    fn a_damaged_session_file_is_reported() {
        let root = temporary_root("damaged");
        let sessions = root.join(DEFAULT_PROFILE).join(SESSIONS_DIR);
        fs::create_dir_all(&sessions).unwrap();
        fs::write(sessions.join("Session_1"), b"NOT AN SNSS FILE").unwrap();

        let source = ChromeTabSource::with_profiles(
            Browser::Chrome,
            vec![ChromeProfile {
                directory: root.join(DEFAULT_PROFILE),
                name: DEFAULT_PROFILE.to_string(),
            }],
        );
        assert!(source.read_windows().is_err());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn launching_without_an_address_is_refused() {
        let launcher = CommandLineLauncher::new();
        assert!(matches!(
            launcher.open_window(Browser::Chrome, &[]),
            Err(PortError::LaunchFailed { .. })
        ));
    }

    #[test]
    fn a_missing_browser_binary_is_reported() {
        let launcher = CommandLineLauncher::with_command("memoweb-no-such-browser");
        let error = launcher
            .open_window(Browser::Chrome, &["https://example.org/".to_string()])
            .unwrap_err();
        assert!(matches!(error, PortError::LaunchFailed { .. }));
    }

    #[test]
    fn profile_roots_cover_the_packaged_and_snap_layouts() {
        let home = Path::new("/home/someone");
        let roots = profile_roots(Browser::Chrome, home);
        assert!(roots.contains(&home.join(".config/google-chrome")));
        assert!(profile_roots(Browser::Firefox, home).is_empty());
    }
}

#[cfg(test)]
mod freshness_tests {
    use super::*;
    use std::time::Duration;

    /// Create a profile whose session file is `age` old.
    fn profile_aged(root: &Path, name: &str, age: Duration) -> ChromeProfile {
        let directory = root.join(name);
        fs::create_dir_all(directory.join(SESSIONS_DIR)).unwrap();
        let file = directory.join(SESSIONS_DIR).join("Session_1");
        fs::write(&file, b"SNSS\x03\0\0\0").unwrap();

        // Backdate the file so the freshness rule has something to act on.
        let when = SystemTime::now() - age;
        let times = fs::FileTimes::new().set_modified(when);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(times)
            .unwrap();

        return ChromeProfile {
            directory,
            name: name.to_string(),
        };
    }

    #[test]
    fn a_profile_closed_long_ago_is_not_read() {
        let root = std::env::temp_dir().join(format!("memoweb-stale-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();

        let live = profile_aged(&root, "Default", Duration::from_secs(5));
        let stale = profile_aged(&root, "Profile 2", Duration::from_secs(60 * 60 * 24 * 30));

        let source = ChromeTabSource::with_profiles(Browser::Chrome, vec![live, stale]);
        let kept: Vec<&str> = source
            .live_profiles()
            .iter()
            .map(|profile| return profile.name.as_str())
            .collect();
        assert_eq!(kept, vec!["Default"]);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn two_profiles_open_at_once_are_both_read() {
        let root = std::env::temp_dir().join(format!("memoweb-both-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();

        let first = profile_aged(&root, "Default", Duration::from_secs(10));
        let second = profile_aged(&root, "Profile 2", Duration::from_secs(120));

        let source = ChromeTabSource::with_profiles(Browser::Chrome, vec![first, second]);
        assert_eq!(source.live_profiles().len(), 2);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_profile_with_no_session_file_is_kept_but_contributes_nothing() {
        let root = std::env::temp_dir().join(format!("memoweb-nofile-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("Default").join(SESSIONS_DIR)).unwrap();

        let source = ChromeTabSource::with_profiles(
            Browser::Chrome,
            vec![ChromeProfile {
                directory: root.join("Default"),
                name: "Default".to_string(),
            }],
        );
        assert_eq!(source.live_profiles().len(), 1);
        assert!(source.read_windows().unwrap().is_empty());

        fs::remove_dir_all(&root).ok();
    }
}
