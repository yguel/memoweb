//! Behaviour of the capture, restore and close operations.
//!
//! These tests drive [`SessionManager`] against the fakes in
//! [`memoweb_core::testing`], so they check decisions rather than plumbing:
//! that a capture joins its two sources, that a restore reopens exactly the
//! selection and places it, and above all that closing can never happen
//! without a snapshot having been written first.

// An integration test is its own crate, so it does not inherit the lint
// settings from the library's crate root. See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use memoweb_core::model::{
    Browser, BrowserWindow, Desktop, Geometry, SessionSnapshot, WindowOrigin, WindowState,
};
use memoweb_core::service::{RestoreScope, ServiceError, SessionManager, WindowOutcome};
use memoweb_core::testing::{
    native_window, session_window, FakeLauncher, FakeTabSource, FakeWindowManager, FrozenClock,
    InstantSleeper,
};
use memoweb_core::Config;

/// Desktop names used throughout, mirroring a real multi-desktop setup.
const DESKTOPS: &[&str] = &["web", "code", "mail", "scratch"];

/// A snapshot holding `windows`, built without touching the fakes.
///
/// Restore tests must not call `capture` first: every call to the fake window
/// manager counts as a listing, and a window queued to appear would then show
/// up in the listing that records what was open *before* the launch.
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
    return SessionSnapshot::new("2026-12-03T18:45:00+01:00".to_string(), desktops, windows);
}

/// A temporary directory unique to the calling test.
fn temporary_directory(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("memoweb-it-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&path).ok();
    return path;
}

#[test]
fn capture_joins_the_browser_with_the_window_manager() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(0x10, "Rust docs", Some(1)))
        .with_window(native_window(0x11, "Mailbox", Some(2)));
    let source = FakeTabSource::new(
        Browser::Chrome,
        vec![
            session_window(0, &["Rust docs", "Second tab"]),
            session_window(0, &["Mailbox"]),
        ],
    );
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let snapshot = manager.capture().expect("capture");

    assert_eq!(snapshot.window_count(), 2);
    assert_eq!(snapshot.tab_count(), 3);
    assert_eq!(snapshot.captured_at, clock.rfc3339);
    assert_eq!(snapshot.desktops.len(), DESKTOPS.len());

    // Each window took the desktop of the window it was matched with.
    let desktops: BTreeSet<Option<u32>> = snapshot
        .windows
        .iter()
        .map(|window| return window.desktop)
        .collect();
    assert_eq!(desktops, BTreeSet::from([Some(1), Some(2)]));

    // Ids are handed out so the interface can refer to a window.
    let ids: Vec<u32> = snapshot
        .windows
        .iter()
        .map(|window| return window.id)
        .collect();
    assert_eq!(ids, vec![1, 2]);
    assert!(snapshot
        .windows
        .iter()
        .all(|window| return window.origin == WindowOrigin::Joined));
}

#[test]
fn capture_carries_on_when_one_browser_cannot_be_read() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS).with_window(native_window(
        0x10,
        "Still here",
        Some(0),
    ));
    let broken = FakeTabSource::failing(Browser::Chromium, "profile is locked");
    let working = FakeTabSource::new(Browser::Chrome, vec![session_window(0, &["Still here"])]);
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(
        &windows,
        vec![&broken, &working],
        &launcher,
        &clock,
        &sleeper,
    );

    let snapshot = manager
        .capture()
        .expect("a failing source must not fail the capture");
    assert_eq!(snapshot.window_count(), 1);
}

#[test]
fn restoring_everything_reopens_every_window_with_its_addresses() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut first = session_window(1, &["One", "Two"]);
    first.desktop = Some(1);
    let mut second = session_window(2, &["Three"]);
    second.desktop = Some(2);
    let snapshot = snapshot_of(vec![first, second]);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::Everything,
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    let launches = launcher.launches.borrow();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].0, Browser::Chrome);
    assert_eq!(
        launches[0].1,
        vec![
            "https://example.org/0".to_string(),
            "https://example.org/1".to_string()
        ]
    );
    assert_eq!(launches[1].1, vec!["https://example.org/0".to_string()]);
    assert_eq!(report.windows.len(), 2);
}

