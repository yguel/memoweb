//! Replay of a session command log into windows and tabs.
//!
//! The log is append-only, so decoding means replaying it in order: the last
//! value of a field wins, and a close command cancels everything said about
//! that window or tab. Windows and tabs keep the order in which they first
//! appear, which is close to creation order and is used later to break ties
//! when matching against windows on screen.

use std::collections::HashMap;

use super::commands as cmd;
use super::pickle::PickleReader;
use super::record::RecordReader;
use super::SnssError;
use crate::model::{Browser, BrowserWindow, Geometry, Tab, WindowOrigin, WindowState};
use crate::url_unwrap::unwrap_url;

/// One entry of a tab's navigation history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Navigation {
    /// Position in the tab's history.
    pub index: i32,
    /// Address of the entry, exactly as Chrome stored it.
    pub url: String,
    /// Page title at the time the entry was written.
    pub title: String,
}

/// A tab as described by the log, before any interpretation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawTab {
    /// Chrome's own identifier for the tab.
    pub id: i32,
    /// Position inside the window, from `kCommandSetTabIndexInWindow`.
    pub index_in_window: i32,
    /// Whether the tab is pinned to the left of the tab strip.
    pub pinned: bool,
    /// Which history entry is current. `None` means use the highest index.
    pub selected_navigation_index: Option<i32>,
    /// History entries, keyed by their index.
    pub navigations: HashMap<i32, Navigation>,
}

impl RawTab {
    /// The history entry the tab is actually showing.
    ///
    /// Chrome keeps several entries per tab, so picking the wrong one would
    /// restore a page the user had already navigated away from. The selected
    /// index is authoritative; without it the highest index is the best guess.
    pub fn current_navigation(&self) -> Option<&Navigation> {
        return self
            .selected_navigation_index
            .and_then(|i| return self.navigations.get(&i))
            .or_else(|| {
                return self
                    .navigations
                    .iter()
                    .max_by_key(|(index, _)| return **index)
                    .map(|(_, nav)| return nav);
            });
    }
}

/// A window as described by the log, before any interpretation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawWindow {
    /// Chrome's own identifier for the window.
    pub id: i32,
    /// Position and size Chrome last recorded.
    pub bounds: Option<Geometry>,
    /// Minimised, maximised or ordinary, as Chrome recorded it.
    pub state: WindowState,
    /// Index of the active tab within the window.
    pub selected_tab_index: Option<i32>,
    /// Workspace name reported by Chrome, usually empty on Linux.
    pub workspace: Option<String>,
    /// `kCommandSetWindowType`; `None` when the log never said.
    pub window_type: Option<i32>,
    /// Tabs in display order.
    pub tabs: Vec<RawTab>,
}

impl RawWindow {
    /// Whether this is an ordinary tabbed window rather than a popup or
    /// devtools window. Windows that never declared a type are kept.
    pub fn is_tabbed(&self) -> bool {
        return self
            .window_type
            .is_none_or(|t| return t == cmd::WINDOW_TYPE_TABBED);
    }
}

/// Everything a session file says about the browser's windows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawSession {
    /// Declared format version of the file.
    pub version: i32,
    /// Windows in first-appearance order.
    pub windows: Vec<RawWindow>,
}

/// Mutable state while replaying the log.
#[derive(Default)]
struct Replay {
    /// Window id to its data, plus the order windows were first seen in.
    windows: HashMap<i32, RawWindow>,
    window_order: Vec<i32>,
    /// Tab id to its data, plus first-seen order.
    tabs: HashMap<i32, RawTab>,
    tab_order: Vec<i32>,
    /// Which window each tab belongs to.
    tab_window: HashMap<i32, i32>,
}

impl Replay {
    fn window(&mut self, id: i32) -> &mut RawWindow {
        return self.windows.entry(id).or_insert_with(|| {
            self.window_order.push(id);
            return RawWindow {
                id,
                ..Default::default()
            };
        });
    }

