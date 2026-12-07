//! Working out what has to change for the screen to match a session.
//!
//! Restoring only ever adds: it opens what a session holds and leaves
//! everything else alone. Applying a session is the stronger operation —
//! *make the screen look like this* — so it also has to recognise the windows
//! that are already open, and the ones that have no business being open.
//!
//! The two sides share no identifier. A window read from a file was captured
//! minutes or months ago, while the window on screen is live, so they are
//! compared by the only thing that survives: their addresses. Two windows
//! count as the same when they share enough of them, which tolerates a tab
//! opened or closed since the capture without declaring two different windows
//! identical.
//!
//! Nothing here touches the system; it decides, and [`crate::service`] acts.

use std::collections::BTreeSet;

use crate::model::{BrowserWindow, SessionSnapshot};
use crate::ports::NativeWindowId;

/// Fraction of addresses two windows must share to count as the same window.
///
/// Measured against the larger of the two, so a window whose tabs are a
/// subset of another's does not pass on that alone.
const SAME_WINDOW: f32 = 0.5;

/// Scores are compared as integers, so that ties break reproducibly.
const SCORE_SCALE: f32 = 1_000.0;

/// What applying a session would do to the screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Identifiers, within the session, of the windows to open.
    pub open: Vec<u32>,
    /// Windows on screen to close.
    pub close: Vec<NativeWindowId>,
    /// Windows the session asks for that are already open, and are therefore
    /// left exactly as they are.
    pub keep: usize,
    /// Browser windows on screen whose tabs could not be read.
    ///
    /// They are left alone rather than closed: memoweb does not know what
    /// they hold, so it is in no position to decide they are unwanted.
    pub unreadable: usize,
    /// Whether no browser window was on screen at all when this was made.
    ///
    /// Such a plan closes nothing, because there is nothing to close yet,
    /// and it is not what applying the session will really do: starting the
    /// browser makes it reopen its own last session first. The operation
    /// deals with that; a plan shown to the user has to say so.
    pub cold_start: bool,
}

impl Plan {
    /// Whether the screen already matches the session.
    pub fn is_empty(&self) -> bool {
        return self.open.is_empty() && self.close.is_empty();
    }
}

/// Work out what to open and what to close.
///
/// `wanted` is the session to apply and `live` a capture of what is open now;
/// `browser_windows_on_screen` is how many browser windows the window manager
/// reports, which is what tells us how many of them the capture could not
/// account for.
pub fn plan(
    wanted: &SessionSnapshot,
    live: &SessionSnapshot,
    browser_windows_on_screen: usize,
) -> Plan {
    let asked: Vec<&BrowserWindow> = wanted
        .windows
        .iter()
        .filter(|window| return window.enabled)
        .collect();
    let on_screen: Vec<&BrowserWindow> = live
        .windows
        .iter()
        .filter(|window| return window.native_id.is_some())
        .collect();

    let pairs = pair(&asked, &on_screen);
    let asked_taken: BTreeSet<usize> = pairs.iter().map(|(index, _)| return *index).collect();
    let live_taken: BTreeSet<usize> = pairs.iter().map(|(_, index)| return *index).collect();

    let open = asked
        .iter()
        .enumerate()
        .filter(|(index, _)| return !asked_taken.contains(index))
        .map(|(_, window)| return window.id)
        .collect();
    let close = on_screen
        .iter()
        .enumerate()
        .filter(|(index, _)| return !live_taken.contains(index))
        .filter_map(|(_, window)| return window.native_id)
        .collect();

    return Plan {
        open,
        close,
        keep: pairs.len(),
        unreadable: browser_windows_on_screen.saturating_sub(on_screen.len()),
        cold_start: browser_windows_on_screen == 0,
    };
}

