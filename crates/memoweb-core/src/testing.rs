//! Fake implementations of the [`crate::ports`] traits.
//!
//! These let the operations in [`crate::service`] be tested without a display
//! server and without starting a browser, which is what makes the core's
//! behaviour verifiable at all: a test can state that closing spares exactly
//! one desktop, or that a failed save cancels a close, and check it.
//!
//! They are part of the public API because the integration tests under
//! `tests/` use them too.

use std::cell::RefCell;
use std::collections::BTreeSet;

use crate::model::{Browser, BrowserWindow, Desktop, Geometry, SessionSnapshot, WindowState};
use crate::ports::{
    BrowserLauncher, Clock, NativeWindow, NativeWindowId, PortError, PortResult, Sleeper,
    TabSource, WindowManager,
};

/// A window manager held in memory.
///
/// Records the calls it receives so a test can assert on them, and can be told
/// to fail a given operation.
#[derive(Debug, Default)]
pub struct FakeWindowManager {
    desktops: Vec<Desktop>,
    current: u32,
    windows: RefCell<Vec<NativeWindow>>,
    /// Windows that will appear after a number of further listings, used to
    /// simulate a browser taking a moment to map a new window.
    pending: RefCell<Vec<(usize, NativeWindow)>>,
    /// `(window, desktop)` for every placement asked for.
    pub moved: RefCell<Vec<(NativeWindowId, u32)>>,
    /// Every resize asked for.
    pub resized: RefCell<Vec<(NativeWindowId, Geometry)>>,
    /// Every state change asked for.
    pub restated: RefCell<Vec<(NativeWindowId, WindowState)>>,
    /// Every window asked to close.
    pub closed: RefCell<Vec<NativeWindowId>>,
    /// When set, `close_window` fails with this message.
    pub close_fails_with: Option<String>,
}

impl FakeWindowManager {
    /// A window manager with `count` desktops, none of them occupied.
    pub fn with_desktops(names: &[&str]) -> Self {
        return Self {
            desktops: names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    return Desktop {
                        index: index as u32,
                        name: (*name).to_string(),
                    };
                })
                .collect(),
            current: 0,
            ..Default::default()
        };
    }

    /// Add a window that already exists on screen.
    pub fn with_window(self, window: NativeWindow) -> Self {
        self.windows.borrow_mut().push(window);
        return self;
    }

    /// Queue a window that will appear on the next listing, as if a browser
    /// had just opened it.
    pub fn queue_appearing(&self, window: NativeWindow) {
        self.queue_appearing_after(1, window);
    }

    /// Queue a window that appears only after `listings` further calls to
    /// [`WindowManager::windows`].
    ///
    /// A delay of at least two matters for restore tests: the code lists the
    /// windows once before launching, to know what was already there, and a
    /// window that appeared during that first listing would look like it had
    /// been open all along.
    pub fn queue_appearing_after(&self, listings: usize, window: NativeWindow) {
        self.pending.borrow_mut().push((listings, window));
    }

    /// Set which desktop is displayed.
    pub fn set_current(&mut self, desktop: u32) {
        self.current = desktop;
    }

    /// How many windows the fake currently holds.
    pub fn window_count(&self) -> usize {
        return self.windows.borrow().len();
    }
}

impl WindowManager for FakeWindowManager {
    fn desktops(&self) -> PortResult<Vec<Desktop>> {
        return Ok(self.desktops.clone());
    }

    fn current_desktop(&self) -> PortResult<u32> {
        return Ok(self.current);
    }

    fn windows(&self) -> PortResult<Vec<NativeWindow>> {
        // Count this listing against every queued window, and reveal those
        // whose delay has run out.
        let mut ready = Vec::new();
        {
            let mut pending = self.pending.borrow_mut();
            for entry in pending.iter_mut() {
                entry.0 = entry.0.saturating_sub(1);
            }
            pending.retain(|(remaining, window)| {
                if *remaining == 0 {
                    ready.push(window.clone());
                    return false;
                }
                return true;
            });
        }
        self.windows.borrow_mut().extend(ready);
        return Ok(self.windows.borrow().clone());
    }

    fn move_to_desktop(&self, window: NativeWindowId, desktop: u32) -> PortResult<()> {
        let exists = self
            .windows
            .borrow()
            .iter()
            .any(|candidate| return candidate.id == window);
        if !exists {
            return Err(PortError::WindowGone(window));
        }
        self.moved.borrow_mut().push((window, desktop));
        for candidate in self.windows.borrow_mut().iter_mut() {
            if candidate.id == window {
                candidate.desktop = Some(desktop);
            }
        }
        return Ok(());
    }

    fn set_geometry(&self, window: NativeWindowId, geometry: Geometry) -> PortResult<()> {
        self.resized.borrow_mut().push((window, geometry));
        return Ok(());
    }

    fn set_state(&self, window: NativeWindowId, state: WindowState) -> PortResult<()> {
        self.restated.borrow_mut().push((window, state));
        return Ok(());
    }

    fn close_window(&self, window: NativeWindowId) -> PortResult<()> {
        if let Some(message) = &self.close_fails_with {
            return Err(PortError::Other(message.clone()));
        }
        self.closed.borrow_mut().push(window);
        self.windows
            .borrow_mut()
            .retain(|candidate| return candidate.id != window);
        return Ok(());
    }
}

/// A tab source returning a fixed list of windows.
#[derive(Debug)]
pub struct FakeTabSource {
    browser: Browser,
    windows: Vec<BrowserWindow>,
    /// When set, `read_windows` fails with this message.
    pub fails_with: Option<String>,
}

