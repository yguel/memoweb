//! The operations the interface offers, independent of any toolkit.
//!
//! Everything here is expressed against the traits in [`crate::ports`], so the
//! same code runs against X11 and Chrome in the application and against fakes
//! in the tests. The graphical layer is expected to hold a [`SessionManager`]
//! and call these methods; it must not reach for the system itself.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::matching::{self, MatchedWindow};
use crate::model::{Browser, BrowserWindow, Desktop, SessionSnapshot, WindowOrigin, WindowState};
use crate::ports::{
    BrowserLauncher, Clock, NativeWindow, NativeWindowId, PortError, Sleeper, TabSource,
    WindowManager,
};
use crate::reconcile::{self, Plan};
use crate::store::{self, StoreError};

/// Why an operation could not be carried out.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The desktop or the browser could not be reached.
    #[error(transparent)]
    Port(#[from] PortError),

    /// A snapshot file could not be read or written.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// Raised when closing windows was requested but the mandatory snapshot
    /// could not be written. Closing anyway would lose the session.
    #[error("refusing to close any window: the snapshot could not be saved ({0})")]
    SaveBeforeCloseFailed(String),

    /// The snapshot holds nothing matching the requested selection.
    #[error("nothing to restore: the selection matched no window")]
    EmptySelection,
}

/// Which part of a snapshot to reopen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreScope {
    /// Every window of the snapshot.
    Everything,
    /// Only the windows captured on these desktops.
    Desktops(BTreeSet<u32>),
    /// Only these windows, by their snapshot id.
    Windows(BTreeSet<u32>),
}

impl RestoreScope {
    /// A scope covering the given desktops.
    pub fn desktops(indices: impl IntoIterator<Item = u32>) -> Self {
        return Self::Desktops(indices.into_iter().collect());
    }

    /// A scope covering the given snapshot window ids.
    pub fn windows(ids: impl IntoIterator<Item = u32>) -> Self {
        return Self::Windows(ids.into_iter().collect());
    }

    /// Whether a window of the snapshot belongs to this scope.
    pub fn includes(&self, window: &BrowserWindow) -> bool {
        return match self {
            Self::Everything => true,
            Self::Desktops(indices) => window
                .desktop
                .is_some_and(|desktop| return indices.contains(&desktop)),
            Self::Windows(ids) => ids.contains(&window.id),
        };
    }
}

/// What happened to one window during a restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowOutcome {
    /// Opened and placed on the requested desktop.
    Placed {
        /// Desktop the window was sent to.
        desktop: u32,
    },
    /// Opened, but the new window could not be found in time, so it stayed
    /// wherever the browser put it. The tabs are open.
    OpenedNotPlaced {
        /// Why the placement could not happen.
        reason: String,
    },
    /// The browser could not be started.
    Failed {
        /// Why the launch failed.
        reason: String,
    },
}

/// Per-window record of a restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredWindow {
    /// Identifier the window had in the snapshot.
    pub window_id: u32,
    /// Title shown for the window, for the report.
    pub title: String,
    /// How many tabs were asked for.
    pub tab_count: usize,
    /// What actually happened.
    pub outcome: WindowOutcome,
}

/// Summary of a restore.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// One entry per window of the selection, in the order attempted.
    pub windows: Vec<RestoredWindow>,
    /// Whether the browser already had a window open when the restore began.
    ///
    /// It matters for reading the result: a browser that was not running
    /// reopens its own last session when it is started, so windows memoweb
    /// never asked for appear alongside the ones it did. They look exactly
    /// like a restore that ignored its selection.
    pub browser_was_running: bool,
}

impl RestoreReport {
    /// How many windows were opened and sent to their desktop.
    pub fn placed(&self) -> usize {
        return self
            .windows
            .iter()
            .filter(|w| return matches!(w.outcome, WindowOutcome::Placed { .. }))
            .count();
    }

