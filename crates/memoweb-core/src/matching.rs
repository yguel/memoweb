//! Pairing the windows a browser reports with the windows on screen.
//!
//! Capture joins two sources that share no identifier:
//!
//! * the browser's session file knows the tabs and their addresses, but not
//!   which virtual desktop a window sits on;
//! * the window manager knows the desktop and the geometry, but sees a window
//!   as a single title.
//!
//! The only usable bridge is the title: a browser names its window after its
//! active tab. That is a heuristic, not an identity, so the join scores every
//! candidate pair and assigns greedily from the best score down. Ties are
//! broken by geometry and then by position in each list, which is close to
//! creation order in both. A window that cannot be paired is reported rather
//! than silently dropped, and the GUI shows its reduced status.

use crate::model::{BrowserWindow, Geometry, WindowOrigin};
use crate::ports::{NativeWindow, NativeWindowId};

/// Score of a pair whose titles are exactly equal.
const SCORE_TITLE_EXACT: i64 = 1_000;

/// Score of a pair where one title is a prefix of the other, which happens
/// when a page changed its title while the session file was being written.
const SCORE_TITLE_PREFIX: i64 = 400;

/// Shortest prefix we accept, so that short common titles do not collide.
const MIN_PREFIX_LEN: usize = 12;

/// Bonus for identical geometry.
const SCORE_GEOMETRY_EXACT: i64 = 150;

/// Largest bonus for a merely nearby geometry.
const SCORE_GEOMETRY_NEAR: i64 = 100;

/// Below this score a pair is not considered a match at all.
const SCORE_FLOOR: i64 = 1;

/// A browser window enriched with what the window manager knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedWindow {
    /// The window, with desktop and geometry filled in when they were found.
    pub window: BrowserWindow,
    /// The window on screen, when one was found.
    pub native_id: Option<NativeWindowId>,
}

/// Result of joining the two sources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JoinOutcome {
    /// Every window we know of, screen order first, then session-only ones.
    pub windows: Vec<MatchedWindow>,
    /// Browser windows on screen that no session entry could explain.
    pub unmatched_native: Vec<NativeWindow>,
}

impl JoinOutcome {
    /// How many windows were described by both sources.
    pub fn joined_count(&self) -> usize {
        return self
            .windows
            .iter()
            .filter(|w| return w.window.origin == WindowOrigin::Joined)
            .count();
    }
}

/// One candidate pairing, before assignment.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    session_index: usize,
    native_index: usize,
    score: i64,
}

/// Join session windows with the windows on screen.
///
/// `session_windows` comes from a [`crate::ports::TabSource`] and
/// `native_windows` from a [`crate::ports::WindowManager`]; only native
/// windows of the same browser are considered.
pub fn join(session_windows: Vec<BrowserWindow>, native_windows: &[NativeWindow]) -> JoinOutcome {
    let mut candidates = Vec::new();
    for (session_index, session) in session_windows.iter().enumerate() {
        for (native_index, native) in native_windows.iter().enumerate() {
            if native.browser != Some(session.browser) {
                continue;
            }
            let Some(score) = score_pair(session, native) else {
                continue;
            };
            candidates.push(Candidate {
                session_index,
                native_index,
                score,
            });
        }
    }

    // Best score first; ties resolved by list position so that the result does
    // not depend on iteration order and stays reproducible.
    candidates.sort_by(|a, b| {
        return b
            .score
            .cmp(&a.score)
            .then(a.session_index.cmp(&b.session_index))
            .then(a.native_index.cmp(&b.native_index));
    });

    let mut session_taken = vec![false; session_windows.len()];
    let mut native_taken = vec![false; native_windows.len()];
    // Native window index chosen for each session window.
    let mut pairing: Vec<Option<usize>> = vec![None; session_windows.len()];

    for candidate in candidates {
        if session_taken[candidate.session_index] || native_taken[candidate.native_index] {
            continue;
        }
        session_taken[candidate.session_index] = true;
        native_taken[candidate.native_index] = true;
        pairing[candidate.session_index] = Some(candidate.native_index);
    }

    let mut matched = Vec::with_capacity(session_windows.len());
    for (session_index, mut window) in session_windows.into_iter().enumerate() {
        let native_id = match pairing[session_index] {
            Some(native_index) => {
                let native = &native_windows[native_index];
                window.desktop = native.desktop;
                // The window manager is authoritative for what is on screen;
                // the session file may hold stale bounds.
                if native.geometry.is_some() {
                    window.geometry = native.geometry;
                }
                window.state = native.state;
                window.origin = WindowOrigin::Joined;
                Some(native.id)
            }
            None => {
                window.origin = WindowOrigin::SessionFileOnly;
                None
            }
        };
        matched.push(MatchedWindow { window, native_id });
    }

    // Present windows in screen order, so the list reads like the desktops do.
    matched.sort_by_key(|m| {
        return m
            .native_id
            .and_then(|id| return native_windows.iter().position(|n| return n.id == id))
            .unwrap_or(usize::MAX);
    });

    let unmatched_native = native_windows
        .iter()
        .enumerate()
        .filter(|(index, native)| return !native_taken[*index] && native.browser.is_some())
        .map(|(_, native)| return native.clone())
        .collect();

    return JoinOutcome {
        windows: matched,
        unmatched_native,
    };
}

