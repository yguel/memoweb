//! Serializable data model of a captured browser session.
//!
//! This module defines the on-disk JSON format. Every type here is a plain
//! data holder: it knows nothing about X11, about Chrome's internal files, or
//! about any GUI toolkit.

use serde::{Deserialize, Serialize};

use crate::ports::NativeWindowId;

/// Version of the JSON snapshot format written by this crate.
///
/// Bump this whenever a change to [`SessionSnapshot`] is not backward
/// compatible, and extend [`crate::store`] with the corresponding migration.
///
/// Version 2 added the session name, the favourite mark and the per-window
/// `enabled` flag. All three have serde defaults, so a version 1 file still
/// loads: it simply has no name, is not a favourite, and has every window
/// enabled.
///
/// Version 3 added `group` and `tags` on a window, both optional in the same
/// way: a file from version 1 or 2 reads as one where nothing is grouped and
/// nothing is tagged.
pub const FORMAT_VERSION: u32 = 3;

/// Default for [`BrowserWindow::enabled`], used when reading an older file.
///
/// A window recorded before the flag existed was certainly meant to be
/// restored, so the default has to be `true`.
fn enabled_by_default() -> bool {
    return true;
}

/// A browser family we know how to inspect and relaunch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    /// Google Chrome, the build distributed by Google.
    Chrome,
    /// Chromium, the open-source build.
    Chromium,
    /// Mozilla Firefox.
    Firefox,
}

impl Browser {
    /// Executable name used to relaunch this browser.
    pub fn command(self) -> &'static str {
        match self {
            Browser::Chrome => return "google-chrome",
            Browser::Chromium => return "chromium",
            Browser::Firefox => return "firefox",
        }
    }

    /// Human readable name, for the GUI and for log messages.
    pub fn label(self) -> &'static str {
        match self {
            Browser::Chrome => return "Google Chrome",
            Browser::Chromium => return "Chromium",
            Browser::Firefox => return "Firefox",
        }
    }

    /// Suffix the window manager appends to the page title, if any.
    ///
    /// Chrome sets `_NET_WM_NAME` to `"<page title> - Google Chrome"`. Removing
    /// the suffix is what lets us match a native window against a tab title.
    pub fn title_suffix(self) -> &'static str {
        match self {
            Browser::Chrome => return " - Google Chrome",
            Browser::Chromium => return " - Chromium",
            Browser::Firefox => return " — Mozilla Firefox",
        }
    }
}

/// Position and size of a window, in root-window pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Geometry {
    /// Distance from the left edge of the root window.
    pub x: i32,
    /// Distance from the top edge of the root window.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
}

impl Geometry {
    /// Build a geometry from its position and size.
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        return Self {
            x,
            y,
            width,
            height,
        };
    }

    /// Manhattan distance between the top-left corners, used as a tie-breaker
    /// when several windows carry the same title.
    pub fn origin_distance(&self, other: &Geometry) -> i64 {
        return (self.x as i64 - other.x as i64).abs() + (self.y as i64 - other.y as i64).abs();
    }
}

/// Coarse window state, as reported by the window manager.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowState {
    /// Ordinary window, neither minimised nor enlarged.
    #[default]
    Normal,
    /// Iconified; its geometry is the one it will return to.
    Minimized,
    /// Filling the work area of its monitor.
    Maximized,
    /// Filling the whole monitor, decorations included.
    Fullscreen,
}

/// One tab of a browser window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Position of the tab inside its window, starting at zero.
    pub index: usize,
    /// The address to reopen. Already unwrapped: see [`crate::url_unwrap`].
    pub url: String,
    /// Page title as last seen by the browser.
    #[serde(default)]
    pub title: String,
    /// Whether the tab is pinned.
    #[serde(default)]
    pub pinned: bool,
    /// Set when the tab was suspended by an extension and the real address had
    /// to be recovered from a wrapper URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrapped_url: Option<String>,
}

impl Tab {
    /// Build an ordinary tab: not pinned, address taken at face value.
    pub fn new(index: usize, url: impl Into<String>, title: impl Into<String>) -> Self {
        return Self {
            index,
            url: url.into(),
            title: title.into(),
            pinned: false,
            wrapped_url: None,
        };
    }

    /// True when the address was recovered from a suspender or viewer wrapper.
    pub fn was_wrapped(&self) -> bool {
        return self.wrapped_url.is_some();
    }
}

