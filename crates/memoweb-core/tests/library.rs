//! Naming, marking and editing saved sessions.
//!
//! A saved session is not only a backup: it can be given a name, kept at
//! hand as a favourite, pruned by switching windows off, and grown with
//! whatever is open now. These tests pin down how that behaves, including
//! that a file written by an older version still loads.

// An integration test is its own crate, so it does not inherit the lint
// settings from the library's crate root. See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use std::fs;
use std::path::PathBuf;

use memoweb_core::model::{
    Browser, BrowserWindow, Desktop, SessionSnapshot, Tab, WindowOrigin, WindowState,
};
use memoweb_core::store;

/// A temporary directory unique to the calling test.
fn temporary_directory(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("memoweb-lib-{tag}-{}", std::process::id()));
    fs::remove_dir_all(&path).ok();
    return path;
}

/// A window with one tab, on the given desktop.
fn window(id: u32, title: &str, desktop: Option<u32>) -> BrowserWindow {
    return BrowserWindow {
        id,
        browser: Browser::Chrome,
        desktop,
        geometry: None,
        state: WindowState::Normal,
        active_tab: Some(0),
        tabs: vec![Tab::new(0, format!("https://example.org/{id}"), title)],
        origin: WindowOrigin::Joined,
        enabled: true,
        group: None,
        tags: Vec::new(),
        native_id: None,
    };
}

/// A snapshot with the given windows and two named desktops.
fn snapshot(captured_at: &str, windows: Vec<BrowserWindow>) -> SessionSnapshot {
    return SessionSnapshot::new(
        captured_at.to_string(),
        vec![
            Desktop {
                index: 0,
                name: "web".to_string(),
            },
            Desktop {
                index: 1,
                name: "code".to_string(),
            },
        ],
        windows,
    );
}

#[test]
fn a_session_without_a_name_is_shown_by_its_date() {
    let session = snapshot("2026-12-05T12:00:00+01:00", vec![window(1, "A", Some(0))]);
    // Short enough to sit in a list beside twenty others.
    assert_eq!(session.display_name(), "2026-12-05 12:00");
}