/// The windows on screen that `wanted` stands for, for closing them.
///
/// A window picked in the live view carries the identifier of the very window
/// it was read from, and that is used in preference to anything else: two
/// windows holding the same addresses cannot be told apart by address alone,
/// and the user pointed at one of them. A window read from a file has no
/// identifier and is looked for by its addresses.
pub fn live_ids_for(wanted: &[&BrowserWindow], live: &[&BrowserWindow]) -> Vec<NativeWindowId> {
    let mut found: BTreeSet<NativeWindowId> = BTreeSet::new();
    let mut by_address: Vec<&BrowserWindow> = Vec::new();
    for window in wanted {
        match window.native_id {
            Some(id) => {
                found.insert(id);
            }
            None => by_address.push(window),
        }
    }

    // Only the windows not already spoken for, so one window on screen is
    // never claimed twice.
    let remaining: Vec<&BrowserWindow> = live
        .iter()
        .filter(|window| {
            return window
                .native_id
                .is_some_and(|id| return !found.contains(&id));
        })
        .copied()
        .collect();
    for (_, live_index) in pair(&by_address, &remaining) {
        if let Some(id) = remaining[live_index].native_id {
            found.insert(id);
        }
    }

    return found.into_iter().collect();
}

/// Pair up windows that hold the same addresses, best match first.
///
/// Returns `(index in wanted, index in live)` for every pair found. Greedy,
/// like the capture's own join: each window is claimed once, and a pair below
/// [`SAME_WINDOW`] is never formed.
pub fn pair(wanted: &[&BrowserWindow], live: &[&BrowserWindow]) -> Vec<(usize, usize)> {
    let mut candidates: Vec<(i64, usize, usize)> = Vec::new();
    for (wanted_index, want) in wanted.iter().enumerate() {
        for (live_index, open) in live.iter().enumerate() {
            let score = overlap(want, open);
            if score < SAME_WINDOW {
                continue;
            }
            candidates.push(((score * SCORE_SCALE) as i64, wanted_index, live_index));
        }
    }

    // Best score first, then by position in each list, so the outcome does
    // not depend on iteration order.
    candidates.sort_by(|a, b| {
        return b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2));
    });

    let mut wanted_taken = vec![false; wanted.len()];
    let mut live_taken = vec![false; live.len()];
    let mut pairs = Vec::new();
    for (_, wanted_index, live_index) in candidates {
        if wanted_taken[wanted_index] || live_taken[live_index] {
            continue;
        }
        wanted_taken[wanted_index] = true;
        live_taken[live_index] = true;
        pairs.push((wanted_index, live_index));
    }
    pairs.sort_unstable();
    return pairs;
}

