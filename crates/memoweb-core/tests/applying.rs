//! Making the screen match a session, and closing a chosen few windows.
//!
//! Restoring only ever adds. These two operations also take windows away, so
//! what they must never do matters more than what they do: nothing closes
//! before the current state has been written to disk, a window that is
//! already what the session asks for is left exactly as it is, and a browser
//! window whose tabs could not be read is never closed on a guess.

// An integration test is its own crate, so it does not inherit the lint
// settings from the library's crate root. See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use std::path::PathBuf;

use memoweb_core::model::{Browser, BrowserWindow, Desktop, SessionSnapshot};
use memoweb_core::ports::NativeWindowId;
use memoweb_core::service::{RestoreScope, ServiceError, SessionManager};
use memoweb_core::testing::{
    native_window, session_window, FakeLauncher, FakeTabSource, FakeWindowManager, FrozenClock,
    InstantSleeper,
};
use memoweb_core::Config;

/// Desktop names used throughout, mirroring a real multi-desktop setup.
const DESKTOPS: &[&str] = &["web", "code", "mail"];

/// A window holding one page, with an address of its own.
///
/// The addresses have to differ from window to window: they are what tells
/// the screen and the session apart, and `session_window` numbers its tabs
/// from zero, so two one-tab windows would otherwise look identical.
fn page(id: u32, name: &str) -> BrowserWindow {
    let mut window = session_window(id, &[name]);
    window.tabs[0].url = format!("https://example.org/{name}");
    return window;
}

/// A snapshot holding `windows`.
fn snapshot_of(windows: Vec<BrowserWindow>) -> SessionSnapshot {
    let desktops = DESKTOPS
        .iter()
        .enumerate()
        .map(|(index, name)| {
            return Desktop {
                index: index as u32,
                name: (*name).to_string(),
            };
        })
        .collect();
    return SessionSnapshot::new("2026-12-07T10:00:00+01:00".to_string(), desktops, windows);
}

/// A temporary directory unique to the calling test.
fn temporary_directory(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("memoweb-apply-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&path).ok();
    return path;
}

#[test]
fn applying_opens_what_is_missing_and_closes_what_the_session_does_not_hold() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "Keep", Some(0)))
        .with_window(native_window(200, "Surplus", Some(1)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Keep"), page(2, "Surplus")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Keep"), page(11, "Missing")]);
    let directory = temporary_directory("both-ways");

    let report = manager
        .apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("apply");

    let written = report.snapshot_path.expect("a snapshot was asked for");
    assert!(written.exists(), "the way back was written");
    assert_eq!(
        *windows.closed.borrow(),
        vec![NativeWindowId(200)],
        "only the window the session does not hold"
    );
    assert_eq!(
        *launcher.launches.borrow(),
        vec![(
            Browser::Chrome,
            vec!["https://example.org/Missing".to_string()]
        )],
        "only the window that was not open"
    );
    assert_eq!(report.kept, 1);
    assert_eq!(report.closed, 1);
    assert_eq!(report.left_alone, 0);

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn applying_a_session_that_is_already_on_screen_changes_nothing() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "First", Some(0)))
        .with_window(native_window(200, "Second", Some(1)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "First"), page(2, "Second")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "First"), page(11, "Second")]);
    let directory = temporary_directory("idempotent");

    let report = manager
        .apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("apply");

    assert!(windows.closed.borrow().is_empty(), "nothing was closed");
    assert!(launcher.launches.borrow().is_empty(), "nothing was opened");
    assert_eq!(report.kept, 2, "both windows were left as they were");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_window_switched_off_is_closed_rather_than_reopened() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "Today", Some(0)))
        .with_window(native_window(200, "Later", Some(0)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Today"), page(2, "Later")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut later = page(11, "Later");
    later.enabled = false;
    let wanted = snapshot_of(vec![page(10, "Today"), later]);
    let directory = temporary_directory("switched-off");

    manager
        .apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("apply");

    assert_eq!(
        *windows.closed.borrow(),
        vec![NativeWindowId(200)],
        "a window switched off is not wanted on screen either"
    );
    assert!(launcher.launches.borrow().is_empty());

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_browser_window_whose_tabs_cannot_be_read_is_never_closed() {
    // On screen but absent from the browser's own session data, so memoweb
    // does not know what it holds.
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "Known", Some(0)))
        .with_window(native_window(300, "Unreadable", Some(2)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Known")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Known")]);
    let directory = temporary_directory("unreadable");

    let report = manager
        .apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("apply");

    assert!(
        windows.closed.borrow().is_empty(),
        "memoweb does not close what it cannot read"
    );
    assert_eq!(report.left_alone, 1);

    std::fs::remove_dir_all(&directory).ok();
}

