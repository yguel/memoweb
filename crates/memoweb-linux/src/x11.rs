//! Window manager access through X11 and the EWMH conventions.
//!
//! Virtual desktops are not an X11 concept: they come from the Extended Window
//! Manager Hints, a set of properties the window manager publishes on the root
//! window and on each client window. Everything here is therefore a property
//! read or a client message sent to the root window, which is how `wmctrl`
//! works too.
//!
//! Only X11 is supported. Wayland deliberately denies an application the right
//! to enumerate or move other windows, so the same features cannot be offered
//! there; a Wayland backend would need per-compositor interfaces.

use memoweb_core::model::{Browser, Desktop, Geometry, WindowState};
use memoweb_core::ports::{NativeWindow, NativeWindowId, PortError, PortResult, WindowManager};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

/// Value of `_NET_WM_DESKTOP` for a window shown on every desktop.
const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;

/// Source indication for a client message: "a pager or another tool", which is
/// what we are. Window managers trust it for move and close requests.
const SOURCE_PAGER: u32 = 2;

/// `_NET_WM_STATE` actions.
const STATE_REMOVE: u32 = 0;
const STATE_ADD: u32 = 1;

/// Presence bits of `_NET_MOVERESIZE_WINDOW`, for x, y, width and height.
const MOVERESIZE_ALL: u32 = (1 << 8) | (1 << 9) | (1 << 10) | (1 << 11);

/// The atoms we need, interned once.
struct Atoms {
    client_list: u32,
    number_of_desktops: u32,
    current_desktop: u32,
    desktop_names: u32,
    wm_desktop: u32,
    wm_name: u32,
    wm_pid: u32,
    wm_state: u32,
    state_maximized_vert: u32,
    state_maximized_horz: u32,
    state_fullscreen: u32,
    state_hidden: u32,
    close_window: u32,
    moveresize_window: u32,
    utf8_string: u32,
}

impl Atoms {
    fn intern(connection: &RustConnection) -> PortResult<Self> {
        let get = |name: &str| -> PortResult<u32> {
            return connection
                .intern_atom(false, name.as_bytes())
                .map_err(to_port_error)?
                .reply()
                .map_err(to_port_error)
                .map(|reply| return reply.atom);
        };
        return Ok(Self {
            client_list: get("_NET_CLIENT_LIST")?,
            number_of_desktops: get("_NET_NUMBER_OF_DESKTOPS")?,
            current_desktop: get("_NET_CURRENT_DESKTOP")?,
            desktop_names: get("_NET_DESKTOP_NAMES")?,
            wm_desktop: get("_NET_WM_DESKTOP")?,
            wm_name: get("_NET_WM_NAME")?,
            wm_pid: get("_NET_WM_PID")?,
            wm_state: get("_NET_WM_STATE")?,
            state_maximized_vert: get("_NET_WM_STATE_MAXIMIZED_VERT")?,
            state_maximized_horz: get("_NET_WM_STATE_MAXIMIZED_HORZ")?,
            state_fullscreen: get("_NET_WM_STATE_FULLSCREEN")?,
            state_hidden: get("_NET_WM_STATE_HIDDEN")?,
            close_window: get("_NET_CLOSE_WINDOW")?,
            moveresize_window: get("_NET_MOVERESIZE_WINDOW")?,
            utf8_string: get("UTF8_STRING")?,
        });
    }
}

