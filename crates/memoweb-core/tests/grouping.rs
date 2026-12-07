//! Grouping and tagging the windows of a saved session.
//!
//! A session of a hundred windows is unusable as a flat list. A window may
//! be put in one group, which names a part of the session, and carry any
//! number of tags, which cut across it. Both are handles: switch a whole
//! group off, reopen only one tag.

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
    let path = std::env::temp_dir().join(format!("memoweb-grp-{tag}-{}", std::process::id()));
    fs::remove_dir_all(&path).ok();
    return path;
}

/// A window with one tab.
fn window(id: u32, title: &str) -> BrowserWindow {
    return BrowserWindow {
        id,
        browser: Browser::Chrome,
        desktop: Some(0),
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

/// A session of four windows.
fn session() -> SessionSnapshot {
    return SessionSnapshot::new(
        "2026-12-05T12:00:00+01:00".to_string(),
        vec![Desktop {
            index: 0,
            name: "ia".to_string(),
        }],
        vec![
            window(1, "Paper one"),
            window(2, "Paper two"),
            window(3, "Mail"),
            window(4, "Calendar"),
        ],
    );
}

#[test]
fn a_window_belongs_to_at_most_one_group() {
    let mut session = session();
    session.set_group(&[1, 2], Some("Reading"));
    session.set_group(&[2], Some("Writing"));

    // The second assignment replaces the first; it does not add to it.
    assert_eq!(session.windows_in_group("Reading"), vec![1]);
    assert_eq!(session.windows_in_group("Writing"), vec![2]);
    assert_eq!(session.groups(), vec!["Reading", "Writing"]);
}

#[test]
fn clearing_the_group_of_its_last_window_dissolves_it() {
    let mut session = session();
    session.set_group(&[1, 2], Some("Reading"));
    assert_eq!(session.groups(), vec!["Reading"]);

    session.set_group(&[1, 2], None);
    assert!(session.groups().is_empty(), "a group is only its members");
}

#[test]
fn a_group_can_be_renamed_without_losing_its_windows() {
    let mut session = session();
    session.set_group(&[1, 3], Some("Reading"));

    assert_eq!(session.rename_group("Reading", "Robotics"), 2);
    assert_eq!(session.windows_in_group("Robotics"), vec![1, 3]);
    assert!(session.windows_in_group("Reading").is_empty());
}

#[test]
fn a_window_carries_several_tags_kept_sorted_and_unique() {
    let mut session = session();
    session.add_tag(&[1], "urgent");
    session.add_tag(&[1], "paper");
    // Asking twice changes nothing, and says so.
    assert_eq!(session.add_tag(&[1], "paper"), 0);

    let window = &session.windows[0];
    assert_eq!(window.tags, vec!["paper", "urgent"]);
    assert!(window.has_tag("urgent"));
}

#[test]
fn a_tag_cuts_across_groups() {
    let mut session = session();
    session.set_group(&[1, 2], Some("Reading"));
    session.set_group(&[3, 4], Some("Admin"));
    session.add_tag(&[2, 3], "today");

    // The point of a tag: it answers a question a group cannot.
    assert_eq!(session.windows_with_tag("today"), vec![2, 3]);
    assert_eq!(session.tags(), vec!["today"]);
}

#[test]
fn a_whole_group_is_switched_off_at_once() {
    let mut session = session();
    session.set_group(&[1, 2, 3], Some("Reading"));

    assert_eq!(session.set_group_enabled("Reading", false), 3);
    assert_eq!(session.enabled_window_count(), 1);
    // Switching off twice reports no change, so the unsaved marker stays put.
    assert_eq!(session.set_group_enabled("Reading", false), 0);

    assert_eq!(session.set_group_enabled("Reading", true), 3);
    assert_eq!(session.enabled_window_count(), 4);
}

#[test]
fn a_whole_tag_is_switched_off_at_once() {
    let mut session = session();
    session.add_tag(&[2, 4], "later");

    assert_eq!(session.set_tag_enabled("later", false), 2);
    assert_eq!(session.enabled_window_count(), 2);
    assert!(!session.windows[1].enabled);
    assert!(!session.windows[3].enabled);
}

#[test]
fn dropping_a_tag_takes_it_off_every_window() {
    let mut session = session();
    session.add_tag(&[1, 2, 3], "scratch");

    assert_eq!(session.drop_tag("scratch"), 3);
    assert!(session.tags().is_empty());
    // The windows themselves are untouched.
    assert_eq!(session.window_count(), 4);
}

#[test]
fn a_name_made_only_of_spaces_is_refused() {
    let mut session = session();
    // Otherwise a stray space would quietly create a second group that
    // looks exactly like the first.
    assert_eq!(session.set_group(&[1], Some("   ")), 0);
    assert_eq!(session.add_tag(&[1], "\t"), 0);
    assert!(session.groups().is_empty());
    assert!(session.tags().is_empty());

    session.set_group(&[1], Some("  Reading  "));
    assert_eq!(session.groups(), vec!["Reading"]);
}

#[test]
fn groups_and_tags_survive_a_trip_through_the_file() {
    let directory = temporary_directory("roundtrip");
    let mut session = session();
    session.set_group(&[1, 2], Some("Reading"));
    session.add_tag(&[2, 3], "today");
    session.set_tag_enabled("today", false);

    let path = store::save(&session, &directory, "20261205-120000").unwrap();
    let loaded = store::load(&path).unwrap();

    assert_eq!(loaded.windows_in_group("Reading"), vec![1, 2]);
    assert_eq!(loaded.windows_with_tag("today"), vec![2, 3]);
    assert_eq!(loaded.enabled_window_count(), 2);

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_file_written_before_groups_existed_still_loads() {
    let directory = temporary_directory("older");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("memoweb-20261101-090000.json");
    // Version 2: named and starred, but no group and no tag anywhere.
    fs::write(
        &path,
        r#"{
          "format_version": 2,
          "captured_at": "2026-11-01T09:00:00+01:00",
          "hostname": "old",
          "name": "Before groups",
          "favourite": true,
          "desktops": [],
          "windows": [
            {
              "id": 1,
              "browser": "chrome",
              "origin": "joined",
              "tabs": [
                { "index": 0, "url": "https://example.org/", "title": "Home" }
              ]
            }
          ]
        }"#,
    )
    .unwrap();

    let loaded = store::load(&path).unwrap();
    assert!(loaded.groups().is_empty());
    assert!(loaded.tags().is_empty());
    assert!(loaded.windows[0].group.is_none());
    assert!(loaded.windows[0].enabled, "still restored by default");
    assert_eq!(loaded.display_name(), "Before groups");

    fs::remove_dir_all(&directory).ok();
}

#[test]
fn growing_a_session_keeps_each_windows_group_and_tags() {
    let mut session = session();
    session.set_group(&[1], Some("Reading"));

    let mut arriving = window(99, "Fresh");
    arriving.group = Some("Reading".to_string());
    arriving.add_tag("today");

    // Identifiers are renumbered on arrival; the labels must travel with
    // the window rather than with its old number.
    assert_eq!(session.add_windows(vec![arriving]), 1);
    assert_eq!(session.windows_in_group("Reading").len(), 2);
    assert_eq!(session.windows_with_tag("today").len(), 1);
}