/// Reported from use: applying a session with the browser closed reopened
/// everything and closed nothing.
///
/// With no browser window on screen there is nothing to compare with, so the
/// comparison said "close nothing"; the first launch then started the
/// browser, which reopened its own last session behind memoweb's back. The
/// browser is now started first and the comparison made once it has settled.
#[test]
fn applying_with_the_browser_closed_starts_it_before_comparing() {
    // Nothing on screen, but the browser's own session data still describes
    // the windows it will bring back when it starts.
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Keep"), page(2, "Surplus")]);
    // What the browser reopens by itself, a moment after it is started.
    windows.queue_appearing_after(4, native_window(100, "Keep", Some(0)));
    windows.queue_appearing_after(4, native_window(200, "Surplus", Some(1)));

    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Keep")]);
    let directory = temporary_directory("cold-start");

    let report = manager
        .apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("apply");

    assert!(report.started_the_browser);
    assert_eq!(
        launcher.launches.borrow().len(),
        1,
        "one launch, to start the browser; the rest was already on screen"
    );
    assert_eq!(
        *windows.closed.borrow(),
        vec![NativeWindowId(200)],
        "what the browser reopened by itself is compared like everything else"
    );

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn nothing_is_closed_when_the_snapshot_cannot_be_written_first() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS).with_window(native_window(
        200,
        "Surplus",
        Some(1),
    ));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Surplus")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Wanted")]);
    // A file where the directory should be: the save cannot succeed.
    let blocked = temporary_directory("blocked");
    std::fs::write(&blocked, b"not a directory").expect("write the obstacle");

    let outcome = manager.apply(&wanted, &Config::default(), Some(blocked.as_path()), |_| {});

    assert!(matches!(
        outcome,
        Err(ServiceError::SaveBeforeCloseFailed(_))
    ));
    assert!(windows.closed.borrow().is_empty());
    assert!(
        launcher.launches.borrow().is_empty(),
        "an abandoned apply opens nothing either"
    );

    std::fs::remove_file(&blocked).ok();
}

/// Asked for from use: reopening a session over a screen that is already a
/// mess is a reason not to want yet another file. The copy can be declined,
/// and then nothing at all is written.
#[test]
fn applying_without_a_snapshot_writes_nothing_and_still_matches() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "Keep", Some(0)))
        .with_window(native_window(200, "Surplus", Some(1)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Keep"), page(2, "Surplus")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Keep")]);
    let directory = temporary_directory("no-snapshot");

    let report = manager
        .apply(&wanted, &Config::default(), None, |_| {})
        .expect("apply");

    assert_eq!(report.snapshot_path, None);
    assert!(!directory.exists(), "not a single file was written");
    assert_eq!(
        *windows.closed.borrow(),
        vec![NativeWindowId(200)],
        "the work itself is unchanged"
    );
}

/// The same for closing a few windows: declining the copy is the user's to
/// decide, and the operation goes ahead without it.
#[test]
fn closing_without_a_snapshot_writes_nothing() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "First", Some(0)))
        .with_window(native_window(200, "Second", Some(0)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "First"), page(2, "Second")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let saved = snapshot_of(vec![page(10, "Second")]);

    let report = manager
        .close_windows(&saved, &RestoreScope::Everything, None, |_| {})
        .expect("close");

    assert_eq!(report.snapshot_path, None);
    assert_eq!(*windows.closed.borrow(), vec![NativeWindowId(200)]);
}

