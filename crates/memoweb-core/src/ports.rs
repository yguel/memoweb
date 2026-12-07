//! The interfaces the core needs from the outside world.
//!
//! The core decides *what* to do; these traits describe *how* it reaches the
//! system, and are implemented elsewhere (`memoweb-linux` for X11 and Chrome).
//! Keeping them here is what makes the core testable with fakes and portable:
//! supporting Wayland, or another browser, means adding an implementation and
//! changing nothing in this crate.

use crate::model::{Browser, BrowserWindow, Desktop, Geometry, WindowState};

/// Identifier of a window as the window manager knows it.
///
/// Opaque on purpose: an X11 window id is a `u32`, other backends may differ,
/// and the core never interprets the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NativeWindowId(pub u64);

impl std::fmt::Display for NativeWindowId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        return write!(f, "0x{:x}", self.0);
    }
}

/// Why an operation on the desktop or the browser failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    /// The backend cannot be reached at all, for instance no X11 display.
    #[error("desktop environment unavailable: {0}")]
    Unavailable(String),

    /// The window disappeared between listing it and acting on it, which is
    /// normal when the user is closing windows at the same time.
    #[error("window {0} no longer exists")]
    WindowGone(NativeWindowId),

    /// The window manager does not implement the feature we need.
    #[error("the window manager does not support {0}")]
    Unsupported(&'static str),

    /// Reading the browser's own session data failed.
    #[error("cannot read {browser} session data: {reason}")]
    SessionUnreadable {
        /// Browser whose data could not be read.
        browser: &'static str,
        /// What went wrong.
        reason: String,
    },

    /// Starting the browser failed.
    #[error("cannot start {command}: {reason}")]
    LaunchFailed {
        /// The command we tried to run.
        command: String,
        /// What went wrong.
        reason: String,
    },

    /// Anything the backend could not classify further.
    #[error("{0}")]
    Other(String),
}

/// Result of an operation that crosses the boundary to the system.
pub type PortResult<T> = Result<T, PortError>;

/// A window as seen on screen, with no knowledge of its tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeWindow {
    /// Identifier given by the window manager.
    pub id: NativeWindowId,
    /// Which browser owns it, when it is a browser window at all.
    pub browser: Option<Browser>,
    /// Title shown by the window manager, suffix included.
    pub title: String,
    /// Virtual desktop, or `None` when the window is sticky or unknown.
    pub desktop: Option<u32>,
    /// Position and size on screen.
    pub geometry: Option<Geometry>,
    /// Minimised, maximised or ordinary.
    pub state: WindowState,
    /// Owning process, when the window manager reports it.
    pub pid: Option<u32>,
}

impl NativeWindow {
    /// The title without the browser's suffix, for comparison with a tab title.
    ///
    /// Chrome names a window `"<page title> - Google Chrome"`, so stripping the
    /// suffix is what allows a window on screen to be paired with a window in
    /// the session file.
    pub fn page_title(&self) -> &str {
        let Some(browser) = self.browser else {
            return self.title.as_str();
        };
        return self
            .title
            .strip_suffix(browser.title_suffix())
            .unwrap_or(&self.title);
    }
}

/// Read-only and write access to the window manager.
pub trait WindowManager {
    /// The virtual desktops, in order.
    fn desktops(&self) -> PortResult<Vec<Desktop>>;

    /// Index of the desktop currently shown.
    fn current_desktop(&self) -> PortResult<u32>;

    /// Every managed window, in the window manager's own order. That order is
    /// close to creation order and is used to break ties while matching.
    fn windows(&self) -> PortResult<Vec<NativeWindow>>;

    /// Send a window to another desktop.
    fn move_to_desktop(&self, window: NativeWindowId, desktop: u32) -> PortResult<()>;

    /// Move and resize a window.
    ///
    /// An implementation is expected to leave a maximised or fullscreen state
    /// first, since such a window ignores a resize request.
    fn set_geometry(&self, window: NativeWindowId, geometry: Geometry) -> PortResult<()>;

    /// Maximise, un-maximise or make a window fullscreen.
    fn set_state(&self, window: NativeWindowId, state: WindowState) -> PortResult<()>;

    /// Ask a window to close, the way the close button does, so that the
    /// browser saves its state instead of being killed.
    fn close_window(&self, window: NativeWindowId) -> PortResult<()>;
}

/// A source of tab information for one browser.
pub trait TabSource {
    /// Which browser this source describes.
    fn browser(&self) -> Browser;

    /// The windows and tabs the browser currently has open.
    ///
    /// Desktop and geometry may be absent: a browser usually does not know
    /// which virtual desktop it sits on.
    fn read_windows(&self) -> PortResult<Vec<BrowserWindow>>;
}

/// Opens browser windows, used when restoring a snapshot.
pub trait BrowserLauncher {
    /// Open one new window showing `urls`, the first as the active tab.
    fn open_window(&self, browser: Browser, urls: &[String]) -> PortResult<()>;
}

/// Source of the current time, so that snapshots are reproducible in tests.
pub trait Clock {
    /// Now, as RFC 3339 with a UTC offset.
    fn now_rfc3339(&self) -> String;

    /// Now, formatted for a file name: `YYYYmmdd-HHMMSS` in local time.
    fn now_file_stamp(&self) -> String;
}

/// Pauses execution, so that restore pacing can be tested without waiting.
pub trait Sleeper {
    /// Block for roughly `milliseconds`.
    fn sleep_ms(&self, milliseconds: u64);
}