    /// How many windows could not be opened at all.
    pub fn failed(&self) -> usize {
        return self
            .windows
            .iter()
            .filter(|w| return matches!(w.outcome, WindowOutcome::Failed { .. }))
            .count();
    }

    /// How many windows opened but stayed where the browser put them.
    pub fn opened_but_not_placed(&self) -> usize {
        return self
            .windows
            .iter()
            .filter(|w| return matches!(w.outcome, WindowOutcome::OpenedNotPlaced { .. }))
            .count();
    }
}

/// Summary of applying a session to the screen.
///
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    /// Where the snapshot of the previous state was written, when one was
    /// asked for.
    pub snapshot_path: Option<PathBuf>,
    /// What happened to the windows that had to be opened.
    pub opened: RestoreReport,
    /// Windows closed because the session does not hold them.
    pub closed: usize,
    /// Windows left exactly as they were, being already what was asked for.
    pub kept: usize,
    /// Browser windows left alone because their tabs could not be read.
    pub left_alone: usize,
    /// Windows that refused to close, with the reason.
    pub failures: Vec<(NativeWindowId, String)>,
    /// Whether memoweb had to start the browser before it could compare.
    pub started_the_browser: bool,
}

impl ApplyReport {
    /// Where the snapshot went, or why there is none.
    pub fn rescue(&self) -> String {
        return match &self.snapshot_path {
            Some(path) => format!("what was open is saved in {}", path.display()),
            None => "no snapshot was written: you asked to do without one".to_string(),
        };
    }

    /// One sentence for the interface, so both front ends say the same.
    pub fn summary(&self) -> String {
        let opened = self.opened.windows.len() - self.opened.failed();
        let mut text = format!(
            "opened {opened}, closed {}, {} already as asked",
            self.closed, self.kept
        );
        if self.left_alone > 0 {
            text.push_str(&format!(
                "; {} window(s) whose tabs could not be read were left alone",
                self.left_alone
            ));
        }
        if self.started_the_browser {
            text.push_str(
                "; the browser had to be started first, so what it reopened by itself was \
                 compared with the session like everything else",
            );
        }
        return text;
    }
}

/// Summary of a close operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseReport {
    /// Where the snapshot was written, when one was asked for.
    pub snapshot_path: Option<PathBuf>,
    /// Desktop whose windows were spared, when that is what was asked for.
    pub kept_desktop: Option<u32>,
    /// Windows asked to close.
    pub closed: usize,
    /// Windows left alone because they sit on the kept desktop.
    pub kept: usize,
    /// Windows that refused to close, with the reason.
    pub failures: Vec<(NativeWindowId, String)>,
}

impl CloseReport {
    /// Where the snapshot went, or why there is none.
    pub fn rescue(&self) -> String {
        return match &self.snapshot_path {
            Some(path) => format!("what was open is saved in {}", path.display()),
            None => "no snapshot was written: you asked to do without one".to_string(),
        };
    }

    /// One sentence for the interface, so both front ends say the same.
    pub fn summary(&self) -> String {
        return match self.kept_desktop {
            Some(desktop) => format!(
                "closed {}, kept {} on desktop {desktop}",
                self.closed, self.kept
            ),
            None => format!("closed {}, left {} open", self.closed, self.kept),
        };
    }
}

/// Progress of a long operation, for the interface to display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// A restore is about to open window `index` of `total`.
    OpeningWindow {
        /// Zero-based position in the selection.
        index: usize,
        /// Size of the selection.
        total: usize,
        /// Title of the window being opened.
        title: String,
    },
    /// A window was dealt with.
    WindowDone {
        /// Zero-based position in the selection.
        index: usize,
        /// Size of the selection.
        total: usize,
        /// What happened to this window.
        outcome: WindowOutcome,
    },
    /// Waiting for the browser to finish reopening its own last session.
    ///
    /// It can take a minute when the browser had a hundred windows, and a
    /// minute of silence looks like a program that has stopped.
    WaitingForBrowser {
        /// Browser windows counted so far.
        windows: usize,
    },
    /// Windows are being closed.
    ClosingWindow {
        /// Zero-based position among the windows being closed.
        index: usize,
        /// How many windows will be closed.
        total: usize,
    },
}