#[test]
fn applying_a_session_with_nothing_switched_on_is_refused() {
    let windows =
        FakeWindowManager::with_desktops(DESKTOPS).with_window(native_window(100, "Open", Some(0)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Open")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut only = page(10, "Switched off");
    only.enabled = false;
    let wanted = snapshot_of(vec![only]);
    let directory = temporary_directory("empty-session");

    // Taking it to mean "close everything" would be a very expensive reading
    // of a session the user has merely switched off.
    assert!(matches!(
        manager.apply(
            &wanted,
            &Config::default(),
            Some(directory.as_path()),
            |_| {}
        ),
        Err(ServiceError::EmptySelection)
    ));
    assert!(windows.closed.borrow().is_empty());

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn the_plan_says_what_applying_would_do_without_doing_it() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "Keep", Some(0)))
        .with_window(native_window(200, "Surplus", Some(1)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "Keep"), page(2, "Surplus")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let wanted = snapshot_of(vec![page(10, "Keep"), page(11, "Missing")]);

    let plan = manager.plan_apply(&wanted).expect("plan");

    assert_eq!(plan.open, vec![11]);
    assert_eq!(plan.close, vec![NativeWindowId(200)]);
    assert_eq!(plan.keep, 1);
    assert!(!plan.cold_start, "the browser is running");
    assert!(windows.closed.borrow().is_empty(), "a plan is only a plan");
    assert!(launcher.launches.borrow().is_empty());
}

#[test]
fn closing_a_few_windows_saves_first_and_closes_only_those() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "First", Some(0)))
        .with_window(native_window(200, "Second", Some(0)))
        .with_window(native_window(300, "Third", Some(1)));
    let source = FakeTabSource::new(
        Browser::Chrome,
        vec![page(1, "First"), page(2, "Second"), page(3, "Third")],
    );
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    // What the interface holds: a live capture, where every window carries
    // the identifier of the window it was read from.
    let live = manager.capture().expect("capture");
    let second = live
        .windows
        .iter()
        .find(|window| return window.display_title() == "Second")
        .expect("the second window");
    let directory = temporary_directory("close-picked");

    let report = manager
        .close_windows(
            &live,
            &RestoreScope::windows([second.id]),
            Some(directory.as_path()),
            |_| {},
        )
        .expect("close");

    let written = report.snapshot_path.expect("a snapshot was asked for");
    assert!(written.exists(), "the way back was written");
    assert_eq!(*windows.closed.borrow(), vec![NativeWindowId(200)]);
    assert_eq!(report.closed, 1);
    assert_eq!(report.kept_desktop, None, "no desktop was spared as such");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn closing_a_window_of_a_saved_session_finds_it_by_its_addresses() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(100, "First", Some(0)))
        .with_window(native_window(200, "Second", Some(0)));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "First"), page(2, "Second")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    // Read from a file: no identifier, only addresses.
    let saved = snapshot_of(vec![page(10, "Second"), page(11, "Never opened")]);
    let directory = temporary_directory("close-saved");

    let report = manager
        .close_windows(
            &saved,
            &RestoreScope::Everything,
            Some(directory.as_path()),
            |_| {},
        )
        .expect("close");

    assert_eq!(
        *windows.closed.borrow(),
        vec![NativeWindowId(200)],
        "the window that is open, and only it"
    );
    assert_eq!(report.closed, 1);

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn closing_an_empty_selection_is_refused_before_anything_is_written() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS).with_window(native_window(
        100,
        "First",
        Some(0),
    ));
    let source = FakeTabSource::new(Browser::Chrome, vec![page(1, "First")]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let saved = snapshot_of(vec![page(10, "First")]);
    let directory = temporary_directory("close-nothing");

    assert!(matches!(
        manager.close_windows(
            &saved,
            &RestoreScope::windows([99]),
            Some(directory.as_path()),
            |_| {}
        ),
        Err(ServiceError::EmptySelection)
    ));
    assert!(!directory.exists(), "nothing was written");
}