/// A window manager reached over X11.
pub struct X11WindowManager {
    connection: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl X11WindowManager {
    /// Connect to the display named by `DISPLAY`.
    ///
    /// Fails when there is no X11 display, which is the case under a pure
    /// Wayland session; the caller is expected to report that plainly.
    pub fn connect() -> PortResult<Self> {
        let (connection, screen_number) = x11rb::connect(None).map_err(|error| {
            return PortError::Unavailable(format!("cannot open the X11 display: {error}"));
        })?;
        let root = connection
            .setup()
            .roots
            .get(screen_number)
            .ok_or_else(|| return PortError::Unavailable("no screen on this display".into()))?
            .root;
        let atoms = Atoms::intern(&connection)?;
        return Ok(Self {
            connection,
            root,
            atoms,
        });
    }

    /// Read a property as a list of 32-bit values.
    fn property_u32(&self, window: Window, property: u32) -> PortResult<Vec<u32>> {
        let reply = self
            .connection
            .get_property(false, window, property, AtomEnum::ANY, 0, u32::MAX)
            .map_err(to_port_error)?
            .reply()
            .map_err(|_| return PortError::WindowGone(NativeWindowId(window.into())))?;
        return Ok(reply
            .value32()
            .map(|values| return values.collect())
            .unwrap_or_default());
    }

    /// Read a property as raw bytes.
    fn property_bytes(&self, window: Window, property: u32, kind: u32) -> PortResult<Vec<u8>> {
        let reply = self
            .connection
            .get_property(false, window, property, kind, 0, u32::MAX)
            .map_err(to_port_error)?
            .reply()
            .map_err(|_| return PortError::WindowGone(NativeWindowId(window.into())))?;
        return Ok(reply.value);
    }

    /// The window title, preferring the UTF-8 property over the legacy one.
    fn window_title(&self, window: Window) -> String {
        let utf8 = self
            .property_bytes(window, self.atoms.wm_name, self.atoms.utf8_string)
            .unwrap_or_default();
        if !utf8.is_empty() {
            return String::from_utf8_lossy(&utf8).into_owned();
        }
        let legacy = self
            .property_bytes(window, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into())
            .unwrap_or_default();
        return String::from_utf8_lossy(&legacy).into_owned();
    }

    /// Which browser a window belongs to, from its `WM_CLASS`.
    fn window_browser(&self, window: Window) -> Option<Browser> {
        let raw = self
            .property_bytes(window, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())
            .ok()?;
        let text = String::from_utf8_lossy(&raw).to_ascii_lowercase();
        // WM_CLASS holds two NUL-separated strings: instance then class.
        return browser_from_wm_class(&text);
    }

    /// Absolute position and size of a window.
    fn window_geometry(&self, window: Window) -> Option<Geometry> {
        let geometry = self.connection.get_geometry(window).ok()?.reply().ok()?;
        // A window's own coordinates are relative to its frame, so ask the
        // server to translate them into root coordinates.
        let absolute = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        return Some(Geometry::new(
            absolute.dst_x.into(),
            absolute.dst_y.into(),
            geometry.width.into(),
            geometry.height.into(),
        ));
    }

    /// Coarse state of a window, from `_NET_WM_STATE`.
    fn window_state(&self, window: Window) -> WindowState {
        let states = self
            .property_u32(window, self.atoms.wm_state)
            .unwrap_or_default();
        if states.contains(&self.atoms.state_fullscreen) {
            return WindowState::Fullscreen;
        }
        if states.contains(&self.atoms.state_hidden) {
            return WindowState::Minimized;
        }
        if states.contains(&self.atoms.state_maximized_vert)
            && states.contains(&self.atoms.state_maximized_horz)
        {
            return WindowState::Maximized;
        }
        return WindowState::Normal;
    }

    /// Send a client message to the root window, the way EWMH requires.
    fn send_to_root(&self, window: Window, message_type: u32, data: [u32; 5]) -> PortResult<()> {
        let event = ClientMessageEvent::new(32, window, message_type, data);
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                event,
            )
            .map_err(to_port_error)?;
        self.connection.flush().map_err(to_port_error)?;
        return Ok(());
    }

    /// Add or remove one `_NET_WM_STATE` atom.
    fn change_state(&self, window: Window, action: u32, first: u32, second: u32) -> PortResult<()> {
        return self.send_to_root(
            window,
            self.atoms.wm_state,
            [action, first, second, SOURCE_PAGER, 0],
        );
    }
}

impl WindowManager for X11WindowManager {
    fn desktops(&self) -> PortResult<Vec<Desktop>> {
        let count = self
            .property_u32(self.root, self.atoms.number_of_desktops)?
            .first()
            .copied()
            .unwrap_or(1);

        // _NET_DESKTOP_NAMES is a run of NUL-terminated UTF-8 strings, and may
        // name fewer desktops than there are.
        let raw = self
            .property_bytes(self.root, self.atoms.desktop_names, self.atoms.utf8_string)
            .unwrap_or_default();
        let names: Vec<String> = raw
            .split(|byte| return *byte == 0)
            .filter(|part| return !part.is_empty())
            .map(|part| return String::from_utf8_lossy(part).into_owned())
            .collect();

        return Ok((0..count)
            .map(|index| {
                return Desktop {
                    index,
                    name: names.get(index as usize).cloned().unwrap_or_default(),
                };
            })
            .collect());
    }

    fn current_desktop(&self) -> PortResult<u32> {
        return Ok(self
            .property_u32(self.root, self.atoms.current_desktop)?
            .first()
            .copied()
            .unwrap_or(0));
    }