#[test]
fn restoring_a_desktop_selection_leaves_the_others_alone() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut on_web = session_window(1, &["Web page"]);
    on_web.desktop = Some(0);
    let mut on_code = session_window(2, &["Code page"]);
    on_code.desktop = Some(1);
    let mut on_mail = session_window(3, &["Mail page"]);
    on_mail.desktop = Some(2);
    let snapshot = snapshot_of(vec![on_web, on_code, on_mail]);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::desktops([0, 2]),
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    assert_eq!(report.windows.len(), 2);
    let restored: Vec<u32> = report
        .windows
        .iter()
        .map(|window| return window.window_id)
        .collect();
    assert_eq!(restored, vec![1, 3], "the window on desktop 1 was spared");
}

/// The two filters a restore applies have to hold at the same time.
///
/// Reported from use: picking a few desktops reopened windows that were
/// switched off, and windows from desktops that were never ticked. Each
/// condition is checked on its own above; this one pins down that selecting
/// desktops and switching windows off combine, which is how a session is
/// actually used — a saved layout, trimmed to what is wanted today.
#[test]
fn a_desktop_selection_reopens_only_the_windows_switched_on_there() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    // Two windows on each of three desktops, one of each pair switched off.
    // Addresses are made distinct so a stray launch can be named.
    let mut session = Vec::new();
    for (id, desktop, enabled) in [
        (1, 0, true),
        (2, 0, false),
        (3, 1, true),
        (4, 1, false),
        (5, 2, true),
        (6, 2, false),
    ] {
        let mut window = session_window(id, &["Page"]);
        window.desktop = Some(desktop);
        window.enabled = enabled;
        window.tabs[0].url = format!("https://example.org/window/{id}");
        session.push(window);
    }
    let snapshot = snapshot_of(session);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::desktops([0, 2]),
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    let reopened: Vec<u32> = report
        .windows
        .iter()
        .map(|window| return window.window_id)
        .collect();
    assert_eq!(
        reopened,
        vec![1, 5],
        "only the switched-on windows of the ticked desktops"
    );

    let launched: Vec<Vec<String>> = launcher
        .launches
        .borrow()
        .iter()
        .map(|(_, urls)| return urls.clone())
        .collect();
    assert_eq!(
        launched,
        vec![
            vec!["https://example.org/window/1".to_string()],
            vec!["https://example.org/window/5".to_string()],
        ],
        "no other window was handed to the browser"
    );
}

/// Reported from use: a restore seemed to reopen windows that had not been
/// selected. A browser that is not running reopens its own last session when
/// it is started, on top of what memoweb asked for, and the extra windows
/// are indistinguishable from a restore gone wrong. memoweb cannot prevent
/// it, but it knows when it is about to happen and says so.
#[test]
fn a_restore_notes_whether_the_browser_was_already_running() {
    let launched_into_nothing = {
        let windows = FakeWindowManager::with_desktops(DESKTOPS);
        let source = FakeTabSource::new(Browser::Chrome, Vec::new());
        let launcher = FakeLauncher::default();
        let clock = FrozenClock::default();
        let sleeper = InstantSleeper::default();
        let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);
        let snapshot = snapshot_of(vec![session_window(1, &["Page"])]);
        manager
            .restore(
                &snapshot,
                &RestoreScope::Everything,
                &Config::default(),
                |_| {},
            )
            .expect("restore")
    };
    assert!(
        !launched_into_nothing.browser_was_running,
        "no browser window was on screen, so the browser had to be started"
    );

    let launched_beside_a_window = {
        let windows = FakeWindowManager::with_desktops(DESKTOPS).with_window(native_window(
            100,
            "Already open",
            Some(0),
        ));
        let source = FakeTabSource::new(Browser::Chrome, Vec::new());
        let launcher = FakeLauncher::default();
        let clock = FrozenClock::default();
        let sleeper = InstantSleeper::default();
        let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);
        let snapshot = snapshot_of(vec![session_window(1, &["Page"])]);
        manager
            .restore(
                &snapshot,
                &RestoreScope::Everything,
                &Config::default(),
                |_| {},
            )
            .expect("restore")
    };
    assert!(launched_beside_a_window.browser_was_running);
}