/// Does nothing; used when the caller wants no progress reporting.
pub fn ignore_progress(_: Progress) {}

/// The operations the interface drives.
///
/// Borrows its collaborators so that a graphical application can build it once
/// and keep it for the lifetime of the window.
pub struct SessionManager<'a> {
    windows: &'a dyn WindowManager,
    sources: Vec<&'a dyn TabSource>,
    launcher: &'a dyn BrowserLauncher,
    clock: &'a dyn Clock,
    sleeper: &'a dyn Sleeper,
}

impl<'a> SessionManager<'a> {
    /// Assemble a manager from its collaborators.
    pub fn new(
        windows: &'a dyn WindowManager,
        sources: Vec<&'a dyn TabSource>,
        launcher: &'a dyn BrowserLauncher,
        clock: &'a dyn Clock,
        sleeper: &'a dyn Sleeper,
    ) -> Self {
        return Self {
            windows,
            sources,
            launcher,
            clock,
            sleeper,
        };
    }

    /// Look at the current state of the desktops and the browsers.
    ///
    /// A browser whose session data cannot be read is skipped with a warning
    /// rather than failing the capture: the other browsers are still worth
    /// recording.
    pub fn capture(&self) -> Result<SessionSnapshot, ServiceError> {
        let desktops = self.windows.desktops()?;
        let native = self.windows.windows()?;

        let mut collected: Vec<MatchedWindow> = Vec::new();
        for source in &self.sources {
            let browser = source.browser();
            let session_windows = match source.read_windows() {
                Ok(windows) => windows,
                Err(error) => {
                    log::warn!("skipping {}: {error}", browser.label());
                    continue;
                }
            };
            let of_this_browser: Vec<NativeWindow> = native
                .iter()
                .filter(|window| return window.browser == Some(browser))
                .cloned()
                .collect();
            let outcome = matching::join(session_windows, &of_this_browser);
            collected.extend(outcome.windows);
        }

        // Number the windows so the interface has a stable handle on each.
        let windows = collected
            .into_iter()
            .enumerate()
            .map(|(index, matched)| {
                let mut window = matched.window;
                window.id = index as u32 + 1;
                // Kept so that the interface can act on the very window it
                // is showing. It is dropped again when the snapshot is
                // written: see `BrowserWindow::native_id`.
                window.native_id = matched.native_id;
                return window;
            })
            .collect();

        let mut snapshot = SessionSnapshot::new(self.clock.now_rfc3339(), desktops, windows);
        snapshot.hostname = hostname();
        return Ok(snapshot);
    }

    /// Capture and write the result to `directory`.
    pub fn capture_and_save(
        &self,
        directory: &Path,
    ) -> Result<(SessionSnapshot, PathBuf), ServiceError> {
        let snapshot = self.capture()?;
        let path = store::save(&snapshot, directory, &self.clock.now_file_stamp())?;
        return Ok((snapshot, path));
    }

