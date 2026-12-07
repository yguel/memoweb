//! Decoding a Chromium session file, from bytes to the model.
//!
//! The files are built here command by command rather than copied from a real
//! profile, so the tests state what the format means and do not depend on the
//! machine they run on. Each test pins down one rule that was learnt by
//! reading real data and that is easy to get wrong.

// An integration test is its own crate, so it does not inherit the lint
// settings from the library's crate root. See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use memoweb_core::model::{Browser, WindowState};
use memoweb_core::snss::builder::{PickleWriter, SessionFileBuilder};
use memoweb_core::snss::{commands as cmd, session, SnssError};

/// Add a navigation entry for a tab.
fn navigation(file: &mut SessionFileBuilder, tab: i32, index: i32, url: &str, title: &str) {
    let mut pickle = PickleWriter::new();
    pickle.i32(tab).i32(index).string(url).string16(title);
    file.pickle_command(cmd::UPDATE_TAB_NAVIGATION, &pickle);
}

/// Attach a tab to a window at a given position.
fn attach(file: &mut SessionFileBuilder, window: i32, tab: i32, position: i32) {
    file.struct_command(cmd::SET_TAB_WINDOW, &[window, tab]);
    file.struct_command(cmd::SET_TAB_INDEX_IN_WINDOW, &[tab, position]);
}

#[test]
fn a_window_yields_its_tabs_in_order_with_addresses_and_titles() {
    let mut file = SessionFileBuilder::new(3);
    file.struct_command(cmd::SET_WINDOW_TYPE, &[10, cmd::WINDOW_TYPE_TABBED]);
    // Declared out of order on purpose: position, not declaration, decides.
    attach(&mut file, 10, 102, 1);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/first", "First page");
    navigation(
        &mut file,
        102,
        0,
        "https://example.org/second",
        "Second page",
    );
    file.struct_command(cmd::SET_SELECTED_TAB_IN_INDEX, &[10, 1]);

    let decoded = session::decode(&file.finish()).expect("decode");
    let windows = decoded.to_browser_windows(Browser::Chrome);

    assert_eq!(windows.len(), 1);
    let window = &windows[0];
    assert_eq!(window.tabs.len(), 2);
    assert_eq!(window.tabs[0].url, "https://example.org/first");
    assert_eq!(window.tabs[0].title, "First page");
    assert_eq!(window.tabs[1].url, "https://example.org/second");
    assert_eq!(window.active_tab, Some(1));
    assert_eq!(window.display_title(), "Second page");
}

#[test]
fn the_selected_history_entry_wins_over_the_most_recent_one() {
    // A tab that went forward and then back shows the entry it is on, not the
    // last one Chrome wrote.
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/page-a", "A");
    navigation(&mut file, 101, 1, "https://example.org/page-b", "B");
    navigation(&mut file, 101, 2, "https://example.org/page-c", "C");
    file.struct_command(cmd::SET_SELECTED_NAVIGATION_INDEX, &[101, 1]);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows[0].tabs[0].url, "https://example.org/page-b");
}

#[test]
fn without_a_selected_index_the_latest_entry_is_used() {
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/old", "Old");
    navigation(&mut file, 101, 3, "https://example.org/new", "New");

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows[0].tabs[0].url, "https://example.org/new");
}

#[test]
fn a_later_command_overrides_an_earlier_one() {
    // The file is a log, so the newest value of a field is the real one.
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/before", "Before");
    navigation(&mut file, 101, 0, "https://example.org/after", "After");

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows[0].tabs[0].url, "https://example.org/after");
    assert_eq!(windows[0].tabs[0].title, "After");
}

#[test]
fn a_closed_tab_is_not_reported() {
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    attach(&mut file, 10, 102, 1);
    navigation(&mut file, 101, 0, "https://example.org/kept", "Kept");
    navigation(&mut file, 102, 0, "https://example.org/gone", "Gone");
    file.struct_command(cmd::TAB_CLOSED, &[102, 0]);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows[0].tabs.len(), 1);
    assert_eq!(windows[0].tabs[0].url, "https://example.org/kept");
}

#[test]
fn a_closed_window_takes_its_tabs_with_it() {
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/gone", "Gone");
    attach(&mut file, 11, 111, 0);
    navigation(&mut file, 111, 0, "https://example.org/kept", "Kept");
    file.struct_command(cmd::WINDOW_CLOSED, &[10, 0]);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].tabs[0].url, "https://example.org/kept");
}

