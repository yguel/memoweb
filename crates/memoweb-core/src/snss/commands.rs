//! Identifiers of the session commands we decode.
//!
//! The values come from Chromium's `session_service_commands.cc`. They are
//! stable in practice but are an internal detail, so unknown identifiers are
//! always ignored rather than treated as an error. The payload shape differs
//! per command: some are pickles, others a bare sequence of 32-bit integers.

/// `kCommandSetTabWindow`: raw `[window_id, tab_id]`. Attaches a tab.
pub const SET_TAB_WINDOW: u8 = 0;

/// `kCommandSetTabIndexInWindow`: raw `[tab_id, index]`. Tab order.
pub const SET_TAB_INDEX_IN_WINDOW: u8 = 2;

/// `kCommandTabClosed`: raw `[tab_id, ..]`. Cancels the tab.
pub const TAB_CLOSED: u8 = 3;

/// `kCommandWindowClosed`: raw `[window_id, ..]`. Cancels the window.
pub const WINDOW_CLOSED: u8 = 4;

/// `kCommandUpdateTabNavigation`: pickle `(tab_id, index, url, title, ..)`.
pub const UPDATE_TAB_NAVIGATION: u8 = 6;

/// `kCommandSetSelectedNavigationIndex`: raw `[tab_id, index]`. Which entry of
/// the tab's history is current, i.e. the address actually displayed.
pub const SET_SELECTED_NAVIGATION_INDEX: u8 = 7;

/// `kCommandSetSelectedTabInIndex`: raw `[window_id, index]`. Active tab.
pub const SET_SELECTED_TAB_IN_INDEX: u8 = 8;

/// `kCommandSetWindowType`: raw `[window_id, type]`. Zero means a tabbed
/// browser window; other values are popups, apps and devtools.
pub const SET_WINDOW_TYPE: u8 = 9;

/// Value of [`SET_WINDOW_TYPE`] for an ordinary tabbed browser window.
pub const WINDOW_TYPE_TABBED: i32 = 0;

/// `kCommandSetPinnedState`: pickle `(tab_id, pinned)`.
pub const SET_PINNED_STATE: u8 = 12;

/// `kCommandSetWindowBounds3`: raw `[window_id, x, y, width, height, state]`.
pub const SET_WINDOW_BOUNDS3: u8 = 14;

/// `kCommandSetWindowWorkspace2`: pickle `(window_id, workspace)`. Empty on
/// window managers that do not report a workspace name, which is why the
/// desktop is read from the window manager instead.
pub const SET_WINDOW_WORKSPACE2: u8 = 15;

/// Values of `ui::WindowShowState`, the last field of [`SET_WINDOW_BOUNDS3`].
pub mod show_state {
    /// The window is iconified.
    pub const MINIMIZED: i32 = 2;
    /// The window fills the work area.
    pub const MAXIMIZED: i32 = 3;
    /// The window fills the monitor.
    pub const FULLSCREEN: i32 = 4;
}