/// How much of a window's information we managed to collect.
///
/// Capture joins two independent sources: the browser's own session file, which
/// knows the tabs, and the window manager, which knows the desktop. A window
/// may be described by only one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowOrigin {
    /// Tabs from the session file, desktop and geometry from the window manager.
    Joined,
    /// Only the session file: the window could not be matched on screen.
    SessionFileOnly,
    /// Only the window manager: tabs are unknown, the title is all we have.
    WindowManagerOnly,
}

/// A browser window with its tabs and its place on the desktops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserWindow {
    /// Identifier stable within one snapshot, used by the GUI for selection.
    pub id: u32,
    /// Which browser owns the window.
    pub browser: Browser,
    /// Index of the virtual desktop, or `None` when unknown or sticky.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Position and size, when either source reported them.
    pub geometry: Option<Geometry>,
    /// Minimised, maximised or ordinary.
    #[serde(default)]
    pub state: WindowState,
    /// Index into [`Self::tabs`] of the tab that was in front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tab: Option<usize>,
    /// The tabs, in display order.
    pub tabs: Vec<Tab>,
    /// Which sources described this window.
    pub origin: WindowOrigin,
    /// Whether a restore should reopen this window.
    ///
    /// Lets a saved session be pruned without losing what was pruned: a
    /// disabled window stays in the file and can be switched back on.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// The group this window belongs to, if any.
    ///
    /// A window has at most one group, which is what makes a group usable as
    /// a name for a part of the session: *the three windows I read papers
    /// in*. Use [`Self::tags`] for anything a window can have several of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Free labels on this window, kept sorted and without duplicates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The window as the window manager knows it, when this snapshot
    /// describes what is on screen right now.
    ///
    /// Never written to a file: an identifier means nothing once the window
    /// is gone, and a session is meant to outlive the windows it describes.
    /// It is what lets the interface close exactly the window that was
    /// picked, rather than one that merely holds the same addresses.
    #[serde(skip)]
    pub native_id: Option<NativeWindowId>,
}

impl BrowserWindow {
    /// Title shown for the window: the active tab, falling back to the first.
    pub fn display_title(&self) -> &str {
        return self
            .active_tab
            .and_then(|i| return self.tabs.get(i))
            .or_else(|| return self.tabs.first())
            .map(|t| return t.title.as_str())
            .unwrap_or("(no tab)");
    }

    /// A short label for the window, for lists and confirmation messages.
    pub fn summary(&self) -> String {
        return format!("{} ({} tabs)", self.display_title(), self.tabs.len());
    }

    /// Addresses to pass to the browser when reopening this window, in order.
    pub fn urls(&self) -> Vec<String> {
        return self.tabs.iter().map(|t| return t.url.clone()).collect();
    }

    /// Whether this window carries `tag`.
    pub fn has_tag(&self, tag: &str) -> bool {
        return self.tags.iter().any(|held| return held == tag);
    }

    /// Put `tag` on this window, keeping the list sorted and unique.
    ///
    /// Returns whether anything changed, so a caller can tell a real edit
    /// from a no-op and leave the unsaved marker alone.
    pub fn add_tag(&mut self, tag: &str) -> bool {
        let Some(tag) = clean_label(tag) else {
            return false;
        };
        if self.has_tag(&tag) {
            return false;
        }
        self.tags.push(tag);
        self.tags.sort();
        return true;
    }

    /// Take `tag` off this window. Returns whether it was there.
    pub fn remove_tag(&mut self, tag: &str) -> bool {
        let before = self.tags.len();
        self.tags.retain(|held| return held != tag);
        return self.tags.len() != before;
    }
}

/// Tidy a group or tag name, rejecting one that says nothing.
///
/// Names are typed by hand, and a stray space would otherwise create a
/// second group that looks identical to the first.
pub fn clean_label(label: &str) -> Option<String> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }
    return Some(trimmed.to_string());
}

/// A virtual desktop (also called a workspace) of the window manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktop {
    /// Position of the desktop, counted from zero.
    pub index: u32,
    /// Name set by the window manager, e.g. `"web"`. Empty when unnamed.
    #[serde(default)]
    pub name: String,
}

impl Desktop {
    /// Label for the GUI: the name when there is one, otherwise the number.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            return format!("Desktop {}", self.index);
        } else {
            return format!("{} ({})", self.name, self.index);
        }
    }
}

