//! Setting a capture beside a saved session, and moving windows across.
//!
//! Two sessions share no identifier, so the only thing that can tell whether
//! they hold the same window is the addresses it holds. These tests pin down
//! what the comparison says, and what taking a window across does to each
//! side.

// An integration test is its own crate, so it does not inherit the lint
// settings from the library's crate root. See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use memoweb_core::compare::compare;
use memoweb_core::model::{
    Browser, BrowserWindow, Desktop, SessionSnapshot, Tab, WindowOrigin, WindowState,
};

/// A window holding exactly these addresses, on the given desktop.
fn window(id: u32, desktop: Option<u32>, urls: &[&str]) -> BrowserWindow {
    return BrowserWindow {
        id,
        browser: Browser::Chrome,
        desktop,
        geometry: None,
        state: WindowState::Normal,
        active_tab: Some(0),
        tabs: urls
            .iter()
            .enumerate()
            .map(|(index, url)| return Tab::new(index, *url, *url))
            .collect(),
        origin: WindowOrigin::Joined,
        enabled: true,
        group: None,
        tags: Vec::new(),
        native_id: None,
    };
}

/// A session with the given windows and the given desktop names.
fn session(windows: Vec<BrowserWindow>, desktops: &[(u32, &str)]) -> SessionSnapshot {
    let desktops = desktops
        .iter()
        .map(|(index, name)| {
            return Desktop {
                index: *index,
                name: (*name).to_string(),
            };
        })
        .collect();
    return SessionSnapshot::new("2026-12-07T10:00:00+01:00".to_string(), desktops, windows);
}

#[test]
fn a_capture_and_a_session_agree_about_the_windows_they_share() {
    let capture = session(
        vec![
            window(1, Some(0), &["https://a.example/", "https://b.example/"]),
            window(2, Some(1), &["https://new.example/"]),
        ],
        &[(0, "web"), (1, "scratch")],
    );
    // The same first window, with one tab opened since the session was saved.
    let saved = session(
        vec![window(
            7,
            Some(0),
            &[
                "https://a.example/",
                "https://b.example/",
                "https://c.example/",
            ],
        )],
        &[(0, "web")],
    );

    let verdict = compare(&capture, &saved);

    assert_eq!(verdict.shared(), 1);
    assert_eq!(verdict.only_here(), 1, "the window opened since");
    assert_eq!(verdict.only_there(), 0);
    assert_eq!(
        verdict.here(1).expect("a counterpart").id,
        7,
        "numbers mean nothing across two files, addresses do"
    );
    assert_eq!(verdict.missing_from_there(&capture), vec![2]);
}

#[test]
fn a_window_taken_across_arrives_renumbered_and_switched_on() {
    let capture = session(
        vec![{
            let mut window = window(1, Some(1), &["https://new.example/"]);
            window.enabled = false;
            window
        }],
        &[(1, "scratch")],
    );
    let mut saved = session(
        vec![window(7, Some(0), &["https://a.example/"])],
        &[(0, "web")],
    );

    let taken = saved.take_windows(&capture, &[1]);

    assert_eq!(taken, 1);
    assert_eq!(saved.window_count(), 2);
    let arrived = saved
        .windows
        .iter()
        .find(|window| return window.urls() == vec!["https://new.example/".to_string()])
        .expect("the window that came across");
    assert_ne!(arrived.id, 7, "a number already taken is not reused");
    assert!(
        arrived.enabled,
        "what was just brought in is part of what a restore reopens"
    );
    assert_eq!(arrived.desktop, Some(1), "it keeps the desktop it sat on");
    assert_eq!(
        arrived.origin,
        WindowOrigin::SessionFileOnly,
        "it lives in a file now, and answers to no window on screen"
    );
}

#[test]
fn a_window_taken_across_brings_the_name_of_its_desktop_with_it() {
    let capture = session(
        vec![window(1, Some(5), &["https://new.example/"])],
        &[(5, "ia")],
    );
    let mut saved = session(
        vec![window(7, Some(0), &["https://a.example/"])],
        &[(0, "web")],
    );

    saved.take_windows(&capture, &[1]);

    assert_eq!(
        saved.desktop_name(5),
        Some("ia"),
        "a desktop with no name would make the session harder to read"
    );
}

#[test]
fn taking_a_window_across_leaves_the_session_it_came_from_alone() {
    let capture = session(
        vec![window(1, Some(0), &["https://new.example/"])],
        &[(0, "web")],
    );
    let mut saved = session(Vec::new(), &[]);

    saved.take_windows(&capture, &[1]);

    assert_eq!(
        capture.window_count(),
        1,
        "a comparison has no claim on the file it reads"
    );
    assert_eq!(capture.windows[0].id, 1);
}

#[test]
fn a_window_taken_across_is_then_shared_by_both_sessions() {
    let capture = session(
        vec![window(1, Some(0), &["https://new.example/"])],
        &[(0, "web")],
    );
    let mut saved = session(
        vec![window(7, Some(0), &["https://a.example/"])],
        &[(0, "web")],
    );
    assert_eq!(compare(&capture, &saved).only_here(), 1);

    saved.take_windows(&capture, &[1]);

    let verdict = compare(&capture, &saved);
    assert_eq!(verdict.only_here(), 0, "it is no longer missing");
    assert_eq!(verdict.shared(), 1);
}

#[test]
fn a_number_that_is_not_in_the_other_session_takes_nothing() {
    let capture = session(
        vec![window(1, Some(0), &["https://new.example/"])],
        &[(0, "web")],
    );
    let mut saved = session(Vec::new(), &[]);

    assert_eq!(saved.take_windows(&capture, &[42]), 0);
    assert_eq!(saved.window_count(), 0);
}