    /// Reopen part or all of a snapshot.
    ///
    /// A window switched off in the session is never reopened, whatever the
    /// scope says: that flag is the user's way of pruning a saved session
    /// without throwing anything away, so it has the final word.
    ///
    /// Windows are opened one at a time with a pause in between: a browser
    /// asked to open a hundred windows at once drops some of them. After each
    /// launch the new window is looked for so it can be sent to its desktop;
    /// failing to find it costs the placement, never the tabs.
    pub fn restore(
        &self,
        snapshot: &SessionSnapshot,
        scope: &RestoreScope,
        config: &Config,
        mut progress: impl FnMut(Progress),
    ) -> Result<RestoreReport, ServiceError> {
        let selected: Vec<&BrowserWindow> = snapshot
            .windows
            .iter()
            .filter(|window| return window.enabled && scope.includes(window))
            .collect();

        if selected.is_empty() {
            return Err(ServiceError::EmptySelection);
        }

        let total = selected.len();
        let mut report = RestoreReport::default();

        for (index, window) in selected.into_iter().enumerate() {
            progress(Progress::OpeningWindow {
                index,
                total,
                title: window.display_title().to_string(),
            });

            // Which windows exist before the launch, to recognise the new
            // one. Taken here rather than inside, because an empty set
            // before the very first launch is also how we learn that the
            // browser was not running.
            let before = self.native_ids_of(window.browser);
            if index == 0 {
                report.browser_was_running = !before.is_empty();
            }

            let outcome = self.restore_one(window, config, &before);
            progress(Progress::WindowDone {
                index,
                total,
                outcome: outcome.clone(),
            });

            report.windows.push(RestoredWindow {
                window_id: window.id,
                title: window.display_title().to_string(),
                tab_count: window.tabs.len(),
                outcome,
            });

            // Pace the launches, but do not pay the price after the last one.
            if index + 1 < total && config.restore_delay_ms > 0 {
                self.sleeper.sleep_ms(config.restore_delay_ms);
            }
        }

        return Ok(report);
    }

    /// Open one window and try to place it.
    ///
    /// `before` is the set of windows this browser had a moment ago, which
    /// is what makes the new one recognisable.
    fn restore_one(
        &self,
        window: &BrowserWindow,
        config: &Config,
        before: &BTreeSet<NativeWindowId>,
    ) -> WindowOutcome {
        let urls = window.urls();
        if urls.is_empty() {
            return WindowOutcome::Failed {
                reason: "the window holds no address".to_string(),
            };
        }

        if let Err(error) = self.launcher.open_window(window.browser, &urls) {
            return WindowOutcome::Failed {
                reason: error.to_string(),
            };
        }

        let Some(desktop) = window.desktop.filter(|_| return config.restore_desktop) else {
            // Nothing to place: either the capture never knew the desktop, or
            // the user asked not to move windows.
            return WindowOutcome::OpenedNotPlaced {
                reason: "no desktop recorded for this window".to_string(),
            };
        };

        let Some(new_window) = self.wait_for_new_window(window.browser, before, config) else {
            return WindowOutcome::OpenedNotPlaced {
                reason: "the new window did not appear in time".to_string(),
            };
        };

        if let Err(error) = self.windows.move_to_desktop(new_window, desktop) {
            return WindowOutcome::OpenedNotPlaced {
                reason: error.to_string(),
            };
        }

        if config.restore_geometry {
            // Failures below are cosmetic: the window is already on the right
            // desktop with the right tabs, only its shape is wrong.
            if let Some(geometry) = window.geometry {
                if let Err(error) = self.windows.set_geometry(new_window, geometry) {
                    log::warn!("could not resize {new_window}: {error}");
                }
            }
            // Applied after the geometry, because leaving a maximised state is
            // what makes the resize take effect in the first place.
            if window.state != WindowState::Normal {
                if let Err(error) = self.windows.set_state(new_window, window.state) {
                    log::warn!("could not restore the state of {new_window}: {error}");
                }
            }
        }

        return WindowOutcome::Placed { desktop };
    }

    /// Poll until a window of `browser` appears that was not in `before`.
    fn wait_for_new_window(
        &self,
        browser: Browser,
        before: &BTreeSet<NativeWindowId>,
        config: &Config,
    ) -> Option<NativeWindowId> {
        /// How often to look for the new window.
        const POLL_STEP_MS: u64 = 150;

        let attempts = config.window_timeout_ms.div_ceil(POLL_STEP_MS).max(1);
        for _ in 0..attempts {
            self.sleeper.sleep_ms(POLL_STEP_MS);
            let now = self.native_ids_of(browser);
            // Take the lowest new id so that two windows appearing in the same
            // step are handled in a deterministic order.
            if let Some(found) = now.difference(before).next().copied() {
                return Some(found);
            }
        }
        return None;
    }