    fn windows(&self) -> PortResult<Vec<NativeWindow>> {
        let ids = self.property_u32(self.root, self.atoms.client_list)?;
        let mut windows = Vec::with_capacity(ids.len());
        for id in ids {
            // A window can disappear between the listing and the queries; such
            // a window is simply skipped.
            let desktop = self
                .property_u32(id, self.atoms.wm_desktop)
                .ok()
                .and_then(|values| return values.first().copied())
                .filter(|value| return *value != ALL_DESKTOPS);
            let pid = self
                .property_u32(id, self.atoms.wm_pid)
                .ok()
                .and_then(|values| return values.first().copied());
            windows.push(NativeWindow {
                id: NativeWindowId(id.into()),
                browser: self.window_browser(id),
                title: self.window_title(id),
                desktop,
                geometry: self.window_geometry(id),
                state: self.window_state(id),
                pid,
            });
        }
        return Ok(windows);
    }

    fn move_to_desktop(&self, window: NativeWindowId, desktop: u32) -> PortResult<()> {
        let id = to_x11_window(window)?;
        return self.send_to_root(id, self.atoms.wm_desktop, [desktop, SOURCE_PAGER, 0, 0, 0]);
    }

    fn set_geometry(&self, window: NativeWindowId, geometry: Geometry) -> PortResult<()> {
        let id = to_x11_window(window)?;

        // A maximised window ignores a resize, so leave that state first.
        self.change_state(
            id,
            STATE_REMOVE,
            self.atoms.state_maximized_vert,
            self.atoms.state_maximized_horz,
        )?;
        self.change_state(id, STATE_REMOVE, self.atoms.state_fullscreen, 0)?;

        let flags = MOVERESIZE_ALL | (SOURCE_PAGER << 12);
        return self.send_to_root(
            id,
            self.atoms.moveresize_window,
            [
                flags,
                geometry.x.max(0) as u32,
                geometry.y.max(0) as u32,
                geometry.width.max(1) as u32,
                geometry.height.max(1) as u32,
            ],
        );
    }

    fn set_state(&self, window: NativeWindowId, state: WindowState) -> PortResult<()> {
        let id = to_x11_window(window)?;
        return match state {
            WindowState::Maximized => self.change_state(
                id,
                STATE_ADD,
                self.atoms.state_maximized_vert,
                self.atoms.state_maximized_horz,
            ),
            WindowState::Fullscreen => {
                self.change_state(id, STATE_ADD, self.atoms.state_fullscreen, 0)
            }
            WindowState::Normal => self.change_state(
                id,
                STATE_REMOVE,
                self.atoms.state_maximized_vert,
                self.atoms.state_maximized_horz,
            ),
            // Nothing useful to do: a restored window should not be hidden.
            WindowState::Minimized => Ok(()),
        };
    }

    fn close_window(&self, window: NativeWindowId) -> PortResult<()> {
        let id = to_x11_window(window)?;
        // _NET_CLOSE_WINDOW is the polite request the close button sends, so
        // the browser saves its session instead of being killed.
        return self.send_to_root(id, self.atoms.close_window, [0, SOURCE_PAGER, 0, 0, 0]);
    }
}

/// Narrow an opaque window id back to an X11 window.
fn to_x11_window(window: NativeWindowId) -> PortResult<Window> {
    return Window::try_from(window.0)
        .map_err(|_| return PortError::Other(format!("{window} is not an X11 window id")));
}

/// Recognise a browser from the lowercased contents of `WM_CLASS`.
///
/// Separate from the connection so it can be tested without a display.
pub fn browser_from_wm_class(wm_class: &str) -> Option<Browser> {
    if wm_class.contains("google-chrome") {
        return Some(Browser::Chrome);
    }
    if wm_class.contains("chromium") {
        return Some(Browser::Chromium);
    }
    // Firefox announces itself as "navigator" / "firefox", and the Snap build
    // as "firefox" / "firefox-esr" depending on the channel.
    if wm_class.contains("firefox") || wm_class.contains("navigator") {
        return Some(Browser::Firefox);
    }
    return None;
}

/// Turn an X11 failure into a port error.
fn to_port_error<E: std::fmt::Display>(error: E) -> PortError {
    return PortError::Other(format!("X11 request failed: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_is_recognised_from_its_wm_class() {
        // WM_CLASS holds two NUL-separated strings.
        assert_eq!(
            browser_from_wm_class("google-chrome\0google-chrome\0"),
            Some(Browser::Chrome)
        );
    }

    #[test]
    fn chromium_and_firefox_are_recognised() {
        assert_eq!(
            browser_from_wm_class("chromium\0chromium\0"),
            Some(Browser::Chromium)
        );
        assert_eq!(
            browser_from_wm_class("navigator\0firefox\0"),
            Some(Browser::Firefox)
        );
    }

    #[test]
    fn other_applications_are_not_browsers() {
        assert_eq!(browser_from_wm_class("gnome-terminal\0"), None);
        assert_eq!(browser_from_wm_class(""), None);
    }
}