/// Turn a capture timestamp into something short enough to list.
///
/// A session with no name is shown by its date, and the stored RFC 3339
/// timestamp is too long and too technical for a list of twenty of them. Only
/// the date and the hour are kept: `2026-12-05 12:42`. Anything that does not
/// look like RFC 3339 is passed through unchanged, because a timestamp we
/// cannot read is still better than an empty label.
pub fn pretty_stamp(captured_at: &str) -> String {
    let bytes = captured_at.as_bytes();
    let shaped = bytes.len() >= 16
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':';
    if !shaped {
        return captured_at.to_string();
    }
    return format!("{} {}", &captured_at[..10], &captured_at[11..16]);
}

/// A full capture: every browser window, with the desktop layout it sat in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    /// Format the file was written in; see [`FORMAT_VERSION`].
    pub format_version: u32,
    /// Capture time, RFC 3339 with offset.
    pub captured_at: String,
    /// A name the user gave this session, shown instead of the date.
    ///
    /// The file keeps its dated name whatever happens, so renaming costs
    /// nothing and two sessions may share a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the user marked this session as one to keep at hand.
    #[serde(default)]
    pub favourite: bool,
    /// Machine the capture was taken on, so a restore elsewhere can warn.
    #[serde(default)]
    pub hostname: String,
    /// Desktop layout at capture time, so a restore can warn about a mismatch.
    pub desktops: Vec<Desktop>,
    /// Every captured browser window.
    pub windows: Vec<BrowserWindow>,
}

impl SessionSnapshot {
    /// Build a snapshot stamped with the current format version.
    pub fn new(captured_at: String, desktops: Vec<Desktop>, windows: Vec<BrowserWindow>) -> Self {
        return Self {
            format_version: FORMAT_VERSION,
            captured_at,
            name: None,
            favourite: false,
            hostname: String::new(),
            desktops,
            windows,
        };
    }

    /// What to call this session: its name when it has one, else its date.
    pub fn display_name(&self) -> String {
        return match &self.name {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => pretty_stamp(&self.captured_at),
        };
    }

    /// How many windows a restore would actually reopen.
    pub fn enabled_window_count(&self) -> usize {
        return self.windows.iter().filter(|w| return w.enabled).count();
    }

    /// Add windows to this session, giving each a fresh identifier.
    ///
    /// Used to grow a saved session with whatever is open now. Identifiers
    /// are reassigned rather than reused, because the incoming windows were
    /// numbered in their own capture and would otherwise collide.
    pub fn add_windows(&mut self, incoming: impl IntoIterator<Item = BrowserWindow>) -> usize {
        let mut next = self
            .windows
            .iter()
            .map(|window| return window.id)
            .max()
            .unwrap_or(0);
        let mut added = 0;
        for mut window in incoming {
            next += 1;
            window.id = next;
            self.windows.push(window);
            added += 1;
        }
        // A merged session may now cover desktops the original never saw.
        self.absorb_desktops();
        return added;
    }

    /// Bring windows over from another session.
    ///
    /// They are copied, not moved: the session they came from is left exactly
    /// as it was, because memoweb has no claim on a file the user did not ask
    /// to change. Each copy arrives switched on, so what was just brought in
    /// is part of what a restore reopens, and the names of the desktops it
    /// sits on come across with it.
    ///
    /// Returns how many windows were taken.
    pub fn take_windows(&mut self, from: &SessionSnapshot, ids: &[u32]) -> usize {
        let incoming: Vec<BrowserWindow> = from
            .windows
            .iter()
            .filter(|window| return ids.contains(&window.id))
            .map(|window| {
                let mut copy = window.clone();
                // The copy lives in a file from now on: it answers to no
                // window on screen, whatever the capture it came from saw.
                copy.native_id = None;
                copy.origin = WindowOrigin::SessionFileOnly;
                copy.enabled = true;
                return copy;
            })
            .collect();
        for desktop in &from.desktops {
            let wanted = incoming
                .iter()
                .any(|window| return window.desktop == Some(desktop.index));
            let known = self
                .desktops
                .iter()
                .any(|mine| return mine.index == desktop.index);
            if wanted && !known {
                self.desktops.push(desktop.clone());
            }
        }
        return self.add_windows(incoming);
    }