#[test]
fn geometry_and_maximised_state_are_read_from_a_bare_struct() {
    // SetWindowBounds3 carries six int32 with no pickle header; reading it as
    // a pickle silently loses the geometry.
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/", "Page");
    file.struct_command(
        cmd::SET_WINDOW_BOUNDS3,
        &[10, 0, 37, 1920, 1163, cmd::show_state::MAXIMIZED],
    );

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    let geometry = windows[0].geometry.expect("geometry");
    assert_eq!(geometry.x, 0);
    assert_eq!(geometry.y, 37);
    assert_eq!(geometry.width, 1920);
    assert_eq!(geometry.height, 1163);
    assert_eq!(windows[0].state, WindowState::Maximized);
}

#[test]
fn a_pinned_tab_is_marked_as_such() {
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/", "Page");
    let mut pickle = PickleWriter::new();
    pickle.i32(101).bool(true);
    file.pickle_command(cmd::SET_PINNED_STATE, &pickle);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert!(windows[0].tabs[0].pinned);
}

#[test]
fn an_address_hidden_by_a_suspender_is_recovered_during_decoding() {
    // This is what makes a restore reopen the user's page rather than the
    // extension's placeholder.
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(
        &mut file,
        101,
        0,
        "chrome-extension://iaiomicjabeggjcfkbimgmglanimpnae/replaced/index.html\
         ?state=redirect&title=Real%20page&url=https%3A%2F%2Fexample.org%2Freal",
        "Suspended",
    );

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    let tab = &windows[0].tabs[0];
    assert_eq!(tab.url, "https://example.org/real");
    assert_eq!(
        tab.title, "Real page",
        "the wrapper's title is the real one"
    );
    assert!(tab.was_wrapped());
}

#[test]
fn a_popup_window_is_left_out() {
    let mut file = SessionFileBuilder::new(3);
    file.struct_command(cmd::SET_WINDOW_TYPE, &[10, cmd::WINDOW_TYPE_TABBED]);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/real", "Real window");
    // Type 1 is a popup: not something to reopen as a browser window.
    file.struct_command(cmd::SET_WINDOW_TYPE, &[20, 1]);
    attach(&mut file, 20, 201, 0);
    navigation(&mut file, 201, 0, "https://example.org/popup", "Popup");

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].tabs[0].url, "https://example.org/real");
}

#[test]
fn a_window_whose_tabs_are_all_unknown_is_dropped() {
    // Chrome records a window before it has any navigation; there is nothing
    // to reopen, so it must not appear as an empty window.
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert!(windows.is_empty());
}

#[test]
fn a_file_being_written_is_decoded_up_to_the_last_complete_command() {
    let mut file = SessionFileBuilder::new(3);
    attach(&mut file, 10, 101, 0);
    navigation(
        &mut file,
        101,
        0,
        "https://example.org/complete",
        "Complete",
    );
    let mut bytes = file.finish();
    // Chrome is in the middle of appending another command.
    bytes.extend_from_slice(&900u16.to_le_bytes());
    bytes.extend_from_slice(&[cmd::UPDATE_TAB_NAVIGATION, 1, 2, 3]);

    let windows = session::decode(&bytes)
        .expect("a half-written file is normal, not an error")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].tabs[0].url, "https://example.org/complete");
}

#[test]
fn an_unknown_command_is_ignored_rather_than_fatal() {
    // Session files come from a browser that updates itself; a command this
    // build has never heard of must not cost us the rest of the file.
    let mut file = SessionFileBuilder::new(3);
    file.raw_command(201, &[9, 9, 9, 9]);
    attach(&mut file, 10, 101, 0);
    navigation(&mut file, 101, 0, "https://example.org/", "Page");
    file.raw_command(202, &[7]);

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    assert_eq!(windows.len(), 1);
}

#[test]
fn a_file_that_is_not_a_session_file_is_rejected() {
    let outcome = session::decode(b"this is not a session file at all");
    assert!(matches!(outcome, Err(SnssError::BadMagic(_))));
}

#[test]
fn several_windows_keep_the_order_they_first_appeared_in() {
    // Order is the tie-breaker when matching windows with identical titles,
    // so it has to be the order Chrome created them in.
    let mut file = SessionFileBuilder::new(3);
    for (window, tab) in [(30, 301), (10, 101), (20, 201)] {
        attach(&mut file, window, tab, 0);
        navigation(
            &mut file,
            tab,
            0,
            &format!("https://example.org/{window}"),
            "Same title",
        );
    }

    let windows = session::decode(&file.finish())
        .expect("decode")
        .to_browser_windows(Browser::Chrome);

    let urls: Vec<&str> = windows
        .iter()
        .map(|window| return window.tabs[0].url.as_str())
        .collect();
    assert_eq!(
        urls,
        vec![
            "https://example.org/30",
            "https://example.org/10",
            "https://example.org/20"
        ]
    );
}