#[test]
fn a_restored_window_is_sent_to_its_desktop_and_resized() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    // The window shows up only after the listing that records what was there
    // before the launch.
    windows.queue_appearing_after(2, native_window(0x99, "Reopened", Some(0)));

    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut window = session_window(1, &["Reopened"]);
    window.desktop = Some(2);
    window.geometry = Some(Geometry::new(40, 50, 1024, 768));
    window.state = WindowState::Maximized;
    let snapshot = snapshot_of(vec![window]);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::Everything,
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    assert_eq!(report.placed(), 1, "{:?}", report.windows[0].outcome);
    assert_eq!(windows.moved.borrow().len(), 1);
    assert_eq!(windows.moved.borrow()[0].1, 2);
    assert_eq!(
        windows.resized.borrow()[0].1,
        Geometry::new(40, 50, 1024, 768)
    );
    // The maximised state is reapplied after the resize, not before.
    assert_eq!(windows.restated.borrow()[0].1, WindowState::Maximized);
}

#[test]
fn a_window_that_never_appears_still_counts_as_opened() {
    // Nothing is queued, so the new window is never seen.
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut window = session_window(1, &["Slow page"]);
    window.desktop = Some(1);
    let snapshot = snapshot_of(vec![window]);

    let config = Config {
        window_timeout_ms: 600,
        ..Config::default()
    };
    let report = manager
        .restore(&snapshot, &RestoreScope::Everything, &config, |_| {})
        .expect("restore");

    assert_eq!(report.opened_but_not_placed(), 1);
    assert_eq!(
        report.failed(),
        0,
        "the tabs were opened, only placement failed"
    );
    assert_eq!(launcher.launches.borrow().len(), 1);
}

#[test]
fn a_browser_that_will_not_start_is_reported_as_a_failure() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher {
        fails_with: Some("command not found".to_string()),
        ..FakeLauncher::default()
    };
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let snapshot = snapshot_of(vec![session_window(1, &["Nothing doing"])]);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::Everything,
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    assert_eq!(report.failed(), 1);
    assert!(matches!(
        &report.windows[0].outcome,
        WindowOutcome::Failed { reason } if reason.contains("command not found")
    ));
}

#[test]
fn restoring_an_empty_selection_is_refused() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let snapshot = snapshot_of(vec![session_window(1, &["Somewhere else"])]);
    let outcome = manager.restore(
        &snapshot,
        &RestoreScope::desktops([7]),
        &Config::default(),
        |_| {},
    );
    assert!(matches!(outcome, Err(ServiceError::EmptySelection)));
    assert!(launcher.launches.borrow().is_empty());
}

#[test]
fn restoring_pauses_between_windows_but_not_after_the_last() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    // No desktop recorded, so no waiting for a window to appear: the only
    // pauses counted are the ones that pace the launches.
    let snapshot = snapshot_of(vec![
        session_window(1, &["A"]),
        session_window(2, &["B"]),
        session_window(3, &["C"]),
    ]);

    let config = Config {
        restore_delay_ms: 500,
        ..Config::default()
    };
    manager
        .restore(&snapshot, &RestoreScope::Everything, &config, |_| {})
        .expect("restore");

    assert_eq!(
        *sleeper.total_ms.borrow(),
        1_000,
        "three windows means two pauses"
    );
}