    /// Make sure every desktop the windows refer to appears in the layout.
    ///
    /// Keeps [`Self::desktop_name`] meaningful after a merge, without
    /// inventing names for desktops that were never described.
    fn absorb_desktops(&mut self) {
        for index in self.occupied_desktops() {
            if !self.desktops.iter().any(|d| return d.index == index) {
                self.desktops.push(Desktop {
                    index,
                    name: String::new(),
                });
            }
        }
        self.desktops.sort_by_key(|desktop| return desktop.index);
    }

    /// Remove a window by its identifier, reporting whether it was there.
    pub fn remove_window(&mut self, id: u32) -> bool {
        let before = self.windows.len();
        self.windows.retain(|window| return window.id != id);
        return self.windows.len() != before;
    }

    /// Turn a window on or off for restores, reporting whether it was found.
    pub fn set_window_enabled(&mut self, id: u32, enabled: bool) -> bool {
        for window in &mut self.windows {
            if window.id == id {
                window.enabled = enabled;
                return true;
            }
        }
        return false;
    }

    /// Enable or disable every window sitting on one desktop.
    pub fn set_desktop_enabled(&mut self, desktop: u32, enabled: bool) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if window.desktop == Some(desktop) {
                window.enabled = enabled;
                changed += 1;
            }
        }
        return changed;
    }

    /// Every group named in this session, sorted and without duplicates.
    pub fn groups(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .windows
            .iter()
            .filter_map(|window| return window.group.clone())
            .collect();
        names.sort();
        names.dedup();
        return names;
    }

    /// Every tag used in this session, sorted and without duplicates.
    pub fn tags(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .windows
            .iter()
            .flat_map(|window| return window.tags.iter().cloned())
            .collect();
        names.sort();
        names.dedup();
        return names;
    }

    /// Identifiers of the windows in `group`, in session order.
    pub fn windows_in_group(&self, group: &str) -> Vec<u32> {
        return self
            .windows
            .iter()
            .filter(|window| return window.group.as_deref() == Some(group))
            .map(|window| return window.id)
            .collect();
    }

    /// Identifiers of the windows carrying `tag`, in session order.
    pub fn windows_with_tag(&self, tag: &str) -> Vec<u32> {
        return self
            .windows
            .iter()
            .filter(|window| return window.has_tag(tag))
            .map(|window| return window.id)
            .collect();
    }

    /// Put the given windows in `group`, or take them out of theirs.
    ///
    /// Passing `None` clears the group, which is how a group is dissolved:
    /// clear it on every member and it stops existing, since a group is
    /// nothing but the name its windows share.
    pub fn set_group(&mut self, ids: &[u32], group: Option<&str>) -> usize {
        let wanted = group.and_then(clean_label);
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) && window.group != wanted {
                window.group = wanted.clone();
                changed += 1;
            }
        }
        return changed;
    }

    /// Rename a group, keeping its windows together.
    pub fn rename_group(&mut self, old: &str, new: &str) -> usize {
        let Some(new) = clean_label(new) else {
            return 0;
        };
        let mut changed = 0;
        for window in &mut self.windows {
            if window.group.as_deref() == Some(old) {
                window.group = Some(new.clone());
                changed += 1;
            }
        }
        return changed;
    }

    /// Put `tag` on the given windows.
    pub fn add_tag(&mut self, ids: &[u32], tag: &str) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) && window.add_tag(tag) {
                changed += 1;
            }
        }
        return changed;
    }

    /// Take `tag` off the given windows.
    pub fn remove_tag(&mut self, ids: &[u32], tag: &str) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) && window.remove_tag(tag) {
                changed += 1;
            }
        }
        return changed;
    }

    /// Take `tag` off every window, which is how a tag is deleted.
    pub fn drop_tag(&mut self, tag: &str) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if window.remove_tag(tag) {
                changed += 1;
            }
        }
        return changed;
    }

    /// Enable or disable every window of a group.
    pub fn set_group_enabled(&mut self, group: &str, enabled: bool) -> usize {
        let ids = self.windows_in_group(group);
        return self.set_windows_enabled(&ids, enabled);
    }

    /// Enable or disable every window carrying a tag.
    pub fn set_tag_enabled(&mut self, tag: &str, enabled: bool) -> usize {
        let ids = self.windows_with_tag(tag);
        return self.set_windows_enabled(&ids, enabled);
    }

    /// Enable or disable a set of windows at once.
    pub fn set_windows_enabled(&mut self, ids: &[u32], enabled: bool) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) && window.enabled != enabled {
                window.enabled = enabled;
                changed += 1;
            }
        }
        return changed;
    }

    /// Turn a set of windows the other way round, each on its own.
    ///
    /// Not the same as enabling or disabling them all: a selection that
    /// straddles both states keeps its shape, which is what makes it useful
    /// for swapping *what I want today* with *what I did yesterday*.
    pub fn toggle_windows_enabled(&mut self, ids: &[u32]) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) {
                window.enabled = !window.enabled;
                changed += 1;
            }
        }
        return changed;
    }

    /// Remove a set of windows at once, reporting how many went.
    pub fn remove_windows(&mut self, ids: &[u32]) -> usize {
        let before = self.windows.len();
        self.windows
            .retain(|window| return !ids.contains(&window.id));
        return before - self.windows.len();
    }

    /// Send a set of windows to a desktop, or to no desktop at all.
    ///
    /// This changes the record, not the screen: it says where a restore
    /// should put these windows. The desktop is added to the snapshot's own
    /// list if it did not know it, so the list and the windows agree.
    pub fn set_windows_desktop(&mut self, ids: &[u32], desktop: Option<u32>) -> usize {
        let mut changed = 0;
        for window in &mut self.windows {
            if ids.contains(&window.id) && window.desktop != desktop {
                window.desktop = desktop;
                changed += 1;
            }
        }
        if changed > 0 {
            self.absorb_desktops();
        }
        return changed;
    }

    /// A session holding these windows, as a new session of its own.
    ///
    /// Used to keep a variant without touching the original: *the same
    /// reading list, pruned*. The copy starts with no name and no star —
    /// those belong to the file it will be written to, not to this one — and
    /// every window it keeps is switched on, since a copy of a selection is
    /// the selection, not a record of what was left out.
    pub fn copy_of(&self, only_enabled: bool) -> Self {
        let windows: Vec<BrowserWindow> = self
            .windows
            .iter()
            .filter(|window| return window.enabled || !only_enabled)
            .cloned()
            .map(|mut window| {
                if only_enabled {
                    window.enabled = true;
                }
                return window;
            })
            .collect();
        let mut copy = Self::new(self.captured_at.clone(), self.desktops.clone(), windows);
        copy.hostname = self.hostname.clone();
        return copy;
    }

    /// How many windows the snapshot holds.
    pub fn window_count(&self) -> usize {
        return self.windows.len();
    }

    /// How many tabs the snapshot holds, across every window.
    pub fn tab_count(&self) -> usize {
        return self.windows.iter().map(|w| return w.tabs.len()).sum();
    }

    /// Desktop indices that actually hold at least one window, sorted.
    pub fn occupied_desktops(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .windows
            .iter()
            .filter_map(|w| return w.desktop)
            .collect();
        v.sort_unstable();
        v.dedup();
        return v;
    }

    /// Windows sitting on the given desktop.
    pub fn windows_on(&self, desktop: u32) -> impl Iterator<Item = &BrowserWindow> {
        return self
            .windows
            .iter()
            .filter(move |w| return w.desktop == Some(desktop));
    }

    /// Name recorded for a desktop index, if the capture knew one.
    pub fn desktop_name(&self, index: u32) -> Option<&str> {
        return self
            .desktops
            .iter()
            .find(|d| return d.index == index)
            .map(|d| return d.name.as_str())
            .filter(|n| return !n.is_empty());
    }

    /// Number of tabs whose address had to be recovered from a wrapper URL.
    pub fn wrapped_tab_count(&self) -> usize {
        return self
            .windows
            .iter()
            .flat_map(|w| return &w.tabs)
            .filter(|t| return t.was_wrapped())
            .count();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unnamed_session_is_listed_by_its_date_and_hour() {
        // The stored form is RFC 3339; what a list needs is far shorter.
        assert_eq!(
            pretty_stamp("2026-12-05T12:42:33.875769097+01:00"),
            "2026-12-05 12:42"
        );
        assert_eq!(
            pretty_stamp("2026-12-05T12:42:33+01:00"),
            "2026-12-05 12:42"
        );
    }

    #[test]
    fn an_unreadable_timestamp_is_shown_as_it_stands() {
        // Better an odd label than none: the file is still openable.
        assert_eq!(pretty_stamp("whenever"), "whenever");
        assert_eq!(pretty_stamp(""), "");
    }
}