    fn tab(&mut self, id: i32) -> &mut RawTab {
        return self.tabs.entry(id).or_insert_with(|| {
            self.tab_order.push(id);
            return RawTab {
                id,
                ..Default::default()
            };
        });
    }

    fn close_window(&mut self, id: i32) {
        self.windows.remove(&id);
        self.window_order.retain(|w| return *w != id);
        let orphans: Vec<i32> = self
            .tab_window
            .iter()
            .filter(|(_, w)| return **w == id)
            .map(|(t, _)| return *t)
            .collect();
        for tab in orphans {
            self.close_tab(tab);
        }
    }

    fn close_tab(&mut self, id: i32) {
        self.tabs.remove(&id);
        self.tab_order.retain(|t| return *t != id);
        self.tab_window.remove(&id);
    }
}

/// Decode a session file into the windows and tabs it describes.
///
/// Individual malformed commands are skipped: a session file written by a
/// newer Chrome, or one Chrome is in the middle of extending, should still
/// yield everything that could be read.
pub fn decode(data: &[u8]) -> Result<RawSession, SnssError> {
    let reader = RecordReader::new(data)?;
    let version = reader.version();
    let mut state = Replay::default();

    for record in reader {
        // A command we cannot parse tells us nothing; the rest of the log is
        // still meaningful, so move on instead of failing the whole file.
        let _ = apply(&mut state, record.id, record.content);
    }

    return Ok(assemble(version, state));
}

/// Apply one command to the replay state.
fn apply(state: &mut Replay, id: u8, content: &[u8]) -> Result<(), SnssError> {
    match id {
        cmd::SET_TAB_WINDOW => {
            let mut r = PickleReader::without_header(content);
            let window_id = r.read_i32()?;
            let tab_id = r.read_i32()?;
            state.window(window_id);
            state.tab(tab_id);
            state.tab_window.insert(tab_id, window_id);
        }
        cmd::SET_TAB_INDEX_IN_WINDOW => {
            let mut r = PickleReader::without_header(content);
            let tab_id = r.read_i32()?;
            let index = r.read_i32()?;
            state.tab(tab_id).index_in_window = index;
        }
        cmd::TAB_CLOSED => {
            let mut r = PickleReader::without_header(content);
            state.close_tab(r.read_i32()?);
        }
        cmd::WINDOW_CLOSED => {
            let mut r = PickleReader::without_header(content);
            state.close_window(r.read_i32()?);
        }
        cmd::UPDATE_TAB_NAVIGATION => {
            let mut r = PickleReader::with_header(content)?;
            let tab_id = r.read_i32()?;
            let index = r.read_i32()?;
            let url = r.read_string()?;
            // The title may be missing when Chrome truncated a long command.
            let title = r.read_string16().unwrap_or_default();
            state
                .tab(tab_id)
                .navigations
                .insert(index, Navigation { index, url, title });
        }
        cmd::SET_SELECTED_NAVIGATION_INDEX => {
            let mut r = PickleReader::without_header(content);
            let tab_id = r.read_i32()?;
            let index = r.read_i32()?;
            state.tab(tab_id).selected_navigation_index = Some(index);
        }
        cmd::SET_SELECTED_TAB_IN_INDEX => {
            let mut r = PickleReader::without_header(content);
            let window_id = r.read_i32()?;
            let index = r.read_i32()?;
            state.window(window_id).selected_tab_index = Some(index);
        }
        cmd::SET_WINDOW_TYPE => {
            let mut r = PickleReader::without_header(content);
            let window_id = r.read_i32()?;
            let kind = r.read_i32()?;
            state.window(window_id).window_type = Some(kind);
        }
        cmd::SET_PINNED_STATE => {
            let mut r = PickleReader::with_header(content)?;
            let tab_id = r.read_i32()?;
            let pinned = r.read_bool()?;
            state.tab(tab_id).pinned = pinned;
        }
        cmd::SET_WINDOW_BOUNDS3 => {
            let mut r = PickleReader::without_header(content);
            let window_id = r.read_i32()?;
            let geometry =
                Geometry::new(r.read_i32()?, r.read_i32()?, r.read_i32()?, r.read_i32()?);
            let show_state = r.read_i32().unwrap_or(0);
            let window = state.window(window_id);
            window.bounds = Some(geometry);
            window.state = match show_state {
                cmd::show_state::MINIMIZED => WindowState::Minimized,
                cmd::show_state::MAXIMIZED => WindowState::Maximized,
                cmd::show_state::FULLSCREEN => WindowState::Fullscreen,
                _ => WindowState::Normal,
            };
        }
        cmd::SET_WINDOW_WORKSPACE2 => {
            let mut r = PickleReader::with_header(content)?;
            let window_id = r.read_i32()?;
            let workspace = r.read_string()?;
            state.window(window_id).workspace = Some(workspace);
        }
        _ => {}
    }
    return Ok(());
}