#[test]
fn closing_saves_first_and_spares_the_chosen_desktop() {
    let directory = temporary_directory("close");
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(0x10, "Keep me", Some(2)))
        .with_window(native_window(0x11, "Close me", Some(0)))
        .with_window(native_window(0x12, "Close me too", Some(1)));
    let source = FakeTabSource::new(
        Browser::Chrome,
        vec![
            session_window(0, &["Keep me"]),
            session_window(0, &["Close me"]),
            session_window(0, &["Close me too"]),
        ],
    );
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let report = manager
        .close_all_except(2, &directory, |_| {})
        .expect("close");

    assert_eq!(report.closed, 2);
    assert_eq!(report.kept, 1);
    assert_eq!(report.kept_desktop, Some(2));
    assert!(report.failures.is_empty());

    // The snapshot must exist and describe what was there before the close.
    let written = report.snapshot_path.expect("a snapshot was asked for");
    assert!(written.exists());
    let saved = memoweb_core::store::load(&written).expect("load");
    assert_eq!(saved.window_count(), 3);

    // The spared window is the only one left.
    assert_eq!(windows.window_count(), 1);

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn nothing_is_closed_when_the_snapshot_cannot_be_written() {
    // A path under /proc cannot be created, so the save fails.
    let unwritable = PathBuf::from("/proc/memoweb-cannot-exist/snapshots");
    let windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(0x10, "Precious", Some(0)))
        .with_window(native_window(0x11, "Also precious", Some(1)));
    let source = FakeTabSource::new(
        Browser::Chrome,
        vec![
            session_window(0, &["Precious"]),
            session_window(0, &["Also precious"]),
        ],
    );
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let outcome = manager.close_all_except(0, &unwritable, |_| {});

    assert!(matches!(
        outcome,
        Err(ServiceError::SaveBeforeCloseFailed(_))
    ));
    assert!(
        windows.closed.borrow().is_empty(),
        "a failed save must cancel the close entirely"
    );
    assert_eq!(windows.window_count(), 2);
}

#[test]
fn a_window_that_refuses_to_close_is_reported_without_stopping_the_rest() {
    let directory = temporary_directory("stubborn");
    let mut windows = FakeWindowManager::with_desktops(DESKTOPS)
        .with_window(native_window(0x10, "Stubborn", Some(0)))
        .with_window(native_window(0x11, "Also open", Some(1)));
    windows.close_fails_with = Some("the window ignored the request".to_string());

    let source = FakeTabSource::new(
        Browser::Chrome,
        vec![
            session_window(0, &["Stubborn"]),
            session_window(0, &["Also open"]),
        ],
    );
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let report = manager
        .close_all_except(3, &directory, |_| {})
        .expect("close");

    assert_eq!(report.closed, 0);
    assert_eq!(report.failures.len(), 2, "both failures are reported");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_window_switched_off_is_never_reopened() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut kept = session_window(1, &["Wanted"]);
    kept.desktop = Some(0);
    let mut pruned = session_window(2, &["Not wanted"]);
    pruned.desktop = Some(0);
    pruned.enabled = false;
    let snapshot = snapshot_of(vec![kept, pruned]);

    let report = manager
        .restore(
            &snapshot,
            &RestoreScope::Everything,
            &Config::default(),
            |_| {},
        )
        .expect("restore");

    assert_eq!(report.windows.len(), 1);
    assert_eq!(report.windows[0].window_id, 1);
    assert_eq!(launcher.launches.borrow().len(), 1);
}

#[test]
fn switching_off_every_window_of_a_scope_leaves_nothing_to_restore() {
    let windows = FakeWindowManager::with_desktops(DESKTOPS);
    let source = FakeTabSource::new(Browser::Chrome, Vec::new());
    let launcher = FakeLauncher::default();
    let clock = FrozenClock::default();
    let sleeper = InstantSleeper::default();
    let manager = SessionManager::new(&windows, vec![&source], &launcher, &clock, &sleeper);

    let mut only = session_window(1, &["Switched off"]);
    only.enabled = false;
    let snapshot = snapshot_of(vec![only]);

    assert!(matches!(
        manager.restore(
            &snapshot,
            &RestoreScope::Everything,
            &Config::default(),
            |_| {}
        ),
        Err(ServiceError::EmptySelection)
    ));
}
