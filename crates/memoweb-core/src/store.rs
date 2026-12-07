//! Reading and writing snapshot files.
//!
//! A snapshot is one JSON file whose name carries its capture time, so that
//! saves accumulate instead of overwriting one another. Writes go to a
//! temporary file in the same directory and are then renamed, which is atomic
//! on a POSIX filesystem: an interrupted save can never leave a half-written
//! snapshot where a valid one used to be.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::SessionSnapshot;

/// Prefix of generated file names.
pub const FILE_PREFIX: &str = "memoweb";

/// Extension of snapshot files.
pub const FILE_EXTENSION: &str = "json";

/// Why a snapshot could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The file or directory could not be read or written.
    #[error("cannot access {path}: {source}")]
    Io {
        /// What we tried to access.
        path: PathBuf,
        /// The underlying failure.
        #[source]
        source: io::Error,
    },

    /// The file exists but is not valid JSON for a snapshot.
    #[error("{path} is not a valid snapshot: {source}")]
    Malformed {
        /// The offending file.
        path: PathBuf,
        /// Where decoding went wrong.
        #[source]
        source: serde_json::Error,
    },

    /// The file comes from a newer build of memoweb.
    #[error(
        "{path} was written in format version {found}, this build understands up to {supported}"
    )]
    UnsupportedVersion {
        /// The offending file.
        path: PathBuf,
        /// Version the file declares.
        found: u32,
        /// Highest version this build can read.
        supported: u32,
    },
}

/// Result of a store operation.
pub type StoreResult<T> = Result<T, StoreError>;

/// A snapshot file found on disk, described without loading all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotFile {
    /// Where the snapshot lives.
    pub path: PathBuf,
    /// Capture time as recorded inside the file.
    pub captured_at: String,
    /// The name the user gave it, if any.
    pub name: Option<String>,
    /// Whether it is marked as a favourite.
    pub favourite: bool,
    /// How many windows it holds.
    pub window_count: usize,
    /// How many of those a restore would reopen.
    pub enabled_window_count: usize,
    /// How many tabs it holds in total.
    pub tab_count: usize,
}

impl SnapshotFile {
    /// Build an entry describing `snapshot`, stored at `path`.
    pub fn describe(path: PathBuf, snapshot: &SessionSnapshot) -> Self {
        return Self {
            path,
            captured_at: snapshot.captured_at.clone(),
            name: snapshot.name.clone(),
            favourite: snapshot.favourite,
            window_count: snapshot.window_count(),
            enabled_window_count: snapshot.enabled_window_count(),
            tab_count: snapshot.tab_count(),
        };
    }

    /// What to call it: the user's name when there is one, else its date.
    pub fn display_name(&self) -> String {
        return match &self.name {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => crate::model::pretty_stamp(&self.captured_at),
        };
    }

