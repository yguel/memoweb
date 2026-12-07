//! Setting one session beside another.
//!
//! Two sessions captured at different times share no identifier: a window's
//! number means nothing outside the file it was written in. They are matched
//! the same way a session is matched to the screen, by the addresses their
//! windows hold, so the question this module answers is *which windows do
//! these two sessions have in common, and which has one the other has not*.
//!
//! It decides nothing and writes nothing: the pairing it returns is what the
//! interface draws, and what [`crate::model::SessionSnapshot::take_windows`]
//! then acts on when the user moves a window across.

use std::collections::BTreeMap;

use crate::model::{BrowserWindow, SessionSnapshot};
use crate::reconcile::{overlap, pair};

/// Which windows of a session a comparison takes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// Every window, whether a restore would reopen it or not.
    #[default]
    All,
    /// Only the windows a restore would reopen.
    Enabled,
    /// Only the windows a restore would skip.
    Disabled,
}

impl Scope {
    /// Whether a window belongs in a comparison of this scope.
    pub fn keeps(self, window: &BrowserWindow) -> bool {
        return match self {
            Self::All => true,
            Self::Enabled => window.enabled,
            Self::Disabled => !window.enabled,
        };
    }

    /// What to call this scope on screen.
    pub fn label(self) -> &'static str {
        return match self {
            Self::All => "Every window",
            Self::Enabled => "Only those switched on",
            Self::Disabled => "Only those switched off",
        };
    }
}

/// One line of a comparison laid out side by side.
///
/// A line holds what each session has on it: both, when the two were paired,
/// and one alone otherwise. It is the unit a difference is read in, the way
/// a line of a diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Identifier in the left session, when it has a window here.
    pub here: Option<u32>,
    /// Identifier in the right session, when it has a window here.
    pub there: Option<u32>,
    /// The desktop this line belongs under.
    pub desktop: Option<u32>,
}

impl Line {
    /// Whether both sessions hold this window.
    pub fn is_shared(&self) -> bool {
        return self.here.is_some() && self.there.is_some();
    }
}

/// A window's counterpart in the other session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counterpart {
    /// Identifier of the matching window, in the other session.
    pub id: u32,
    /// How much of their addresses the two share, from 0 to 1.
    ///
    /// A match is never formed below the threshold used for the screen, so
    /// this is a measure of how close the two are, not of whether they match.
    pub sameness: f32,
}

/// Which windows two sessions have in common.
///
/// "Here" is the session on the left of the comparison, the one windows are
/// taken from; "there" is the one they would go to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comparison {
    here: BTreeMap<u32, Counterpart>,
    there: BTreeMap<u32, Counterpart>,
    here_total: usize,
    there_total: usize,
}

impl Comparison {
    /// What the other session holds that answers to this window of *here*.
    pub fn here(&self, id: u32) -> Option<Counterpart> {
        return self.here.get(&id).copied();
    }

    /// What *here* holds that answers to this window of the other session.
    pub fn there(&self, id: u32) -> Option<Counterpart> {
        return self.there.get(&id).copied();
    }

    /// How many windows the two sessions have in common.
    pub fn shared(&self) -> usize {
        return self.here.len();
    }

    /// How many windows only the left session holds.
    pub fn only_here(&self) -> usize {
        return self.here_total - self.here.len();
    }

    /// How many windows only the right session holds.
    pub fn only_there(&self) -> usize {
        return self.there_total - self.there.len();
    }

    /// Whether the two sessions hold the same windows.
    pub fn is_agreed(&self) -> bool {
        return self.only_here() == 0 && self.only_there() == 0;
    }

    /// The windows of the left session that the right one has not, in the
    /// order they appear there.
    pub fn missing_from_there(&self, here: &SessionSnapshot) -> Vec<u32> {
        return here
            .windows
            .iter()
            .filter(|window| return !self.here.contains_key(&window.id))
            .map(|window| return window.id)
            .collect();
    }
}

impl Comparison {
    /// Lay the two sessions out side by side, desktop by desktop.
    ///
    /// Paired windows share a line; a window only one session holds has the
    /// line to itself. Lines are grouped by the desktop they sit on — the
    /// left session's, when it has the window — because a difference is read
    /// against the layout it belongs to, not against a flat list.
    pub fn lines(
        &self,
        here: &SessionSnapshot,
        there: &SessionSnapshot,
        scope: Scope,
    ) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        for window in &here.windows {
            let counterpart = self.here(window.id);
            let other = counterpart.and_then(|found| {
                return there
                    .windows
                    .iter()
                    .find(|candidate| return candidate.id == found.id);
            });
            // A pair is kept when either side belongs in the scope: hiding
            // half of a pair would read as a difference that is not one.
            let kept = scope.keeps(window) || other.is_some_and(|other| return scope.keeps(other));
            if !kept {
                continue;
            }
            lines.push(Line {
                here: Some(window.id),
                there: counterpart.map(|found| return found.id),
                desktop: window
                    .desktop
                    .or_else(|| return other.and_then(|other| return other.desktop)),
            });
        }
        for window in &there.windows {
            if self.there(window.id).is_some() || !scope.keeps(window) {
                continue;
            }
            lines.push(Line {
                here: None,
                there: Some(window.id),
                desktop: window.desktop,
            });
        }
        // A stable sort, so the order within one desktop is the order the
        // sessions themselves list their windows in.
        lines.sort_by_key(|line| return (line.desktop.is_none(), line.desktop.unwrap_or(0)));
        return lines;
    }
}