/// Turn the replay state into windows holding their tabs, in order.
fn assemble(version: i32, mut state: Replay) -> RawSession {
    // Group tabs by window, keeping first-appearance order within each group.
    let mut grouped: HashMap<i32, Vec<RawTab>> = HashMap::new();
    for tab_id in &state.tab_order {
        let Some(window_id) = state.tab_window.get(tab_id).copied() else {
            // A tab never attached to a window cannot be placed; Chrome writes
            // these for tabs it is still setting up.
            continue;
        };
        if let Some(tab) = state.tabs.get(tab_id) {
            grouped.entry(window_id).or_default().push(tab.clone());
        }
    }

    let mut windows = Vec::with_capacity(state.window_order.len());
    for window_id in &state.window_order {
        let Some(mut window) = state.windows.remove(window_id) else {
            continue;
        };
        let mut tabs = grouped.remove(window_id).unwrap_or_default();
        // Sort by the position Chrome recorded, keeping first-seen order for
        // tabs that share an index.
        tabs.sort_by_key(|t| return t.index_in_window);
        window.tabs = tabs;
        windows.push(window);
    }

    return RawSession { version, windows };
}

impl RawSession {
    /// Convert to the serialisable model, resolving addresses and titles.
    ///
    /// Only tabbed windows with at least one usable tab are kept: popups and
    /// windows Chrome recorded but never populated are noise for a restore.
    /// Geometry and state come from the session file; the desktop is left
    /// unset because Chrome does not know it, and is filled in later by
    /// [`crate::matching`].
    pub fn to_browser_windows(&self, browser: Browser) -> Vec<BrowserWindow> {
        let mut out = Vec::new();
        for raw in self.windows.iter().filter(|w| return w.is_tabbed()) {
            let mut tabs = Vec::with_capacity(raw.tabs.len());
            for (position, raw_tab) in raw.tabs.iter().enumerate() {
                let Some(nav) = raw_tab.current_navigation() else {
                    continue;
                };
                let unwrapped = unwrap_url(&nav.url);
                // Prefer the title the wrapper carried: a suspended tab's own
                // title is the extension's placeholder.
                let title = unwrapped
                    .title
                    .clone()
                    .filter(|t| return !t.is_empty())
                    .unwrap_or_else(|| return nav.title.clone());
                tabs.push(Tab {
                    index: position,
                    url: unwrapped.url,
                    title,
                    pinned: raw_tab.pinned,
                    wrapped_url: unwrapped.wrapped,
                });
            }
            if tabs.is_empty() {
                continue;
            }
            let active_tab = raw
                .selected_tab_index
                .and_then(|i| return usize::try_from(i).ok())
                .filter(|i| return *i < tabs.len());
            out.push(BrowserWindow {
                id: 0, // assigned when the snapshot is built
                browser,
                desktop: None,
                geometry: raw.bounds,
                state: raw.state,
                active_tab,
                tabs,
                origin: WindowOrigin::SessionFileOnly,
                enabled: true,
                group: None,
                tags: Vec::new(),
                native_id: None,
            });
        }
        return out;
    }
}