    /// Ids of the windows currently belonging to `browser`.
    fn native_ids_of(&self, browser: Browser) -> BTreeSet<NativeWindowId> {
        return match self.windows.windows() {
            Ok(windows) => windows
                .into_iter()
                .filter(|window| return window.browser == Some(browser))
                .map(|window| return window.id)
                .collect(),
            Err(error) => {
                log::warn!("cannot list windows: {error}");
                BTreeSet::new()
            }
        };
    }

    /// Save everything, then close every browser window except those on
    /// `keep_desktop`.
    ///
    /// The snapshot is written first and the close is abandoned if that write
    /// fails, because the snapshot is the only way back.
    pub fn close_all_except(
        &self,
        keep_desktop: u32,
        directory: &Path,
        progress: impl FnMut(Progress),
    ) -> Result<CloseReport, ServiceError> {
        let (_, snapshot_path) = self.rescue_copy(Some(directory))?;

        let native = self.windows.windows()?;
        let browser_windows: Vec<&NativeWindow> = native
            .iter()
            .filter(|window| return window.browser.is_some())
            .collect();

        let doomed: Vec<&NativeWindow> = browser_windows
            .iter()
            .copied()
            .filter(|window| return window.desktop != Some(keep_desktop))
            .collect();
        let kept = browser_windows.len() - doomed.len();

        let targets: Vec<NativeWindowId> = doomed.iter().map(|window| return window.id).collect();
        let (closed, failures) = self.close_each(&targets, progress);

        return Ok(CloseReport {
            snapshot_path,
            kept_desktop: Some(keep_desktop),
            closed,
            kept,
            failures,
        });
    }

    /// Close the windows on screen that a selection of a session stands for.
    ///
    /// The snapshot is written first, as for any close: a window asked to
    /// close is gone, and the file is the only way back. A window picked in
    /// the live view is closed by its own identifier; one read from a file is
    /// looked for by its addresses, and simply not found when it is not open.
    ///
    /// `enabled` is deliberately ignored here. Switching a window off is how
    /// the user says *not this one today*, which is a reason to close it, not
    /// a reason to spare it.
    pub fn close_windows(
        &self,
        snapshot: &SessionSnapshot,
        scope: &RestoreScope,
        rescue: Option<&Path>,
        progress: impl FnMut(Progress),
    ) -> Result<CloseReport, ServiceError> {
        let chosen: Vec<&BrowserWindow> = snapshot
            .windows
            .iter()
            .filter(|window| return scope.includes(window))
            .collect();
        if chosen.is_empty() {
            return Err(ServiceError::EmptySelection);
        }

        let (live, snapshot_path) = self.rescue_copy(rescue)?;

        let on_screen: Vec<&BrowserWindow> = live.windows.iter().collect();
        let targets = reconcile::live_ids_for(&chosen, &on_screen);
        let (closed, failures) = self.close_each(&targets, progress);

        return Ok(CloseReport {
            snapshot_path,
            kept_desktop: None,
            closed,
            kept: self.browser_windows_on_screen().saturating_sub(closed),
            failures,
        });
    }

    /// What [`Self::apply`] would do, without doing any of it.
    ///
    /// Costs one capture, which is what makes it worth showing: the counts
    /// come from the same comparison the operation itself will make.
    pub fn plan_apply(&self, wanted: &SessionSnapshot) -> Result<Plan, ServiceError> {
        if wanted.enabled_window_count() == 0 {
            return Err(ServiceError::EmptySelection);
        }
        let live = self.capture()?;
        return Ok(reconcile::plan(
            wanted,
            &live,
            self.browser_windows_on_screen(),
        ));
    }