#[test]
fn a_name_is_stored_inside_the_file_and_the_file_keeps_its_dated_name() {
    let directory = temporary_directory("naming");
    let session = snapshot("2026-12-05T12:00:00+01:00", vec![window(1, "A", Some(0))]);
    let path = store::save(&session, &directory, "20261205-120000").unwrap();
    assert_eq!(path.file_name().unwrap(), "memoweb-20261205-120000.json");

    let entry = store::update_metadata(&path, Some("Robotics reading".to_string()), true).unwrap();

    assert_eq!(entry.display_name(), "Robotics reading");
    assert!(entry.favourite);
    // Renaming must not move the file: the dated name is its identity.
    assert_eq!(entry.path, path);
    assert_eq!(entry.file_name(), "memoweb-20261205-120000.json");

    let reloaded = store::load(&path).unwrap();
    assert_eq!(reloaded.name.as_deref(), Some("Robotics reading"));
    assert!(reloaded.favourite);

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_blank_name_is_treated_as_no_name() {
    let directory = temporary_directory("blank");
    let session = snapshot("2026-12-05T12:00:00+01:00", vec![window(1, "A", Some(0))]);
    let path = store::save(&session, &directory, "20261205-120000").unwrap();

    let entry = store::update_metadata(&path, Some("   ".to_string()), false).unwrap();
    assert_eq!(entry.name, None);
    assert_eq!(entry.display_name(), "2026-12-05 12:00");

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn favourites_are_listed_before_the_rest_and_then_by_date() {
    let directory = temporary_directory("order");
    for (stamp, when) in [
        ("20261201-100000", "2026-12-01T10:00:00+01:00"),
        ("20261203-100000", "2026-12-03T10:00:00+01:00"),
        ("20261205-100000", "2026-12-05T10:00:00+01:00"),
    ] {
        store::save(
            &snapshot(when, vec![window(1, "A", Some(0))]),
            &directory,
            stamp,
        )
        .unwrap();
    }
    // Mark the oldest as a favourite; it must still come first.
    let oldest = directory.join("memoweb-20261201-100000.json");
    store::update_metadata(&oldest, Some("Keep me".to_string()), true).unwrap();

    let listed = store::list(&directory).unwrap();
    let names: Vec<String> = listed
        .iter()
        .map(|entry| return entry.display_name())
        .collect();
    assert_eq!(
        names,
        vec!["Keep me", "2026-12-05 10:00", "2026-12-03 10:00"]
    );

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_window_can_be_switched_off_without_losing_it() {
    let mut session = snapshot(
        "2026-12-05T12:00:00+01:00",
        vec![window(1, "A", Some(0)), window(2, "B", Some(1))],
    );

    assert!(session.set_window_enabled(2, false));
    assert_eq!(session.window_count(), 2, "the window is still recorded");
    assert_eq!(session.enabled_window_count(), 1);

    assert!(session.set_window_enabled(2, true));
    assert_eq!(session.enabled_window_count(), 2);

    assert!(!session.set_window_enabled(99, false), "no such window");
}

#[test]
fn a_whole_desktop_can_be_switched_off_at_once() {
    let mut session = snapshot(
        "2026-12-05T12:00:00+01:00",
        vec![
            window(1, "A", Some(0)),
            window(2, "B", Some(0)),
            window(3, "C", Some(1)),
        ],
    );

    assert_eq!(session.set_desktop_enabled(0, false), 2);
    assert_eq!(session.enabled_window_count(), 1);
}

#[test]
fn a_window_can_be_removed_outright() {
    let mut session = snapshot(
        "2026-12-05T12:00:00+01:00",
        vec![window(1, "A", Some(0)), window(2, "B", Some(0))],
    );

    assert!(session.remove_window(1));
    assert_eq!(session.window_count(), 1);
    assert!(!session.remove_window(1), "already gone");
}

#[test]
fn added_windows_are_renumbered_so_identifiers_never_collide() {
    let mut session = snapshot(
        "2026-12-05T12:00:00+01:00",
        vec![
            window(1, "Existing", Some(0)),
            window(2, "Also here", Some(0)),
        ],
    );

    // The incoming windows were numbered in their own capture and start at 1.
    let added = session.add_windows(vec![
        window(1, "New one", Some(1)),
        window(2, "New two", Some(1)),
    ]);

    assert_eq!(added, 2);
    assert_eq!(session.window_count(), 4);
    let ids: Vec<u32> = session
        .windows
        .iter()
        .map(|candidate| return candidate.id)
        .collect();
    assert_eq!(ids, vec![1, 2, 3, 4]);

    // The titles survived the renumbering, in order.
    let titles: Vec<&str> = session
        .windows
        .iter()
        .map(|candidate| return candidate.display_title())
        .collect();
    assert_eq!(titles, vec!["Existing", "Also here", "New one", "New two"]);
}

#[test]
fn adding_windows_records_a_desktop_the_session_had_never_seen() {
    let mut session = snapshot("2026-12-05T12:00:00+01:00", vec![window(1, "A", Some(0))]);
    assert_eq!(session.desktops.len(), 2);

    session.add_windows(vec![window(1, "Elsewhere", Some(7))]);

    assert!(
        session.desktops.iter().any(|d| return d.index == 7),
        "desktop 7 must appear in the layout, even unnamed"
    );
    // Still sorted, so the interface can list them in order.
    let indices: Vec<u32> = session
        .desktops
        .iter()
        .map(|desktop| return desktop.index)
        .collect();
    assert_eq!(indices, vec![0, 1, 7]);
}

#[test]
fn an_edited_session_is_written_back_over_the_same_file() {
    let directory = temporary_directory("edit");
    let session = snapshot(
        "2026-12-05T12:00:00+01:00",
        vec![window(1, "A", Some(0)), window(2, "B", Some(1))],
    );
    let path = store::save(&session, &directory, "20261205-120000").unwrap();

    let mut edited = store::load(&path).unwrap();
    edited.set_window_enabled(2, false);
    edited.name = Some("Pruned".to_string());
    store::save_as(&edited, &path).unwrap();

    let reloaded = store::load(&path).unwrap();
    assert_eq!(reloaded.enabled_window_count(), 1);
    assert_eq!(reloaded.display_name(), "Pruned");
    assert_eq!(
        fs::read_dir(&directory).unwrap().count(),
        1,
        "editing must not leave a second file behind"
    );

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_session_can_be_deleted() {
    let directory = temporary_directory("delete");
    let session = snapshot("2026-12-05T12:00:00+01:00", vec![window(1, "A", Some(0))]);
    let path = store::save(&session, &directory, "20261205-120000").unwrap();
    assert_eq!(store::list(&directory).unwrap().len(), 1);

    store::delete(&path).unwrap();

    assert!(store::list(&directory).unwrap().is_empty());
    assert!(store::delete(&path).is_err(), "deleting twice is an error");

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_file_written_by_version_one_still_loads() {
    // Version 1 knew nothing of names, favourites or disabled windows. Such a
    // file must keep working, with every window enabled.
    let directory = temporary_directory("v1");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("memoweb-20261101-090000.json");
    fs::write(
        &path,
        br#"{
          "format_version": 1,
          "captured_at": "2026-11-01T09:00:00+01:00",
          "hostname": "oldmachine",
          "desktops": [ { "index": 0, "name": "web" } ],
          "windows": [
            {
              "id": 1,
              "browser": "chrome",
              "desktop": 0,
              "state": "normal",
              "active_tab": 0,
              "origin": "joined",
              "tabs": [
                { "index": 0, "url": "https://example.org/", "title": "Example" }
              ]
            }
          ]
        }"#,
    )
    .unwrap();

    let loaded = store::load(&path).expect("a version 1 file must still load");

    assert_eq!(loaded.window_count(), 1);
    assert_eq!(
        loaded.enabled_window_count(),
        1,
        "windows default to enabled"
    );
    assert_eq!(loaded.name, None);
    assert!(!loaded.favourite);
    assert_eq!(loaded.display_name(), "2026-11-01 09:00");

    fs::remove_dir_all(&directory).ok();
}

/// Reported from use: a session that had been named went back to showing
/// its date after its windows were edited. The name lives in the same file
/// as the windows, and the interface holds a copy of it from the moment the
/// session was opened, so writing that copy back undid a rename made in the
/// meantime. The file is the authority for the name and the star.
#[test]
fn naming_a_session_survives_the_next_edit_of_its_windows() {
    let directory = temporary_directory("name-survives-edit");
    let original = snapshot(
        "2026-12-07T08:45:59+01:00",
        vec![window(1, "First", Some(0))],
    );
    let path = store::save(&original, &directory, "20261207-084559").expect("save");

    // Named and starred from the library, as the list does it.
    store::update_metadata(&path, Some("Robotics reading".to_string()), true).expect("name it");

    // What the interface has held since before the rename: the same windows,
    // no name, not a favourite. One window is switched off, the edit being
    // made.
    let mut edited = original.clone();
    edited.windows[0].enabled = false;
    assert_eq!(edited.name, None, "the copy on screen never knew the name");

    store::save_edits(&edited, &path).expect("write the edit back");

    let reloaded = store::load(&path).expect("load");
    assert_eq!(reloaded.name.as_deref(), Some("Robotics reading"));
    assert!(reloaded.favourite, "the star survived too");
    assert!(!reloaded.windows[0].enabled, "and the edit was written");

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_set_of_windows_can_be_sent_to_another_desktop() {
    let mut session = snapshot(
        "2026-12-07T10:00:00+01:00",
        vec![
            window(1, "First", Some(0)),
            window(2, "Second", Some(0)),
            window(3, "Third", Some(1)),
        ],
    );

    let moved = session.set_windows_desktop(&[1, 3], Some(7));

    assert_eq!(moved, 2);
    assert_eq!(session.windows[0].desktop, Some(7));
    assert_eq!(session.windows[1].desktop, Some(0), "untouched");
    assert_eq!(session.windows[2].desktop, Some(7));
    assert!(
        session.desktops.iter().any(|d| return d.index == 7),
        "a desktop the session had never seen is added to its layout, so \
         the list and the windows agree"
    );
    assert_eq!(
        session.set_windows_desktop(&[1], Some(7)),
        0,
        "a window already there is not a change"
    );
}

#[test]
fn a_selection_can_be_turned_the_other_way_round() {
    let mut off = window(2, "Second", Some(0));
    off.enabled = false;
    let mut session = snapshot(
        "2026-12-07T10:00:00+01:00",
        vec![
            window(1, "First", Some(0)),
            off,
            window(3, "Third", Some(1)),
        ],
    );

    // A selection that straddles both states keeps its shape: this is not
    // "enable all" with another name.
    let changed = session.toggle_windows_enabled(&[1, 2]);

    assert_eq!(changed, 2);
    assert!(!session.windows[0].enabled);
    assert!(session.windows[1].enabled);
    assert!(session.windows[2].enabled, "outside the selection");
}

#[test]
fn a_set_of_windows_can_be_removed_at_once() {
    let mut session = snapshot(
        "2026-12-07T10:00:00+01:00",
        vec![
            window(1, "First", Some(0)),
            window(2, "Second", Some(0)),
            window(3, "Third", Some(1)),
        ],
    );

    assert_eq!(session.remove_windows(&[1, 3]), 2);
    assert_eq!(session.window_count(), 1);
    assert_eq!(session.windows[0].id, 2, "identifiers are left alone");
    assert_eq!(session.remove_windows(&[99]), 0);
}

#[test]
fn copying_a_session_can_keep_only_what_is_switched_on() {
    let mut off = window(2, "Second", Some(0));
    off.enabled = false;
    let mut session = snapshot(
        "2026-12-07T10:00:00+01:00",
        vec![
            window(1, "First", Some(0)),
            off,
            window(3, "Third", Some(1)),
        ],
    );
    session.name = Some("Robotics reading".to_string());
    session.favourite = true;

    let whole = session.copy_of(false);
    assert_eq!(whole.window_count(), 3);
    assert!(
        !whole.windows[1].enabled,
        "the whole copy keeps the pruning"
    );

    let pruned = session.copy_of(true);
    assert_eq!(pruned.window_count(), 2);
    assert!(
        pruned.windows.iter().all(|window| return window.enabled),
        "a copy of a selection is the selection"
    );
    assert_eq!(
        pruned.name, None,
        "the name belongs to the file, not the copy"
    );
    assert!(!pruned.favourite);
    assert_eq!(
        session.window_count(),
        3,
        "the session copied from is untouched"
    );
}