/// How much of their addresses two windows share, from 0 to 1.
pub fn overlap(left: &BrowserWindow, right: &BrowserWindow) -> f32 {
    let here: BTreeSet<&str> = left
        .tabs
        .iter()
        .map(|tab| return tab.url.as_str())
        .collect();
    let there: BTreeSet<&str> = right
        .tabs
        .iter()
        .map(|tab| return tab.url.as_str())
        .collect();
    if here.is_empty() || there.is_empty() {
        return 0.0;
    }
    let shared = here.intersection(&there).count();
    return shared as f32 / here.len().max(there.len()) as f32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Browser, Tab, WindowOrigin, WindowState};

    /// A window holding exactly these addresses.
    fn window(id: u32, urls: &[&str]) -> BrowserWindow {
        return BrowserWindow {
            id,
            browser: Browser::Chrome,
            desktop: Some(1),
            geometry: None,
            state: WindowState::Normal,
            active_tab: Some(0),
            tabs: urls
                .iter()
                .enumerate()
                .map(|(index, url)| return Tab::new(index, (*url).to_string(), *url))
                .collect(),
            origin: WindowOrigin::Joined,
            enabled: true,
            group: None,
            tags: Vec::new(),
            native_id: None,
        };
    }

    /// The same, as a window on screen.
    fn on_screen(id: u32, native: u64, urls: &[&str]) -> BrowserWindow {
        let mut window = window(id, urls);
        window.native_id = Some(NativeWindowId(native));
        return window;
    }

    fn snapshot(windows: Vec<BrowserWindow>) -> SessionSnapshot {
        return SessionSnapshot::new("2026-12-07T10:00:00+01:00".to_string(), Vec::new(), windows);
    }

    #[test]
    fn two_windows_with_the_same_addresses_are_the_same_window() {
        let left = window(1, &["https://a", "https://b"]);
        let right = window(2, &["https://b", "https://a"]);
        assert_eq!(overlap(&left, &right), 1.0);
    }

    #[test]
    fn a_tab_opened_since_the_capture_does_not_make_it_another_window() {
        let saved = window(1, &["https://a", "https://b", "https://c"]);
        let now = window(2, &["https://a", "https://b", "https://c", "https://d"]);
        assert!(overlap(&saved, &now) >= SAME_WINDOW);
    }

    #[test]
    fn windows_sharing_one_address_in_five_are_not_the_same_window() {
        let left = window(1, &["https://a", "https://b", "https://c", "https://d"]);
        let right = window(2, &["https://a", "https://z"]);
        assert!(overlap(&left, &right) < SAME_WINDOW);
        assert!(pair(&[&left], &[&right]).is_empty());
    }

    #[test]
    fn a_window_on_screen_is_claimed_only_once() {
        let first = window(1, &["https://a", "https://b"]);
        let second = window(2, &["https://a", "https://b"]);
        let open = on_screen(9, 100, &["https://a", "https://b"]);
        let pairs = pair(&[&first, &second], &[&open]);
        assert_eq!(pairs, vec![(0, 0)]);
    }

    #[test]
    fn applying_opens_what_is_missing_and_closes_what_is_surplus() {
        let wanted = snapshot(vec![
            window(1, &["https://keep"]),
            window(2, &["https://missing"]),
        ]);
        let live = snapshot(vec![
            on_screen(7, 100, &["https://keep"]),
            on_screen(8, 200, &["https://surplus"]),
        ]);

        let plan = plan(&wanted, &live, 2);

        assert_eq!(plan.open, vec![2]);
        assert_eq!(plan.close, vec![NativeWindowId(200)]);
        assert_eq!(plan.keep, 1);
        assert_eq!(plan.unreadable, 0);
    }

    #[test]
    fn a_disabled_window_is_never_opened_and_is_closed_if_it_is_open() {
        let mut off = window(2, &["https://off"]);
        off.enabled = false;
        let wanted = snapshot(vec![window(1, &["https://on"]), off]);
        let live = snapshot(vec![on_screen(8, 200, &["https://off"])]);

        let plan = plan(&wanted, &live, 1);

        assert_eq!(plan.open, vec![1]);
        assert_eq!(plan.close, vec![NativeWindowId(200)]);
        assert_eq!(plan.keep, 0);
    }

    #[test]
    fn a_window_whose_tabs_could_not_be_read_is_left_alone() {
        let wanted = snapshot(vec![window(1, &["https://a"])]);
        let live = snapshot(vec![on_screen(7, 100, &["https://a"])]);

        // Three browser windows on screen, only one of them accounted for.
        let plan = plan(&wanted, &live, 3);

        assert!(plan.close.is_empty());
        assert_eq!(plan.unreadable, 2);
    }

    #[test]
    fn a_screen_that_already_matches_needs_no_change() {
        let wanted = snapshot(vec![window(1, &["https://a"])]);
        let live = snapshot(vec![on_screen(7, 100, &["https://a"])]);

        assert!(plan(&wanted, &live, 1).is_empty());
    }

    #[test]
    fn a_window_picked_on_screen_is_closed_by_its_identifier() {
        let picked = on_screen(1, 100, &["https://a"]);
        let twin = on_screen(2, 200, &["https://a"]);
        let live = vec![&picked, &twin];

        // Both hold the same address; only the one pointed at must go.
        assert_eq!(live_ids_for(&[&picked], &live), vec![NativeWindowId(100)]);
    }

    #[test]
    fn a_window_read_from_a_file_is_found_by_its_addresses() {
        let saved = window(1, &["https://a", "https://b"]);
        let open = on_screen(5, 300, &["https://a", "https://b"]);

        assert_eq!(live_ids_for(&[&saved], &[&open]), vec![NativeWindowId(300)]);
    }

    #[test]
    fn a_window_that_is_not_open_closes_nothing() {
        let saved = window(1, &["https://gone"]);
        let open = on_screen(5, 300, &["https://other"]);

        assert!(live_ids_for(&[&saved], &[&open]).is_empty());
    }
}