    /// Make the screen match a session: open what is missing, close the rest.
    ///
    /// Every window the session holds and has switched on is opened unless it
    /// is open already, and every browser window the session does not hold is
    /// asked to close. A window that is already what was asked for is left
    /// strictly alone, so applying a session twice changes nothing the second
    /// time and no tab loses its history for nothing.
    ///
    /// A session with nothing switched on is refused rather than taken to
    /// mean *close everything*, which is what [`Self::close_all_except`] is
    /// for and says plainly.
    pub fn apply(
        &self,
        wanted: &SessionSnapshot,
        config: &Config,
        rescue: Option<&Path>,
        mut progress: impl FnMut(Progress),
    ) -> Result<ApplyReport, ServiceError> {
        if wanted.enabled_window_count() == 0 {
            return Err(ServiceError::EmptySelection);
        }

        // The state about to be dismantled is written first, and the whole
        // operation is abandoned if that fails.
        let (live, snapshot_path) = self.rescue_copy(rescue)?;

        // A browser that is not running has nothing on screen to compare
        // with, so a plan made now would close nothing — and then starting
        // the browser would reopen its whole last session behind our back,
        // leaving the screen exactly as it was. It is started first, with
        // one window of the session, and everything is decided once it has
        // settled. The window used to start it is part of the session, so
        // the comparison that follows keeps it rather than opening it twice.
        let mut started_the_browser = false;
        let mut starter = Vec::new();
        let live = match self.browser_windows_on_screen() {
            0 => {
                started_the_browser = true;
                starter = self.start_the_browser(wanted, config, &mut progress);
                self.capture()?
            }
            _ => live,
        };

        let plan = reconcile::plan(wanted, &live, self.browser_windows_on_screen());

        // Closing comes first. The snapshot was written a moment ago, so it
        // is the recoverable half; and opening first would briefly double the
        // number of browser windows on screen, which is exactly what makes a
        // browser drop launches.
        let (closed, failures) = self.close_each(&plan.close, &mut progress);

        let opened = match plan.open.is_empty() {
            true => RestoreReport::default(),
            false => self.restore(
                wanted,
                &RestoreScope::windows(plan.open.clone()),
                config,
                &mut progress,
            )?,
        };

        let mut opened = opened;
        // The window the browser was started with belongs in the report with
        // the others, at the front, where it was opened.
        opened.windows.splice(0..0, starter);

        return Ok(ApplyReport {
            snapshot_path,
            opened,
            closed,
            kept: plan.keep,
            left_alone: plan.unreadable,
            failures,
            started_the_browser,
        });
    }

    /// Start the browser by opening one window of the session, then wait.
    ///
    /// Returns what happened to that window, so it is reported like any
    /// other. The wait is for the browser's own session restore: it reopens
    /// everything it had before, which can be a hundred windows, and
    /// comparing with the session before that has finished would close
    /// windows the browser is in the middle of bringing back.
    fn start_the_browser(
        &self,
        wanted: &SessionSnapshot,
        config: &Config,
        progress: impl FnMut(Progress),
    ) -> Vec<RestoredWindow> {
        let Some(first) = wanted
            .windows
            .iter()
            .find(|window| return window.enabled && !window.tabs.is_empty())
        else {
            return Vec::new();
        };

        let before = self.native_ids_of(first.browser);
        let outcome = self.restore_one(first, config, &before);
        self.wait_until_the_browser_settles(first.browser, progress);

        return vec![RestoredWindow {
            window_id: first.id,
            title: first.display_title().to_string(),
            tab_count: first.tabs.len(),
            outcome,
        }];
    }