/// Score a candidate pair, or `None` when the two cannot be the same window.
fn score_pair(session: &BrowserWindow, native: &NativeWindow) -> Option<i64> {
    let session_title = session.display_title().trim();
    let native_title = native.page_title().trim();

    let mut score = if session_title == native_title && !session_title.is_empty() {
        SCORE_TITLE_EXACT
    } else if is_prefix_match(session_title, native_title) {
        SCORE_TITLE_PREFIX
    } else {
        0
    };

    if let (Some(a), Some(b)) = (session.geometry, native.geometry) {
        score += geometry_score(&a, &b);
    }

    return (score >= SCORE_FLOOR).then_some(score);
}

/// Whether one title is a long enough prefix of the other.
fn is_prefix_match(a: &str, b: &str) -> bool {
    let (shorter, longer) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if shorter.chars().count() < MIN_PREFIX_LEN {
        return false;
    }
    return longer.starts_with(shorter);
}

/// Bonus for two geometries being the same or close.
fn geometry_score(a: &Geometry, b: &Geometry) -> i64 {
    if a == b {
        return SCORE_GEOMETRY_EXACT;
    }
    let distance = a.origin_distance(b);
    if a.width == b.width && a.height == b.height && distance == 0 {
        return SCORE_GEOMETRY_EXACT;
    }
    // Fade the bonus out over roughly one screen width.
    let faded = SCORE_GEOMETRY_NEAR - distance / 20;
    return faded.max(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Browser, Tab, WindowState};

    fn session_window(id: u32, titles: &[&str], active: usize) -> BrowserWindow {
        return BrowserWindow {
            id,
            browser: Browser::Chrome,
            desktop: None,
            geometry: None,
            state: WindowState::Normal,
            active_tab: Some(active),
            tabs: titles
                .iter()
                .enumerate()
                .map(|(i, t)| return Tab::new(i, format!("https://example.org/{i}"), *t))
                .collect(),
            origin: WindowOrigin::SessionFileOnly,
            enabled: true,
            group: None,
            tags: Vec::new(),
            native_id: None,
        };
    }

    fn native(id: u64, title: &str, desktop: u32) -> NativeWindow {
        return NativeWindow {
            id: NativeWindowId(id),
            browser: Some(Browser::Chrome),
            title: format!("{title} - Google Chrome"),
            desktop: Some(desktop),
            geometry: None,
            state: WindowState::Normal,
            pid: Some(42),
        };
    }

    #[test]
    fn exact_title_match_transfers_the_desktop() {
        let session = vec![session_window(1, &["Rust docs"], 0)];
        let on_screen = vec![native(0x10, "Rust docs", 7)];

        let outcome = join(session, &on_screen);
        assert_eq!(outcome.windows.len(), 1);
        assert_eq!(outcome.windows[0].window.desktop, Some(7));
        assert_eq!(outcome.windows[0].window.origin, WindowOrigin::Joined);
        assert_eq!(outcome.windows[0].native_id, Some(NativeWindowId(0x10)));
        assert!(outcome.unmatched_native.is_empty());
    }

    #[test]
    fn active_tab_title_is_the_one_compared() {
        // The window is named after its active tab, not its first one.
        let session = vec![session_window(1, &["First", "Active page title"], 1)];
        let on_screen = vec![native(0x10, "Active page title", 3)];

        let outcome = join(session, &on_screen);
        assert_eq!(outcome.windows[0].window.desktop, Some(3));
    }

    #[test]
    fn duplicate_titles_are_assigned_in_order_not_merged() {
        // Four windows named "Google Gemini" is a real situation; each must
        // receive a distinct desktop rather than all collapsing onto one.
        let session = vec![
            session_window(1, &["Google Gemini"], 0),
            session_window(2, &["Google Gemini"], 0),
            session_window(3, &["Google Gemini"], 0),
        ];
        let on_screen = vec![
            native(0x10, "Google Gemini", 4),
            native(0x11, "Google Gemini", 9),
            native(0x12, "Google Gemini", 13),
        ];

        let outcome = join(session, &on_screen);
        let desktops: Vec<Option<u32>> = outcome
            .windows
            .iter()
            .map(|w| return w.window.desktop)
            .collect();
        assert_eq!(desktops, vec![Some(4), Some(9), Some(13)]);

        let ids: Vec<Option<NativeWindowId>> =
            outcome.windows.iter().map(|w| return w.native_id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(ids.iter().filter(|id| return id.is_some()).count(), 3);
    }

    #[test]
    fn geometry_breaks_a_tie_between_equal_titles() {
        let mut first = session_window(1, &["Same"], 0);
        first.geometry = Some(Geometry::new(1920, 0, 800, 600));
        let mut second = session_window(2, &["Same"], 0);
        second.geometry = Some(Geometry::new(0, 0, 800, 600));

        let mut left = native(0x10, "Same", 1);
        left.geometry = Some(Geometry::new(0, 0, 800, 600));
        let mut right = native(0x11, "Same", 2);
        right.geometry = Some(Geometry::new(1920, 0, 800, 600));

        let outcome = join(vec![first, second], &[left, right]);
        // The window at x=1920 must land on the desktop of the window at x=1920.
        let by_id: Vec<(Option<NativeWindowId>, Option<u32>)> = outcome
            .windows
            .iter()
            .map(|w| return (w.native_id, w.window.desktop))
            .collect();
        assert!(by_id.contains(&(Some(NativeWindowId(0x11)), Some(2))));
        assert!(by_id.contains(&(Some(NativeWindowId(0x10)), Some(1))));
    }

    #[test]
    fn session_window_without_a_counterpart_is_kept_and_flagged() {
        let session = vec![session_window(1, &["Closed since capture"], 0)];
        let outcome = join(session, &[]);
        assert_eq!(outcome.windows.len(), 1);
        assert_eq!(
            outcome.windows[0].window.origin,
            WindowOrigin::SessionFileOnly
        );
        assert_eq!(outcome.windows[0].window.desktop, None);
    }

    #[test]
    fn native_window_without_a_counterpart_is_reported() {
        let on_screen = vec![native(0x10, "Opened after the session was written", 2)];
        let outcome = join(Vec::new(), &on_screen);
        assert_eq!(outcome.unmatched_native.len(), 1);
        assert_eq!(outcome.joined_count(), 0);
    }

    #[test]
    fn a_window_of_another_browser_is_never_paired() {
        let session = vec![session_window(1, &["Shared title"], 0)];
        let mut firefox = native(0x10, "Shared title", 5);
        firefox.browser = Some(Browser::Firefox);

        let outcome = join(session, &[firefox]);
        assert_eq!(outcome.windows[0].window.desktop, None);
        assert_eq!(outcome.unmatched_native.len(), 1);
    }

    #[test]
    fn short_titles_do_not_match_by_prefix() {
        let session = vec![session_window(1, &["Home"], 0)];
        let on_screen = vec![native(0x10, "Home page of the project", 1)];
        let outcome = join(session, &on_screen);
        assert_eq!(
            outcome.windows[0].window.desktop, None,
            "\"Home\" is too short to be trusted as a prefix"
        );
    }

    #[test]
    fn long_prefix_still_matches_after_a_title_change() {
        let session = vec![session_window(1, &["Reinforcement learning basics"], 0)];
        let on_screen = vec![native(0x10, "Reinforcement learning basics - part two", 6)];
        let outcome = join(session, &on_screen);
        assert_eq!(outcome.windows[0].window.desktop, Some(6));
    }
}