/// Pair up the windows of two sessions by the addresses they hold.
pub fn compare(here: &SessionSnapshot, there: &SessionSnapshot) -> Comparison {
    let left: Vec<&_> = here.windows.iter().collect();
    let right: Vec<&_> = there.windows.iter().collect();

    let mut comparison = Comparison {
        here: BTreeMap::new(),
        there: BTreeMap::new(),
        here_total: left.len(),
        there_total: right.len(),
    };
    for (left_index, right_index) in pair(&left, &right) {
        let sameness = overlap(left[left_index], right[right_index]);
        comparison.here.insert(
            left[left_index].id,
            Counterpart {
                id: right[right_index].id,
                sameness,
            },
        );
        comparison.there.insert(
            right[right_index].id,
            Counterpart {
                id: left[left_index].id,
                sameness,
            },
        );
    }
    return comparison;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::session_of;

    #[test]
    fn two_sessions_holding_nothing_alike_share_no_window() {
        let here = session_of(&[&["https://a.example/"], &["https://b.example/"]]);
        let there = session_of(&[&["https://c.example/"]]);

        let verdict = compare(&here, &there);

        assert_eq!(verdict.shared(), 0);
        assert_eq!(verdict.only_here(), 2);
        assert_eq!(verdict.only_there(), 1);
        assert!(!verdict.is_agreed());
    }

    #[test]
    fn a_window_is_recognised_across_two_captures_of_it() {
        let here = session_of(&[&["https://a.example/", "https://b.example/"]]);
        // The same window, with one tab opened since.
        let there = session_of(&[&[
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
        ]]);

        let verdict = compare(&here, &there);

        assert_eq!(verdict.shared(), 1);
        assert_eq!(verdict.only_here(), 0);
        assert_eq!(verdict.only_there(), 0);
        let counterpart = verdict.here(here.windows[0].id).expect("a counterpart");
        assert_eq!(counterpart.id, there.windows[0].id);
        assert!(counterpart.sameness > 0.6);
    }

    #[test]
    fn the_windows_to_take_across_are_the_ones_the_other_session_has_not() {
        let here = session_of(&[
            &["https://a.example/"],
            &["https://b.example/"],
            &["https://c.example/"],
        ]);
        let there = session_of(&[&["https://b.example/"]]);

        let verdict = compare(&here, &there);

        let missing = verdict.missing_from_there(&here);
        assert_eq!(missing, vec![here.windows[0].id, here.windows[2].id]);
    }

    #[test]
    fn a_line_holds_both_sides_of_a_pair_and_one_side_of_a_difference() {
        let here = session_of(&[&["https://a.example/"], &["https://only-here.example/"]]);
        let there = session_of(&[&["https://a.example/"], &["https://only-there.example/"]]);

        let lines = compare(&here, &there).lines(&here, &there, Scope::All);

        assert_eq!(lines.len(), 3);
        assert!(lines[0].is_shared());
        assert_eq!(lines[1].here, Some(2));
        assert_eq!(lines[1].there, None, "only the left session has it");
        assert_eq!(lines[2].here, None, "only the right session has it");
        assert_eq!(lines[2].there, Some(2));
    }

    #[test]
    fn lines_are_grouped_by_the_desktop_they_sit_on() {
        let mut here = session_of(&[
            &["https://a.example/"],
            &["https://b.example/"],
            &["https://c.example/"],
        ]);
        here.windows[0].desktop = Some(7);
        here.windows[1].desktop = Some(1);
        here.windows[2].desktop = Some(7);
        let there = session_of(&[]);

        let lines = compare(&here, &there).lines(&here, &there, Scope::All);

        let desktops: Vec<Option<u32>> = lines.iter().map(|line| return line.desktop).collect();
        assert_eq!(desktops, vec![Some(1), Some(7), Some(7)]);
        assert_eq!(
            lines[1].here,
            Some(1),
            "within a desktop the session's own order is kept"
        );
    }

    #[test]
    fn a_scope_leaves_out_the_windows_it_does_not_take_in() {
        let mut here = session_of(&[&["https://a.example/"], &["https://b.example/"]]);
        here.windows[1].enabled = false;
        let there = session_of(&[]);

        let verdict = compare(&here, &there);

        assert_eq!(verdict.lines(&here, &there, Scope::All).len(), 2);
        assert_eq!(verdict.lines(&here, &there, Scope::Enabled).len(), 1);
        let off = verdict.lines(&here, &there, Scope::Disabled);
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].here, Some(2));
    }

    #[test]
    fn a_pair_survives_a_scope_that_only_one_of_its_sides_meets() {
        let mut here = session_of(&[&["https://a.example/"]]);
        here.windows[0].enabled = false;
        let there = session_of(&[&["https://a.example/"]]);

        let lines = compare(&here, &there).lines(&here, &there, Scope::Enabled);

        assert_eq!(lines.len(), 1, "half a pair would read as a difference");
        assert!(lines[0].is_shared());
    }

    #[test]
    fn a_session_compared_with_itself_agrees_throughout() {
        let session = session_of(&[&["https://a.example/"], &["https://b.example/"]]);

        let verdict = compare(&session, &session);

        assert!(verdict.is_agreed());
        assert_eq!(verdict.shared(), 2);
    }
}