    /// Wait until the browser stops opening windows of its own accord.
    ///
    /// Stability, not a fixed delay: a browser restoring a hundred windows
    /// takes far longer than one restoring three, and waiting for the worst
    /// case every time would be unbearable.
    fn wait_until_the_browser_settles(&self, browser: Browser, mut progress: impl FnMut(Progress)) {
        /// How long between two looks.
        const STEP_MS: u64 = 1_000;
        /// Looks with no change that mean the browser has finished.
        const STEADY: usize = 3;
        /// Cap, so a browser that never settles cannot hang the operation.
        const MOST_STEPS: usize = 90;

        let mut previous = usize::MAX;
        let mut steady = 0;
        for _ in 0..MOST_STEPS {
            self.sleeper.sleep_ms(STEP_MS);
            let now = self.native_ids_of(browser).len();
            progress(Progress::WaitingForBrowser { windows: now });
            steady = match now == previous {
                true => steady + 1,
                false => 0,
            };
            if steady >= STEADY && now > 0 {
                return;
            }
            previous = now;
        }
        log::warn!("the browser was still opening windows after {MOST_STEPS} s");
    }

    /// Capture the current state, and write it when a folder was given.
    ///
    /// `rescue` is `None` when the caller has explicitly declined the copy:
    /// reopening a session over what is already a mess is a reason not to
    /// want yet another file. The capture itself still happens — it is what
    /// the comparison is made against — only the writing is skipped.
    fn rescue_copy(
        &self,
        rescue: Option<&Path>,
    ) -> Result<(SessionSnapshot, Option<PathBuf>), ServiceError> {
        let Some(directory) = rescue else {
            return Ok((self.capture()?, None));
        };
        let (snapshot, path) = self
            .capture_and_save(directory)
            .map_err(|error| return ServiceError::SaveBeforeCloseFailed(error.to_string()))?;
        return Ok((snapshot, Some(path)));
    }

    /// Ask each window to close, reporting progress and collecting refusals.
    fn close_each(
        &self,
        targets: &[NativeWindowId],
        mut progress: impl FnMut(Progress),
    ) -> (usize, Vec<(NativeWindowId, String)>) {
        let total = targets.len();
        let mut closed = 0;
        let mut failures = Vec::new();
        for (index, id) in targets.iter().enumerate() {
            progress(Progress::ClosingWindow { index, total });
            match self.windows.close_window(*id) {
                Ok(()) => closed += 1,
                // A window that vanished on its own is not a failure.
                Err(PortError::WindowGone(_)) => closed += 1,
                Err(error) => failures.push((*id, error.to_string())),
            }
        }
        return (closed, failures);
    }

    /// How many browser windows the window manager reports.
    ///
    /// An unreachable window manager counts as none, because every caller is
    /// only using this for a count it shows the user.
    pub fn browser_windows_on_screen(&self) -> usize {
        return match self.windows.windows() {
            Ok(windows) => windows
                .iter()
                .filter(|window| return window.browser.is_some())
                .count(),
            Err(error) => {
                log::warn!("cannot list windows: {error}");
                0
            }
        };
    }

    /// The desktops, for the interface to list.
    pub fn desktops(&self) -> Result<Vec<Desktop>, ServiceError> {
        return Ok(self.windows.desktops()?);
    }

    /// The desktop currently displayed.
    pub fn current_desktop(&self) -> Result<u32, ServiceError> {
        return Ok(self.windows.current_desktop()?);
    }
}

/// The machine name, recorded in a snapshot so a restore can warn when the
/// snapshot came from elsewhere. An unavailable name is not worth an error.
fn hostname() -> String {
    return std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|name| return name.trim().to_string())
        .unwrap_or_default();
}

/// Count of windows per origin, for a short capture summary in the interface.
pub fn origin_counts(snapshot: &SessionSnapshot) -> (usize, usize, usize) {
    let mut joined = 0;
    let mut session_only = 0;
    let mut wm_only = 0;
    for window in &snapshot.windows {
        match window.origin {
            WindowOrigin::Joined => joined += 1,
            WindowOrigin::SessionFileOnly => session_only += 1,
            WindowOrigin::WindowManagerOnly => wm_only += 1,
        }
    }
    return (joined, session_only, wm_only);
}