    /// The file's own name on disk, which never changes when it is renamed.
    pub fn file_name(&self) -> String {
        return self
            .path
            .file_name()
            .map(|name| return name.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
}

/// Build the file name for a snapshot captured at `stamp`.
///
/// `stamp` is expected to be `YYYYmmdd-HHMMSS`; see
/// [`crate::ports::Clock::now_file_stamp`].
pub fn file_name_for(stamp: &str) -> String {
    return format!("{FILE_PREFIX}-{stamp}.{FILE_EXTENSION}");
}

/// Write a snapshot into `directory`, returning the path written.
///
/// The directory is created if missing. An existing file with the same name is
/// replaced, which only happens for two captures within the same second.
pub fn save(snapshot: &SessionSnapshot, directory: &Path, stamp: &str) -> StoreResult<PathBuf> {
    let target = directory.join(file_name_for(stamp));
    save_as(snapshot, &target)?;
    return Ok(target);
}

/// Write a snapshot to an exact path, replacing whatever was there.
///
/// This is how an edited session is written back: the file keeps its dated
/// name, so renaming a session or switching windows off never moves it.
pub fn save_as(snapshot: &SessionSnapshot, target: &Path) -> StoreResult<()> {
    if let Some(directory) = target.parent() {
        fs::create_dir_all(directory).map_err(|source| {
            return StoreError::Io {
                path: directory.to_path_buf(),
                source,
            };
        })?;
    }

    let json = serde_json::to_string_pretty(snapshot).map_err(|source| {
        return StoreError::Malformed {
            path: target.to_path_buf(),
            source,
        };
    })?;

    // Write beside the target so the rename stays on one filesystem, and the
    // replacement is atomic: an interrupted save cannot destroy the old file.
    let temporary = target.with_extension("json.part");
    fs::write(&temporary, json.as_bytes()).map_err(|source| {
        return StoreError::Io {
            path: temporary.clone(),
            source,
        };
    })?;
    fs::rename(&temporary, target).map_err(|source| {
        return StoreError::Io {
            path: target.to_path_buf(),
            source,
        };
    })?;

    return Ok(());
}

/// Change a session's name and favourite mark in place.
///
/// Both live inside the file, so a session carries its name with it when it
/// is copied or synchronised, and no separate index can fall out of step.
pub fn update_metadata(
    path: &Path,
    name: Option<String>,
    favourite: bool,
) -> StoreResult<SnapshotFile> {
    let mut snapshot = load(path)?;
    snapshot.name = name
        .map(|text| return text.trim().to_string())
        .filter(|text| {
            return !text.is_empty();
        });
    snapshot.favourite = favourite;
    save_as(&snapshot, path)?;
    return Ok(SnapshotFile::describe(path.to_path_buf(), &snapshot));
}

/// Write an edited session back over its own file.
///
/// Keeps the name and the favourite mark the file already carries. Those two
/// belong to the library and are changed through [`update_metadata`], from a
/// list that is alive at the same time as the session on screen; writing the
/// whole of what the interface holds would silently undo a rename made since
/// the session was opened. That is how a named session went back to showing
/// its date. The windows, in return, are taken entirely from `snapshot`.
pub fn save_edits(snapshot: &SessionSnapshot, path: &Path) -> StoreResult<()> {
    let mut written = snapshot.clone();
    // An unreadable file is no reason to refuse the write: there is then no
    // metadata to preserve, and the edit is what the user asked for.
    if let Ok(existing) = load(path) {
        written.name = existing.name;
        written.favourite = existing.favourite;
    }
    return save_as(&written, path);
}

/// Delete a snapshot file.
pub fn delete(path: &Path) -> StoreResult<()> {
    return fs::remove_file(path).map_err(|source| {
        return StoreError::Io {
            path: path.to_path_buf(),
            source,
        };
    });
}

/// Read a snapshot from `path`.
pub fn load(path: &Path) -> StoreResult<SessionSnapshot> {
    let text = fs::read_to_string(path).map_err(|source| {
        return StoreError::Io {
            path: path.to_path_buf(),
            source,
        };
    })?;
    let snapshot: SessionSnapshot = serde_json::from_str(&text).map_err(|source| {
        return StoreError::Malformed {
            path: path.to_path_buf(),
            source,
        };
    })?;

    // Refuse a file from a future version rather than misread its fields.
    if snapshot.format_version > crate::model::FORMAT_VERSION {
        return Err(StoreError::UnsupportedVersion {
            path: path.to_path_buf(),
            found: snapshot.format_version,
            supported: crate::model::FORMAT_VERSION,
        });
    }

    return Ok(snapshot);
}

/// List the snapshots in `directory`, most recent capture first.
///
/// A file that cannot be parsed is skipped rather than failing the listing, so
/// one damaged snapshot does not hide the others. A missing directory yields
/// an empty list: nothing has been saved yet.
pub fn list(directory: &Path) -> StoreResult<Vec<SnapshotFile>> {
    if !directory.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(directory).map_err(|source| {
        return StoreError::Io {
            path: directory.to_path_buf(),
            source,
        };
    })?;

    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| return e.to_str()) != Some(FILE_EXTENSION) {
            continue;
        }
        let Ok(snapshot) = load(&path) else {
            log::warn!("skipping unreadable snapshot {}", path.display());
            continue;
        };
        found.push(SnapshotFile::describe(path, &snapshot));
    }