impl FakeTabSource {
    /// A source that will return `windows` for `browser`.
    pub fn new(browser: Browser, windows: Vec<BrowserWindow>) -> Self {
        return Self {
            browser,
            windows,
            fails_with: None,
        };
    }

    /// A source that cannot be read, to check that capture carries on.
    pub fn failing(browser: Browser, reason: &str) -> Self {
        return Self {
            browser,
            windows: Vec::new(),
            fails_with: Some(reason.to_string()),
        };
    }
}

impl TabSource for FakeTabSource {
    fn browser(&self) -> Browser {
        return self.browser;
    }

    fn read_windows(&self) -> PortResult<Vec<BrowserWindow>> {
        if let Some(reason) = &self.fails_with {
            return Err(PortError::SessionUnreadable {
                browser: "fake",
                reason: reason.clone(),
            });
        }
        return Ok(self.windows.clone());
    }
}

/// A launcher that records what it was asked to open.
#[derive(Debug, Default)]
pub struct FakeLauncher {
    /// Every launch, as `(browser, urls)`.
    pub launches: RefCell<Vec<(Browser, Vec<String>)>>,
    /// When set, every launch fails with this message.
    pub fails_with: Option<String>,
}

impl BrowserLauncher for FakeLauncher {
    fn open_window(&self, browser: Browser, urls: &[String]) -> PortResult<()> {
        if let Some(reason) = &self.fails_with {
            return Err(PortError::LaunchFailed {
                command: browser.command().to_string(),
                reason: reason.clone(),
            });
        }
        self.launches.borrow_mut().push((browser, urls.to_vec()));
        return Ok(());
    }
}

/// A clock frozen at a fixed instant, so snapshots are reproducible.
#[derive(Debug, Clone)]
pub struct FrozenClock {
    /// What [`Clock::now_rfc3339`] will return.
    pub rfc3339: String,
    /// What [`Clock::now_file_stamp`] will return.
    pub stamp: String,
}

impl Default for FrozenClock {
    fn default() -> Self {
        return Self {
            rfc3339: "2026-12-03T18:45:00+01:00".to_string(),
            stamp: "20261203-184500".to_string(),
        };
    }
}

impl Clock for FrozenClock {
    fn now_rfc3339(&self) -> String {
        return self.rfc3339.clone();
    }

    fn now_file_stamp(&self) -> String {
        return self.stamp.clone();
    }
}

/// A sleeper that returns at once and counts the time it was asked to wait,
/// so pacing can be asserted without slowing the tests down.
#[derive(Debug, Default)]
pub struct InstantSleeper {
    /// Sum of every delay asked for.
    pub total_ms: RefCell<u64>,
    /// How many times a sleep was requested.
    pub calls: RefCell<usize>,
}

impl Sleeper for InstantSleeper {
    fn sleep_ms(&self, milliseconds: u64) {
        *self.total_ms.borrow_mut() += milliseconds;
        *self.calls.borrow_mut() += 1;
    }
}

/// Build a native window for a test.
pub fn native_window(id: u64, title: &str, desktop: Option<u32>) -> NativeWindow {
    return NativeWindow {
        id: NativeWindowId(id),
        browser: Some(Browser::Chrome),
        title: format!("{title}{}", Browser::Chrome.title_suffix()),
        desktop,
        geometry: Some(Geometry::new(0, 0, 1280, 800)),
        state: WindowState::Normal,
        pid: Some(1234),
    };
}

/// Build a session window for a test, with one tab per title given.
pub fn session_window(id: u32, titles: &[&str]) -> BrowserWindow {
    use crate::model::{Tab, WindowOrigin};
    return BrowserWindow {
        id,
        browser: Browser::Chrome,
        desktop: None,
        geometry: Some(Geometry::new(0, 0, 1280, 800)),
        state: WindowState::Normal,
        active_tab: Some(0),
        tabs: titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                return Tab::new(index, format!("https://example.org/{index}"), *title);
            })
            .collect(),
        origin: WindowOrigin::SessionFileOnly,
        enabled: true,
        group: None,
        tags: Vec::new(),
        native_id: None,
    };
}

/// Build a session out of windows described by the addresses they hold.
///
/// Addresses are what two captures are matched by, so a test about matching
/// has to spell them out rather than let a helper invent them.
pub fn session_of(windows: &[&[&str]]) -> SessionSnapshot {
    use crate::model::{Tab, WindowOrigin};
    let windows = windows
        .iter()
        .enumerate()
        .map(|(position, urls)| {
            return BrowserWindow {
                id: position as u32 + 1,
                browser: Browser::Chrome,
                desktop: None,
                geometry: Some(Geometry::new(0, 0, 1280, 800)),
                state: WindowState::Normal,
                active_tab: Some(0),
                tabs: urls
                    .iter()
                    .enumerate()
                    .map(|(index, url)| return Tab::new(index, *url, *url))
                    .collect(),
                origin: WindowOrigin::SessionFileOnly,
                enabled: true,
                group: None,
                tags: Vec::new(),
                native_id: None,
            };
        })
        .collect();
    return SessionSnapshot::new("2026-12-07T09:00:00+01:00".to_string(), Vec::new(), windows);
}

/// Ids of a set of windows, for comparing before and after a launch.
pub fn ids_of(windows: &[NativeWindow]) -> BTreeSet<NativeWindowId> {
    return windows.iter().map(|window| return window.id).collect();
}