    // Favourites first, then most recent. RFC 3339 with a fixed offset sorts
    // correctly as text, so no date parsing is needed to order them.
    found.sort_by(|a, b| {
        return b
            .favourite
            .cmp(&a.favourite)
            .then_with(|| return b.captured_at.cmp(&a.captured_at));
    });
    return Ok(found);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Browser, BrowserWindow, Desktop, Tab, WindowOrigin, WindowState};

    fn sample(captured_at: &str) -> SessionSnapshot {
        return SessionSnapshot::new(
            captured_at.to_string(),
            vec![Desktop {
                index: 0,
                name: "web".to_string(),
            }],
            vec![BrowserWindow {
                id: 1,
                browser: Browser::Chrome,
                desktop: Some(0),
                geometry: None,
                state: WindowState::Normal,
                active_tab: Some(0),
                tabs: vec![Tab::new(0, "https://example.org/", "Example")],
                origin: WindowOrigin::Joined,
                enabled: true,
                group: None,
                tags: Vec::new(),
                native_id: None,
            }],
        );
    }

    #[test]
    fn file_name_carries_the_stamp() {
        assert_eq!(
            file_name_for("20261203-184500"),
            "memoweb-20261203-184500.json"
        );
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = std::env::temp_dir().join(format!("memoweb-test-{}", std::process::id()));
        let snapshot = sample("2026-12-03T18:45:00+01:00");

        let path = save(&snapshot, &dir, "20261203-184500").unwrap();
        assert!(path.exists());
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, snapshot);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_leaves_no_temporary_file_behind() {
        let dir = std::env::temp_dir().join(format!("memoweb-tmp-{}", std::process::id()));
        save(
            &sample("2026-12-03T18:45:00+01:00"),
            &dir,
            "20261203-184500",
        )
        .unwrap();

        let leftovers: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| return e.path())
            .filter(|p| return p.to_string_lossy().contains("part"))
            .collect();
        assert!(leftovers.is_empty(), "found {leftovers:?}");

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn listing_is_most_recent_first() {
        let dir = std::env::temp_dir().join(format!("memoweb-list-{}", std::process::id()));
        save(
            &sample("2026-12-01T10:00:00+01:00"),
            &dir,
            "20261201-100000",
        )
        .unwrap();
        save(
            &sample("2026-12-03T10:00:00+01:00"),
            &dir,
            "20261203-100000",
        )
        .unwrap();

        let listed = list(&dir).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].captured_at, "2026-12-03T10:00:00+01:00");
        assert_eq!(listed[0].window_count, 1);
        assert_eq!(listed[0].tab_count, 1);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn listing_a_missing_directory_is_empty_not_an_error() {
        let dir = std::env::temp_dir().join("memoweb-does-not-exist-12345");
        assert!(list(&dir).unwrap().is_empty());
    }

    #[test]
    fn a_future_format_version_is_refused() {
        let dir = std::env::temp_dir().join(format!("memoweb-ver-{}", std::process::id()));
        let mut snapshot = sample("2026-12-03T18:45:00+01:00");
        snapshot.format_version = crate::model::FORMAT_VERSION + 1;
        let path = save(&snapshot, &dir, "20261203-184500").unwrap();

        assert!(matches!(
            load(&path),
            Err(StoreError::UnsupportedVersion { .. })
        ));

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_damaged_snapshot_is_skipped_by_the_listing() {
        let dir = std::env::temp_dir().join(format!("memoweb-bad-{}", std::process::id()));
        save(
            &sample("2026-12-03T10:00:00+01:00"),
            &dir,
            "20261203-100000",
        )
        .unwrap();
        fs::write(dir.join("memoweb-broken.json"), b"{ not json").unwrap();

        let listed = list(&dir).unwrap();
        assert_eq!(listed.len(), 1, "the valid snapshot is still listed");

        fs::remove_dir_all(&dir).ok();
    }
}
