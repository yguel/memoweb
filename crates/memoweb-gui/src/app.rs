//! The window the user interacts with.
//!
//! This module is the only place in the project that mentions egui. It holds
//! no logic of its own: every action is a [`Command`] sent to the
//! [`Worker`], and every change of state arrives as an [`Event`]. Replacing
//! the toolkit means rewriting this module and `main.rs`, and nothing else.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use memoweb_core::compare::{self, Comparison, Scope};
use memoweb_core::model::{BrowserWindow, Desktop, SessionSnapshot};
use memoweb_core::reconcile::Plan;
use memoweb_core::service::{self, Progress, RestoreScope, WindowOutcome};
use memoweb_core::store::{self, SnapshotFile};
use memoweb_core::Config;
use memoweb_linux::Locations;

use crate::clip;
use crate::picker::{Picker, PickerMode};
use crate::worker::{Command, Event, Worker};

/// Above this many windows, a restore asks for confirmation first.
const CONFIRM_RESTORE_ABOVE: usize = 8;

/// How many messages to keep in the status area.
const MAX_MESSAGES: usize = 200;

/// How many edits can be undone.
///
/// A whole session is kept per step, so this is a few megabytes at the size
/// of the author's sessions, and far more steps than anyone goes back.
const HISTORY_DEPTH: usize = 30;

/// Longest title the column is ever sized for, in characters.
///
/// A browser title can run to several hundred characters, and letting one
/// such title set the width of the list would mean sliding sideways on
/// every other row to reach the buttons.
const TITLE_LIMIT: usize = 220;

/// Which title the column is sized on, as a fraction of the list.
///
/// Sizing on the longest would leave a wide empty gap on every ordinary
/// row: on a real session the median title is 54 characters and the longest
/// 632. Sizing on the ninth decile fits nine rows in ten exactly, and the
/// rest are elided with the whole of the title on hover.
const TITLE_DECILE: f32 = 0.9;

/// Narrowest the title column is allowed to get.
const TITLE_WIDTH_MIN: f32 = 220.0;

/// Widest the title column is allowed to get.
///
/// Chosen so that a row still fits an ordinary window: wider than this and
/// the buttons on the right would only be reachable by sliding.
const TITLE_WIDTH_MAX: f32 = 900.0;

/// Width of the column holding a window's group and tags.
///
/// Reserved only when something is in it, so a session with no group and no
/// tag does not carry an empty column across every row.
const BADGE_WIDTH: f32 = 160.0;

/// Longest badge text shown, in characters; the rest is on hover.
const BADGE_LIMIT: usize = 28;

/// Where the snapshot on screen came from.
enum SnapshotSource {
    /// Nothing loaded yet.
    None,
    /// Read from the live desktop.
    Live,
    /// Loaded from a file.
    File(PathBuf),
}

impl SnapshotSource {
    fn describe(&self) -> String {
        return match self {
            Self::None => "no snapshot".to_string(),
            Self::Live => "live view".to_string(),
            Self::File(path) => format!("file {}", path.display()),
        };
    }
}

/// What the chooser is being opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickerPurpose {
    /// Choose where snapshots are written.
    SaveDirectory,
    /// Choose a snapshot to load.
    OpenSnapshot,
    /// Choose a saved session to set beside the one being edited.
    CompareWith,
}

/// A question waiting for an answer.
enum Confirm {
    /// Reopen this many windows.
    Restore {
        scope: RestoreScope,
        window_count: usize,
        tab_count: usize,
    },
    /// Close everything outside this desktop.
    Close { desktop: u32 },
    /// Make the screen match the session on show.
    Apply {
        /// What the worker worked out it would change.
        plan: Box<Plan>,
    },
    /// Close the windows that are picked.
    CloseWindows {
        /// Which windows, by their identifier in the session.
        scope: RestoreScope,
        /// How many they are, for the question.
        count: usize,
    },
    /// Delete a saved session for good.
    DeleteSession { path: PathBuf, name: String },
    /// Throw away unsaved edits and open another session instead.
    DiscardEdits {
        /// The session to open instead, or `None` to show the live desktop.
        open_instead: Option<PathBuf>,
    },
}

/// What the window list is restricted to.
#[derive(Clone, PartialEq, Eq)]
enum Focus {
    /// Only the windows of this group.
    Group(String),
    /// Only the windows carrying this tag.
    Tag(String),
}

impl Focus {
    /// The name being focused on, whichever kind it is.
    fn label(&self) -> &str {
        return match self {
            Self::Group(name) | Self::Tag(name) => name.as_str(),
        };
    }

    /// Whether a window falls inside this focus.
    fn includes(&self, window: &BrowserWindow) -> bool {
        return match self {
            Self::Group(name) => window.group.as_deref() == Some(name.as_str()),
            Self::Tag(name) => window.has_tag(name),
        };
    }
}

/// Naming a group, or adding a tag, for the windows that are picked.
struct Labelling {
    /// Whether the name is a group or a tag.
    kind: LabelKind,
    /// The text being typed.
    text: String,
    /// The windows it will be applied to, settled when the dialog opened.
    targets: Vec<u32>,
    /// Names already used in this session, offered rather than retyped.
    known: Vec<String>,
}

/// What the naming dialog was closed with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelAction {
    /// Put the windows in the group, or add the tag to them.
    Apply,
    /// Take the windows out of their group, or take the tag off them.
    Undo,
    /// Close and change nothing.
    Cancel,
}

/// Which kind of label is being asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelKind {
    /// A window belongs to one group.
    Group,
    /// A window carries any number of tags.
    Tag,
}

/// A session being copied into one of its own.
struct Copying {
    /// Whether to keep only the windows that are switched on.
    only_enabled: bool,
    /// The name for the copy; blank leaves it showing its date.
    name: String,
}

/// A session being renamed.
struct Rename {
    /// The file being renamed.
    path: PathBuf,
    /// The text being typed; blank means "show the date again".
    text: String,
}

/// What memoweb knows about a window being open on screen.
///
/// A live capture settles it either way. A session read from a file settles
/// nothing on its own: it was written weeks ago, and nothing has looked at
/// the screen since. Rather than guess, the interface offers both actions
/// and says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnScreen {
    /// Open: the window manager's identifier is in hand.
    Yes,
    /// Not open: the screen was looked at and this was not on it.
    No,
    /// Nobody has looked since this session was written.
    Unknown,
}

/// What the selection menu was asked to do.
///
/// Collected while the menu is drawn and carried out afterwards: the menu
/// borrows the interface, and every one of these needs to change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    /// Select everything the filter leaves on screen.
    All,
    /// Select nothing.
    Nothing,
    /// Switch the selection on, or off.
    Enable(bool),
    /// Switch each one the other way round.
    Toggle,
    /// Say which desktop a restore should put them on.
    MoveTo(Option<u32>),
    /// Take them out of the session.
    Remove,
    /// Name the group they belong to.
    Group,
    /// Add a tag to them.
    Tag,
    /// Reopen them on screen.
    Restore,
    /// Close the windows on screen they stand for.
    Close,
}

/// Another session set beside the one being edited.
///
/// A comparison is a reading aid, not an edit: it holds a copy of the other
/// session and changes neither side until the user takes windows across.
struct Comparing {
    /// The other session: a capture of the screen, or a file.
    other: SessionSnapshot,
    /// What to call it on screen.
    origin: String,
    /// Whether it came from the screen, and can therefore be taken again.
    from_screen: bool,
    /// Which of its windows the session being edited already holds.
    verdict: Comparison,
    /// Windows of the other session ticked to come across.
    picked: BTreeSet<u32>,
    /// Show the lines the left session has nothing on.
    missing_left: bool,
    /// Show the lines the right session has nothing on.
    missing_right: bool,
    /// Which windows the comparison takes in.
    scope: Scope,
}

/// A long operation in progress.
struct Busy {
    label: String,
    index: usize,
    total: usize,
}

/// The application state.
pub struct MemowebApp {
    worker: Worker,
    config: Config,
    locations: Locations,

    desktops: Vec<Desktop>,
    current_desktop: u32,
    browsers: Vec<String>,

    snapshot: Option<SessionSnapshot>,
    source: SnapshotSource,
    /// Saved sessions found in the save folder, favourites first.
    library: Vec<SnapshotFile>,
    /// Set when the session on screen has edits that are not written yet.
    dirty: bool,

    /// Desktops ticked in the side panel.
    selected: BTreeSet<u32>,
    /// Windows picked in the central list, for an action on several at once.
    picked: BTreeSet<u32>,
    /// The last window clicked, which anchors a shift-click range.
    anchor: Option<u32>,
    /// Restrict the list to one group or one tag.
    focus: Option<Focus>,
    /// A group or tag name being typed for the picked windows.
    labelling: Option<Labelling>,
    /// Window ids whose tabs are shown.
    expanded: HashSet<u32>,
    filter: String,
    /// Hide windows that were not matched to a window on screen.
    only_on_screen: bool,

    busy: Option<Busy>,
    messages: Vec<String>,

    picker: Picker,
    picker_purpose: PickerPurpose,
    settings_open: bool,
    confirm: Option<Confirm>,
    rename: Option<Rename>,
    /// A copy being made of the session on screen.
    copying: Option<Copying>,
    /// Another session shown beside this one, for moving windows across.
    comparing: Option<Comparing>,
    /// Windows of the session on screen that a background look found open.
    ///
    /// Meaningless until `screen_checked`: an empty set before the answer
    /// arrives would read as "none of them are open".
    open_now: BTreeSet<u32>,
    /// Whether a look at the screen has answered for the session on screen.
    screen_checked: bool,
    /// Set while a look is running, so two never pile up.
    checking_screen: bool,
    /// Desktop proposed in the "close all except" control.
    keep_desktop: u32,
    /// Previous states of the session, newest last, for undo.
    ///
    /// Whole snapshots rather than a list of commands: a session is small
    /// enough to copy, and a copy cannot disagree with what it undoes.
    history: Vec<SessionSnapshot>,
    /// States undone, to go forward again.
    future: Vec<SessionSnapshot>,
    /// Whether an operation that closes windows writes a copy first.
    ///
    /// Kept between dialogs, because someone who has just said they do not
    /// want the copy rarely wants to be asked again on the next window.
    rescue_first: bool,
    unavailable: Option<String>,
}

impl MemowebApp {
    /// Build the application and start its worker.
    pub fn new(context: &egui::Context) -> Self {
        let locations = Locations::discover();
        let config = Config::load(
            &locations.config_file,
            locations.default_save_directory.clone(),
        )
        .map(Config::sanitised)
        .unwrap_or_else(|error| {
            log::warn!("falling back to default settings: {error}");
            return Config::with_save_directory(locations.default_save_directory.clone());
        });

        let worker = Worker::start(context.clone());
        // Ask for a first look at the desktop, and for the saved sessions.
        worker.send(Command::Capture);
        worker.send(Command::RefreshLibrary(config.save_directory.clone()));

        return Self {
            worker,
            config,
            locations,
            desktops: Vec::new(),
            current_desktop: 0,
            browsers: Vec::new(),
            snapshot: None,
            source: SnapshotSource::None,
            library: Vec::new(),
            dirty: false,
            selected: BTreeSet::new(),
            picked: BTreeSet::new(),
            anchor: None,
            focus: None,
            labelling: None,
            expanded: HashSet::new(),
            filter: String::new(),
            only_on_screen: false,
            busy: Some(Busy {
                label: "Looking at the desktop".to_string(),
                index: 0,
                total: 0,
            }),
            messages: Vec::new(),
            picker: Picker::default(),
            picker_purpose: PickerPurpose::SaveDirectory,
            settings_open: false,
            confirm: None,
            rename: None,
            copying: None,
            comparing: None,
            open_now: BTreeSet::new(),
            screen_checked: false,
            checking_screen: false,
            keep_desktop: 0,
            rescue_first: true,
            history: Vec::new(),
            future: Vec::new(),
            unavailable: None,
        };
    }

    /// Add a line to the status area.
    fn say(&mut self, message: impl Into<String>) {
        self.messages.push(message.into());
        if self.messages.len() > MAX_MESSAGES {
            self.messages.remove(0);
        }
    }

    /// Take in everything the worker reported.
    fn handle_events(&mut self) {
        for event in self.worker.drain() {
            match event {
                Event::Ready {
                    desktops,
                    current,
                    browsers,
                } => {
                    self.desktops = desktops;
                    self.current_desktop = current;
                    self.keep_desktop = current;
                    self.browsers = browsers;
                }
                Event::Unavailable(reason) => {
                    self.busy = None;
                    self.unavailable = Some(reason.clone());
                    self.say(format!("the desktop is not reachable: {reason}"));
                }
                Event::Captured(snapshot) => {
                    self.busy = None;
                    self.say(format!(
                        "found {} window(s) and {} tab(s)",
                        snapshot.window_count(),
                        snapshot.tab_count()
                    ));
                    // A capture asked for before a session was opened must
                    // not land on top of it: the first capture of all is
                    // still running while the library is already listed.
                    if matches!(self.source, SnapshotSource::File(_)) {
                        self.say(
                            "keeping the saved session on screen; use Refresh for the live view",
                        );
                    } else {
                        self.adopt(*snapshot, SnapshotSource::Live);
                    }
                }
                Event::Saved { path, snapshot } => {
                    self.busy = None;
                    self.say(format!("saved to {}", path.display()));
                    self.adopt(*snapshot, SnapshotSource::File(path));
                    self.refresh_library();
                }
                Event::Progress(progress) => self.note_progress(progress),
                Event::Restored(report) => {
                    self.busy = None;
                    self.say(format!(
                        "restore finished: {} placed, {} opened without placement, {} failed",
                        report.placed(),
                        report.opened_but_not_placed(),
                        report.failed()
                    ));
                    for window in &report.windows {
                        if let WindowOutcome::Failed { reason } = &window.outcome {
                            self.say(format!("  failed: {} ({reason})", window.title));
                        }
                    }
                    if !report.browser_was_running {
                        self.say(
                            "  note: the browser was not running. Starting it reopens its own \
                             last session as well, so windows memoweb did not ask for may have \
                             appeared alongside these.",
                        );
                    }
                    // The screen has changed, so what the rows say about it
                    // has to be worked out again.
                    self.check_screen();
                }
                Event::Closed(report) => {
                    self.busy = None;
                    self.say(format!("{}; {}", report.rescue(), report.summary()));
                    for (window, reason) in &report.failures {
                        self.say(format!("  could not close {window}: {reason}"));
                    }
                    self.refresh_library();
                    self.check_screen();
                    self.look_again();
                }
                Event::ApplyPlanned(plan) => {
                    self.busy = None;
                    if plan.is_empty() {
                        self.say("the screen already matches this session");
                    } else {
                        self.confirm = Some(Confirm::Apply { plan });
                    }
                }
                Event::Applied(report) => {
                    self.busy = None;
                    self.say(format!("{}; {}", report.rescue(), report.summary()));
                    for window in &report.opened.windows {
                        if let WindowOutcome::Failed { reason } = &window.outcome {
                            self.say(format!("  could not open {}: {reason}", window.title));
                        }
                    }
                    for (window, reason) in &report.failures {
                        self.say(format!("  could not close {window}: {reason}"));
                    }
                    self.refresh_library();
                    self.check_screen();
                    self.look_again();
                }
                Event::Library(entries) => self.library = entries,
                Event::LibraryChanged(message) => {
                    self.say(message);
                    self.refresh_library();
                }
                Event::EditsSaved(path) => {
                    self.dirty = false;
                    self.say(format!("changes written to {}", path.display()));
                    self.refresh_library();
                }
                Event::ScreenChecked(seen) => self.adopt_screen(&seen),
                Event::CapturedToCompare(snapshot) => {
                    self.busy = None;
                    let origin = format!(
                        "what is on screen now \u{2014} {} window(s), {} tab(s)",
                        snapshot.window_count(),
                        snapshot.tab_count()
                    );
                    self.start_comparison(*snapshot, origin, true);
                }
                Event::Merged { snapshot, added } => {
                    self.busy = None;
                    self.say(format!("added {added} window(s) from the desktop"));
                    let source = match &self.source {
                        SnapshotSource::File(path) => SnapshotSource::File(path.clone()),
                        _ => SnapshotSource::Live,
                    };
                    self.adopt(*snapshot, source);
                    // The merge lives only in memory until it is written.
                    self.dirty = true;
                }
                Event::Failed(reason) => {
                    self.busy = None;
                    self.say(format!("failed: {reason}"));
                }
            }
        }
    }

    /// Ask the worker to list the saved sessions again.
    fn refresh_library(&self) {
        self.worker
            .send(Command::RefreshLibrary(self.config.save_directory.clone()));
    }

    /// The file the session on screen came from, when it came from one.
    fn editing_path(&self) -> Option<PathBuf> {
        return match &self.source {
            SnapshotSource::File(path) => Some(path.clone()),
            _ => None,
        };
    }

    /// Keep the session on screen in step when its name or star changes.
    ///
    /// The file is the authority for both, but the session on screen holds a
    /// copy, and that copy is what its heading shows.
    fn adopt_metadata(&mut self, path: &PathBuf, name: &Option<String>, favourite: bool) {
        if self.editing_path().as_ref() != Some(path) {
            return;
        }
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.name = name.clone();
            snapshot.favourite = favourite;
        }
    }

    /// Write the session on screen back over its own file.
    fn save_edits(&mut self) {
        let (Some(path), Some(snapshot)) = (self.editing_path(), self.snapshot.clone()) else {
            self.say("there is nothing to write: open a saved session first");
            return;
        };
        self.worker.send(Command::SaveEdits {
            snapshot: Box::new(snapshot),
            path,
        });
    }

    /// Apply a click on a window row, following the usual list conventions.
    ///
    /// A plain click picks that window alone, shift extends from the last
    /// one clicked, and control adds or removes the one clicked without
    /// disturbing the rest. `order` is the list as it is on screen, which is
    /// what a range has to follow.
    fn click_window(&mut self, id: u32, modifiers: egui::Modifiers, order: &[u32]) {
        let toggle = modifiers.ctrl || modifiers.command;
        if modifiers.shift {
            let anchor = self.anchor.unwrap_or(id);
            let (Some(from), Some(to)) = (
                order.iter().position(|each| return *each == anchor),
                order.iter().position(|each| return *each == id),
            ) else {
                self.picked.insert(id);
                self.anchor = Some(id);
                return;
            };
            let range = match from <= to {
                true => &order[from..=to],
                false => &order[to..=from],
            };
            // Shift replaces the picking, as a file list does; the anchor
            // stays put so the range can be stretched again.
            self.picked = range.iter().copied().collect();
            return;
        }
        if toggle {
            if !self.picked.remove(&id) {
                self.picked.insert(id);
            }
            self.anchor = Some(id);
            return;
        }
        // A plain click on the only picked window unpicks it, so a selection
        // can be undone the same way it was made.
        let was_alone = self.picked.len() == 1 && self.picked.contains(&id);
        self.picked.clear();
        if !was_alone {
            self.picked.insert(id);
        }
        self.anchor = Some(id);
    }

    /// Look at the desktop again after something changed it.
    ///
    /// Only when the live view is what is on screen: a capture is refused
    /// while a saved session is open, so asking for one there would say so
    /// in the message area for no reason.
    fn look_again(&mut self) {
        if matches!(self.source, SnapshotSource::File(_)) {
            return;
        }
        self.worker.send(Command::Capture);
        self.busy = Some(Busy {
            label: "Refreshing".to_string(),
            index: 0,
            total: 0,
        });
    }

    /// Show the live desktop again, asking first when edits would be lost.
    fn ask_for_capture(&mut self) {
        if self.dirty {
            self.confirm = Some(Confirm::DiscardEdits { open_instead: None });
            return;
        }
        self.request_capture();
    }

    /// Look at the desktop again and show what is open now.
    fn request_capture(&mut self) {
        // Dropping the source first, so the capture is allowed to land:
        // a session on screen is otherwise left alone on purpose.
        self.source = SnapshotSource::None;
        self.busy = Some(Busy {
            label: "Looking at the desktop".to_string(),
            index: 0,
            total: 0,
        });
        self.worker.send(Command::Capture);
    }

    /// Forget the picking, after an action or when the list changes under it.
    fn unpick(&mut self) {
        self.picked.clear();
        self.anchor = None;
    }

    /// Run `edit` on the session being edited and note that it is unsaved.
    ///
    /// Everything that changes a session goes through here, so no caller can
    /// forget the unsaved marker, and an edit that changes nothing does not
    /// raise it.
    /// The keyboard shortcuts, read before anything is drawn.
    ///
    /// `consume_key` takes the stroke away, so a text field being typed in
    /// never sees it twice.
    fn handle_keys(&mut self, context: &egui::Context) {
        let undo = context.input_mut(|input| {
            return input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
        });
        let redo = context.input_mut(|input| {
            return input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
        });
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
    }

    /// Keep `state` to go back to, dropping the oldest when there are many.
    fn remember(&mut self, state: SessionSnapshot) {
        self.history.push(state);
        if self.history.len() > HISTORY_DEPTH {
            self.history.remove(0);
        }
        // A new edit is a new branch: what was undone cannot be redone on
        // top of it without describing a session that never existed.
        self.future.clear();
    }

    /// Go back one edit.
    fn undo(&mut self) {
        let Some(previous) = self.history.pop() else {
            self.say("nothing to undo");
            return;
        };
        let restored = previous.display_name();
        if let Some(current) = self.snapshot.replace(previous) {
            self.future.push(current);
        }
        self.after_history(format!("undone; back to {restored} as it was"));
    }

    /// Go forward again, after an undo.
    fn redo(&mut self) {
        let Some(next) = self.future.pop() else {
            self.say("nothing to redo");
            return;
        };
        if let Some(current) = self.snapshot.replace(next) {
            self.history.push(current);
        }
        self.after_history("redone".to_string());
    }

    /// Tidy up after stepping through the history.
    ///
    /// The session on screen is not the file any more, whichever direction
    /// it moved in, and a window that came back or went away must not leave
    /// a selection pointing at nothing.
    fn after_history(&mut self, message: String) {
        self.dirty = true;
        if let Some(snapshot) = &self.snapshot {
            let present: BTreeSet<u32> = snapshot.windows.iter().map(|w| return w.id).collect();
            self.picked.retain(|id| return present.contains(id));
            self.expanded.retain(|id| return present.contains(id));
            self.anchor = self.anchor.filter(|id| return present.contains(id));
        }
        self.say(message);
    }

    fn edit_session(&mut self, edit: impl FnOnce(&mut SessionSnapshot) -> usize) -> usize {
        let Some(snapshot) = &mut self.snapshot else {
            return 0;
        };
        // Kept before the edit and thrown away when nothing came of it, so
        // undo never has to step over an edit that changed nothing.
        let before = snapshot.clone();
        let changed = edit(snapshot);
        if changed > 0 {
            self.remember(before);
            self.dirty = true;
        }
        return changed;
    }

    /// Open a saved session, asking first when edits would be lost.
    fn open_session(&mut self, path: PathBuf) {
        if self.dirty {
            self.confirm = Some(Confirm::DiscardEdits {
                open_instead: Some(path),
            });
            return;
        }
        self.load_snapshot(path);
    }

    /// Replace the snapshot on screen.
    fn adopt(&mut self, snapshot: SessionSnapshot, source: SnapshotSource) {
        // Keep ticked only the desktops the new snapshot still has.
        let present: BTreeSet<u32> = snapshot.occupied_desktops().into_iter().collect();
        self.selected
            .retain(|desktop| return present.contains(desktop));
        // Identifiers are only unique within one snapshot, so a picking
        // made against the old one would land on the wrong windows.
        self.picked.clear();
        self.anchor = None;
        self.focus = None;
        self.snapshot = Some(snapshot);
        self.source = source;
        self.dirty = false;
        // A comparison names windows by their number in the session it was
        // made against, so it means nothing once that session is replaced.
        self.comparing = None;
        // Nor does what the last look at the screen found.
        self.open_now.clear();
        self.screen_checked = false;
        self.check_screen();
    }

    /// Update the progress shown while something long is running.
    fn note_progress(&mut self, progress: Progress) {
        self.busy = Some(match progress {
            Progress::OpeningWindow {
                index,
                total,
                title,
            } => Busy {
                label: format!("Opening {title}"),
                index,
                total,
            },
            Progress::WindowDone { index, total, .. } => Busy {
                label: "Opening windows".to_string(),
                index: index + 1,
                total,
            },
            Progress::WaitingForBrowser { windows } => Busy {
                label: format!("Waiting for the browser ({windows} window(s) so far)"),
                index: 0,
                total: 0,
            },
            Progress::ClosingWindow { index, total } => Busy {
                label: "Closing windows".to_string(),
                index,
                total,
            },
        });
    }

    /// Whether a long operation is running, during which actions are disabled.
    fn is_busy(&self) -> bool {
        return self.busy.is_some();
    }

    /// Windows of the snapshot that pass the filter.
    fn visible_windows(&self) -> Vec<&BrowserWindow> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let needle = self.filter.trim().to_lowercase();
        return snapshot
            .windows
            .iter()
            .filter(|window| {
                if self.only_on_screen && window.origin != memoweb_core::WindowOrigin::Joined {
                    return false;
                }
                if let Some(focus) = &self.focus {
                    if !focus.includes(window) {
                        return false;
                    }
                }
                if needle.is_empty() {
                    return true;
                }
                return window.tabs.iter().any(|tab| {
                    return tab.url.to_lowercase().contains(&needle)
                        || tab.title.to_lowercase().contains(&needle);
                });
            })
            .collect();
    }

    /// Ask the worker to save into the configured directory.
    fn request_save(&mut self) {
        let directory = self.config.save_directory.clone();
        self.say(format!("saving into {}", directory.display()));
        self.busy = Some(Busy {
            label: "Saving".to_string(),
            index: 0,
            total: 0,
        });
        self.worker.send(Command::CaptureAndSave(directory));
    }

    /// Start a restore, asking first when it would open many windows.
    fn request_restore(&mut self, scope: RestoreScope) {
        let Some(snapshot) = &self.snapshot else {
            self.say("nothing to restore: load a snapshot first");
            return;
        };
        // The same two conditions the restore itself applies, so the count
        // shown is the count opened: a window switched off is not reopened,
        // whatever the scope says.
        let chosen: Vec<&BrowserWindow> = snapshot
            .windows
            .iter()
            .filter(|window| return window.enabled && scope.includes(window))
            .collect();
        if chosen.is_empty() {
            self.say("nothing to restore: no window of the selection is switched on");
            return;
        }
        let window_count = chosen.len();
        let tab_count = chosen.iter().map(|window| return window.tabs.len()).sum();

        if window_count > CONFIRM_RESTORE_ABOVE {
            self.confirm = Some(Confirm::Restore {
                scope,
                window_count,
                tab_count,
            });
            return;
        }
        self.start_restore(scope, window_count);
    }

    /// Ask the worker what applying the session on screen would change.
    ///
    /// The question is answered by an [`Event::ApplyPlanned`], which is what
    /// puts the confirmation on screen: the counts in it come from a real
    /// comparison with the desktop, not from the session alone.
    fn request_apply(&mut self) {
        let Some(snapshot) = self.snapshot.clone() else {
            self.say("nothing to apply: open a saved session first");
            return;
        };
        self.busy = Some(Busy {
            label: "Comparing with the screen".to_string(),
            index: 0,
            total: 0,
        });
        self.worker.send(Command::PlanApply {
            snapshot: Box::new(snapshot),
        });
    }

    /// Send the restore command.
    fn start_restore(&mut self, scope: RestoreScope, window_count: usize) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let estimate = window_count as u64 * self.config.restore_delay_ms / 1000;
        self.say(format!(
            "reopening {window_count} window(s) ({}); expect about {estimate} s",
            describe_scope(&scope)
        ));
        self.busy = Some(Busy {
            label: "Opening windows".to_string(),
            index: 0,
            total: window_count,
        });
        self.worker.send(Command::Restore {
            snapshot: Box::new(snapshot),
            scope,
            config: Box::new(self.config.clone()),
        });
    }

    /// Load a snapshot from a file.
    fn load_snapshot(&mut self, path: PathBuf) {
        match store::load(&path) {
            Ok(snapshot) => {
                self.say(format!(
                    "opened \u{201c}{}\u{201d}: {} window(s), {} switched on",
                    snapshot.display_name(),
                    snapshot.window_count(),
                    snapshot.enabled_window_count()
                ));
                self.adopt(snapshot, SnapshotSource::File(path));
            }
            Err(error) => self.say(format!("cannot open {}: {error}", path.display())),
        }
    }

    /// Whether a window of the session on screen is open in the browser.
    fn on_screen(&self, window: &BrowserWindow) -> OnScreen {
        if window.native_id.is_some() {
            return OnScreen::Yes;
        }
        // A live capture lists every window it found, so one without an
        // identifier is one the window manager has not got.
        if matches!(self.source, SnapshotSource::Live) {
            return OnScreen::No;
        }
        if !self.screen_checked {
            return OnScreen::Unknown;
        }
        return match self.open_now.contains(&window.id) {
            true => OnScreen::Yes,
            false => OnScreen::No,
        };
    }

    /// Ask, in the background, which windows of this session are open.
    ///
    /// Deliberately not a busy operation: no spinner, no disabled buttons,
    /// nothing waited on. The rows are drawn at once with both actions and
    /// settle to one when the answer lands.
    fn check_screen(&mut self) {
        let worth_asking = self.snapshot.is_some()
            && self.editing_path().is_some()
            && self.unavailable.is_none()
            && !self.checking_screen;
        if !worth_asking {
            return;
        }
        self.checking_screen = true;
        self.worker.send(Command::CheckScreen);
    }

    /// Take in what a look at the screen found.
    fn adopt_screen(&mut self, seen: &SessionSnapshot) {
        self.checking_screen = false;
        let Some(mine) = &self.snapshot else {
            return;
        };
        let verdict = compare::compare(seen, mine);
        self.open_now = mine
            .windows
            .iter()
            .filter(|window| return verdict.there(window.id).is_some())
            .map(|window| return window.id)
            .collect();
        self.screen_checked = true;
    }

    /// Set another session beside the one being edited.
    fn start_comparison(&mut self, other: SessionSnapshot, origin: String, from_screen: bool) {
        let Some(mine) = &self.snapshot else {
            self.say("open a session before comparing one with it");
            return;
        };
        let verdict = compare::compare(&other, mine);
        self.say(format!(
            "compared with {origin}: {} window(s) in common, {} only there, {} only here",
            verdict.shared(),
            verdict.only_here(),
            verdict.only_there()
        ));
        self.comparing = Some(Comparing {
            other,
            origin,
            from_screen,
            verdict,
            picked: BTreeSet::new(),
            missing_left: false,
            missing_right: false,
            scope: Scope::All,
        });
    }

    /// Set a saved session beside the one being edited.
    fn compare_with_file(&mut self, path: PathBuf) {
        match store::load(&path) {
            Ok(other) => {
                let origin = other.display_name();
                self.start_comparison(other, origin, false);
            }
            Err(error) => self.say(format!("cannot open {}: {error}", path.display())),
        }
    }

    /// Ask the desktop for a capture to set beside the session being edited.
    fn compare_with_screen(&mut self) {
        self.busy = Some(Busy {
            label: "Looking at the desktop".to_string(),
            index: 0,
            total: 0,
        });
        self.worker.send(Command::CaptureToCompare);
    }

    /// Work the comparison out again, after the session being edited changed.
    fn recompare(&mut self) {
        let (Some(comparing), Some(mine)) = (&mut self.comparing, &self.snapshot) else {
            return;
        };
        comparing.verdict = compare::compare(&comparing.other, mine);
    }

    /// Copy the ticked windows of the other session into the one being edited.
    fn take_from_comparison(&mut self) {
        let Some(comparing) = &self.comparing else {
            return;
        };
        let ids: Vec<u32> = comparing.picked.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let other = comparing.other.clone();
        let taken = self.edit_session(|session| return session.take_windows(&other, &ids));
        if taken == 0 {
            return;
        }
        if let Some(comparing) = &mut self.comparing {
            comparing.picked.clear();
        }
        self.recompare();
        // The windows that came across are new numbers the last look at the
        // screen knows nothing about.
        self.check_screen();
        self.say(format!(
            "took {taken} window(s) across; they are switched on and not written yet"
        ));
    }

    /// Write the settings to disk.
    fn save_config(&mut self) {
        let path = self.locations.config_file.clone();
        match self.config.clone().sanitised().save(&path) {
            Ok(()) => self.say(format!("settings saved to {}", path.display())),
            Err(error) => self.say(format!("cannot save settings: {error}")),
        }
    }
}

impl eframe::App for MemowebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_events();
        self.handle_keys(ui.ctx());

        self.draw_toolbar(ui);
        self.draw_desktops(ui);
        self.draw_status(ui);
        // A comparison takes the middle of the window: two sessions read
        // side by side need the room, and the list is one click away.
        match self.comparing.is_some() {
            true => self.draw_comparison(ui),
            false => self.draw_windows(ui),
        }

        // Dialogs float above the panels, so they are placed on the context
        // rather than inside the panel layout.
        let context = ui.ctx().clone();
        if let Some(chosen) = self.picker.show(&context) {
            match self.picker_purpose {
                PickerPurpose::SaveDirectory => {
                    self.config.save_directory = chosen.clone();
                    self.say(format!("snapshots will go to {}", chosen.display()));
                    self.save_config();
                }
                PickerPurpose::OpenSnapshot => self.load_snapshot(chosen),
                PickerPurpose::CompareWith => self.compare_with_file(chosen),
            }
        }
        self.draw_settings(&context);
        self.draw_labelling(&context);
        self.draw_rename(&context);
        self.draw_copy(&context);
        self.draw_confirm(&context);
    }
}

impl MemowebApp {
    /// The row of buttons at the top.
    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("memoweb");
                ui.separator();

                let enabled = !self.is_busy() && self.unavailable.is_none();
                if ui
                    .add_enabled(enabled, egui::Button::new("🔄 Refresh"))
                    .on_hover_text("Look at the desktops and the browsers again")
                    .clicked()
                {
                    self.ask_for_capture();
                }

                if ui
                    .add_enabled(enabled, egui::Button::new("💾 Save snapshot"))
                    .on_hover_text("Capture the current state into a dated file")
                    .clicked()
                {
                    self.request_save();
                }

                if ui
                    .add_enabled(!self.is_busy(), egui::Button::new("📂 Open snapshot"))
                    .clicked()
                {
                    self.picker_purpose = PickerPurpose::OpenSnapshot;
                    let start = self.config.save_directory.clone();
                    self.picker.open_at(PickerMode::SnapshotFile, &start);
                }

                if ui.button("⚙ Settings").clicked() {
                    self.settings_open = true;
                }

                ui.separator();
                ui.label("Filter");
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("address or title")
                        .desired_width(200.0),
                );
                ui.checkbox(&mut self.only_on_screen, "On screen only")
                    .on_hover_text("Hide windows that could not be matched to a window on screen");
            });

            self.draw_editing_row(ui);

            if let Some(busy) = &self.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    if busy.total > 0 {
                        let fraction = busy.index as f32 / busy.total as f32;
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(280.0)
                                .text(format!("{}/{}", busy.index, busy.total)),
                        );
                    }
                    ui.label(&busy.label);
                });
            }
            ui.add_space(2.0);
        });
    }

    /// The second toolbar row, shown only while a saved session is open.
    fn draw_editing_row(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.editing_path() else {
            return;
        };
        let name = self
            .library
            .iter()
            .find(|entry| return entry.path == path)
            .map(|entry| return entry.display_name().to_string())
            .or_else(|| {
                return self
                    .snapshot
                    .as_ref()
                    .map(|snapshot| return snapshot.display_name().to_string());
            })
            .unwrap_or_default();

        let mut merge = false;
        let mut save = false;
        let mut rename = false;
        let mut undo = false;
        let mut redo = false;
        let mut copy = false;
        let mut compare_live = false;
        let mut compare_file = false;
        let mut look_at_screen = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Editing");
            ui.strong(&name);
            if ui.small_button("✎").on_hover_text("Rename").clicked() {
                rename = true;
            }
            if self.dirty {
                ui.colored_label(ui.visuals().warn_fg_color, "• unsaved");
            }
            // Said quietly, never as a spinner: the look runs in the
            // background and nothing waits for it.
            if self.checking_screen {
                ui.weak("· reading the screen…")
                    .on_hover_text("Working out which of these windows are open");
            } else if self.screen_checked
                && ui
                    .small_button("👁")
                    .on_hover_text(format!(
                        "{} of these windows are open. Read the screen again.",
                        self.open_now.len()
                    ))
                    .clicked()
            {
                look_at_screen = true;
            }
            ui.separator();

            let live = !self.is_busy() && self.unavailable.is_none();
            if ui
                .add_enabled(live, egui::Button::new("➕ Add current windows"))
                .on_hover_text("Capture what is open now and append it to this session")
                .clicked()
            {
                merge = true;
            }
            if ui
                .add_enabled(self.dirty, egui::Button::new("💾 Save changes"))
                .on_hover_text("Write the session back over its own file")
                .clicked()
            {
                save = true;
            }
            ui.menu_button("⚖ Compare…", |ui| {
                if ui
                    .add_enabled(live, egui::Button::new("…with what is on screen now"))
                    .clicked()
                {
                    compare_live = true;
                    ui.close();
                }
                if ui.button("…with a saved session…").clicked() {
                    compare_file = true;
                    ui.close();
                }
            })
            .response
            .on_hover_text(
                "Set another session beside this one and move windows from it into this one",
            );

            if ui
                .add_enabled(true, egui::Button::new("⧉ Copy…"))
                .on_hover_text(
                    "Keep a second session with these windows, or only the ones \
                               switched on, leaving this one as it is",
                )
                .clicked()
            {
                copy = true;
            }

            ui.separator();
            if ui
                .add_enabled(!self.history.is_empty(), egui::Button::new("↶"))
                .on_hover_text("Undo the last change (Ctrl-Z)")
                .clicked()
            {
                undo = true;
            }
            if ui
                .add_enabled(!self.future.is_empty(), egui::Button::new("↷"))
                .on_hover_text("Do it again (Ctrl-Shift-Z)")
                .clicked()
            {
                redo = true;
            }
        });

        if rename {
            let text = self
                .library
                .iter()
                .find(|entry| return entry.path == path)
                .and_then(|entry| return entry.name.clone())
                .unwrap_or_default();
            self.rename = Some(Rename { path, text });
        }
        if merge {
            if let Some(snapshot) = self.snapshot.clone() {
                self.busy = Some(Busy {
                    label: "Looking at the desktop".to_string(),
                    index: 0,
                    total: 0,
                });
                self.worker.send(Command::MergeCurrent {
                    snapshot: Box::new(snapshot),
                });
            }
        }
        if save {
            self.save_edits();
        }
        if look_at_screen {
            self.screen_checked = false;
            self.check_screen();
        }
        if compare_live {
            self.compare_with_screen();
        }
        if compare_file {
            self.picker_purpose = PickerPurpose::CompareWith;
            let start = self.config.save_directory.clone();
            self.picker.open_at(PickerMode::SnapshotFile, &start);
        }
        if copy {
            self.copying = Some(Copying {
                only_enabled: true,
                name: String::new(),
            });
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
    }

    /// The list of saved sessions, with their names and favourite marks.
    fn draw_sessions_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Sessions");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("⟳")
                    .on_hover_text("List the save folder again")
                    .clicked()
                {
                    self.refresh_library();
                }
            });
        });

        if self.library.is_empty() {
            ui.weak("No session saved yet.");
            return;
        }

        // Decisions are collected and applied after the loop, because the
        // list being drawn is borrowed from the state they would change.
        let mut open: Option<PathBuf> = None;
        let mut rename: Option<Rename> = None;
        let mut star: Option<(PathBuf, Option<String>, bool)> = None;
        let mut remove: Option<(PathBuf, String)> = None;
        let current = self.editing_path();

        egui::ScrollArea::vertical()
            .id_salt("session-list")
            .max_height(190.0)
            .show(ui, |ui| {
                for entry in &self.library {
                    ui.horizontal(|ui| {
                        let mark = if entry.favourite { "★" } else { "☆" };
                        if ui
                            .small_button(mark)
                            .on_hover_text("Keep this session at hand")
                            .clicked()
                        {
                            star = Some((entry.path.clone(), entry.name.clone(), !entry.favourite));
                        }

                        // The two buttons are laid out first so they reserve
                        // their width; the name then takes what is left and
                        // is elided rather than pushing them off the panel.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                                remove = Some((entry.path.clone(), entry.display_name()));
                            }
                            if ui.small_button("✎").on_hover_text("Rename").clicked() {
                                rename = Some(Rename {
                                    path: entry.path.clone(),
                                    text: entry.name.clone().unwrap_or_default(),
                                });
                            }

                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let is_open = current.as_deref() == Some(entry.path.as_path());
                                    // The ratio is worth the room only when
                                    // some windows are switched off.
                                    let label =
                                        match entry.enabled_window_count == entry.window_count {
                                            true => truncate(&entry.display_name(), 26),
                                            false => format!(
                                                "{} ({}/{})",
                                                truncate(&entry.display_name(), 18),
                                                entry.enabled_window_count,
                                                entry.window_count
                                            ),
                                        };
                                    let response =
                                        ui.selectable_label(is_open, label).on_hover_text(format!(
                                            "{}\n{} window(s), {} tab(s)\ncaptured {}",
                                            entry.file_name(),
                                            entry.window_count,
                                            entry.tab_count,
                                            entry.captured_at
                                        ));
                                    clip::menu(&response, |copying| {
                                        copying.offer("the name", || {
                                            return entry.display_name();
                                        });
                                        copying.offer("the file path", || {
                                            return entry.path.display().to_string();
                                        });
                                    });
                                    if response.clicked() {
                                        open = Some(entry.path.clone());
                                    }
                                },
                            );
                        });
                    });
                }
            });

        if let Some(path) = open {
            self.open_session(path);
        }
        if let Some(dialog) = rename {
            self.rename = Some(dialog);
        }
        if let Some((path, name, favourite)) = star {
            self.adopt_metadata(&path, &name, favourite);
            self.worker.send(Command::UpdateMetadata {
                path,
                name,
                favourite,
            });
        }
        if let Some((path, name)) = remove {
            self.confirm = Some(Confirm::DeleteSession { path, name });
        }
    }

    /// The dialog for grouping or tagging the picked windows.
    fn draw_labelling(&mut self, context: &egui::Context) {
        let Some(dialog) = &mut self.labelling else {
            return;
        };

        let (title, hint, apply, undo) = match dialog.kind {
            LabelKind::Group => (
                "Group these windows",
                "A window belongs to one group at a time: naming a group it is \
                 already in moves it.",
                "Put in this group",
                "Take out of any group",
            ),
            LabelKind::Tag => (
                "Tag these windows",
                "A window carries as many tags as you like, so tags can cut \
                 across the groups.",
                "Add this tag",
                "Remove this tag",
            ),
        };

        let count = dialog.targets.len();
        let mut action: Option<LabelAction> = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(460.0)
            .show(context, |ui| {
                ui.label(format!("{count} window(s) picked."));
                ui.weak(hint);
                ui.add_space(6.0);

                let response = ui.add(
                    egui::TextEdit::singleline(&mut dialog.text)
                        .hint_text("Reading, Teaching, today, …")
                        .desired_width(f32::INFINITY),
                );
                response.request_focus();
                if response.lost_focus() && ui.input(|i| return i.key_pressed(egui::Key::Enter)) {
                    action = Some(LabelAction::Apply);
                }

                if !dialog.known.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Already used:");
                        for name in &dialog.known {
                            if ui.small_button(name).clicked() {
                                dialog.text = name.clone();
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let named = !dialog.text.trim().is_empty();
                    if ui.add_enabled(named, egui::Button::new(apply)).clicked() {
                        action = Some(LabelAction::Apply);
                    }
                    let can_undo = match dialog.kind {
                        LabelKind::Group => true,
                        LabelKind::Tag => named,
                    };
                    if ui.add_enabled(can_undo, egui::Button::new(undo)).clicked() {
                        action = Some(LabelAction::Undo);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(LabelAction::Cancel);
                    }
                });
            });

        let Some(action) = action else {
            return;
        };
        let Some(dialog) = self.labelling.take() else {
            return;
        };
        if action == LabelAction::Cancel {
            return;
        }

        let name = dialog.text.trim().to_string();
        let targets = dialog.targets;
        let changed = match (dialog.kind, action) {
            (LabelKind::Group, LabelAction::Apply) => self.edit_session(|snapshot| {
                return snapshot.set_group(&targets, Some(&name));
            }),
            (LabelKind::Group, _) => self.edit_session(|snapshot| {
                return snapshot.set_group(&targets, None);
            }),
            (LabelKind::Tag, LabelAction::Apply) => self.edit_session(|snapshot| {
                return snapshot.add_tag(&targets, &name);
            }),
            (LabelKind::Tag, _) => self.edit_session(|snapshot| {
                return snapshot.remove_tag(&targets, &name);
            }),
        };

        let what = match dialog.kind {
            LabelKind::Group => "group",
            LabelKind::Tag => "tag",
        };
        match changed {
            0 => self.say(format!("no window changed {what}")),
            n => self.say(format!("{n} window(s) changed {what}")),
        }
    }

    /// The groups and tags of the session on screen.
    fn draw_labels_section(&mut self, ui: &mut egui::Ui) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let groups = snapshot.groups();
        let tags = snapshot.tags();
        if groups.is_empty() && tags.is_empty() {
            return;
        }

        // Name, enabled count, total; gathered before anything is changed.
        let tally = |ids: Vec<u32>| -> (usize, usize) {
            let on = snapshot
                .windows
                .iter()
                .filter(|window| return ids.contains(&window.id) && window.enabled)
                .count();
            return (on, ids.len());
        };
        let group_rows: Vec<(String, usize, usize)> = groups
            .iter()
            .map(|name| {
                let (on, all) = tally(snapshot.windows_in_group(name));
                return (name.clone(), on, all);
            })
            .collect();
        let tag_rows: Vec<(String, usize, usize)> = tags
            .iter()
            .map(|name| {
                let (on, all) = tally(snapshot.windows_with_tag(name));
                return (name.clone(), on, all);
            })
            .collect();

        let mut focus: Option<Option<Focus>> = None;
        let mut enable: Option<(Focus, bool)> = None;
        let current = self.focus.clone();

        let mut row = |ui: &mut egui::Ui, rows: &[(String, usize, usize)], group: bool| {
            for (name, on, all) in rows {
                ui.horizontal(|ui| {
                    let here = match group {
                        true => Focus::Group(name.clone()),
                        false => Focus::Tag(name.clone()),
                    };
                    let showing = current.as_ref() == Some(&here);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("✖")
                            .on_hover_text("Disable every window here")
                            .clicked()
                        {
                            enable = Some((here.clone(), false));
                        }
                        if ui
                            .small_button("✔")
                            .on_hover_text("Enable every window here")
                            .clicked()
                        {
                            enable = Some((here.clone(), true));
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let label = match on == all {
                                true => format!("{} ({all})", truncate(name, 18)),
                                false => format!("{} ({on}/{all})", truncate(name, 16)),
                            };
                            let response = ui
                                .selectable_label(showing, label)
                                .on_hover_text("Show only these windows");
                            clip::menu(&response, |copying| {
                                copying.offer("the name", || return name.clone());
                            });
                            if response.clicked() {
                                focus = Some(match showing {
                                    true => None,
                                    false => Some(here.clone()),
                                });
                            }
                        });
                    });
                });
            }
        };

        if !group_rows.is_empty() {
            ui.add_space(6.0);
            ui.separator();
            ui.heading("Groups");
            row(ui, &group_rows, true);
        }
        if !tag_rows.is_empty() {
            ui.add_space(6.0);
            ui.separator();
            ui.heading("Tags");
            row(ui, &tag_rows, false);
        }

        if let Some(wanted) = focus {
            self.focus = wanted;
        }
        if let Some((target, enabled)) = enable {
            let changed = self.edit_session(|snapshot| {
                return match &target {
                    Focus::Group(name) => snapshot.set_group_enabled(name, enabled),
                    Focus::Tag(name) => snapshot.set_tag_enabled(name, enabled),
                };
            });
            let verb = if enabled { "enabled" } else { "disabled" };
            self.say(format!("{changed} window(s) {verb}"));
        }
    }

    /// The dialog for keeping a second session with the same windows.
    fn draw_copy(&mut self, context: &egui::Context) {
        let Some(dialog) = &mut self.copying else {
            return;
        };
        let Some(snapshot) = &self.snapshot else {
            self.copying = None;
            return;
        };
        let all = snapshot.window_count();
        let on = snapshot.enabled_window_count();

        let mut decision: Option<bool> = None;
        egui::Window::new("Copy this session")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(460.0)
            .show(context, |ui| {
                ui.label("A second session, written as a new file. This one is left exactly");
                ui.label("as it is.");
                ui.add_space(6.0);
                ui.radio_value(
                    &mut dialog.only_enabled,
                    true,
                    format!("Only the {on} window(s) switched on"),
                );
                ui.radio_value(
                    &mut dialog.only_enabled,
                    false,
                    format!("All {all} window(s), switched on or not"),
                );
                ui.weak(match dialog.only_enabled {
                    true => "The copy starts with everything it holds switched on.",
                    false => "The copy keeps the pruning exactly as it is here.",
                });

                ui.add_space(8.0);
                ui.label("Name for the copy, if you want one:");
                let field = ui
                    .add(egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY));
                if field.lost_focus()
                    && ui.input(|input| return input.key_pressed(egui::Key::Enter))
                {
                    decision = Some(true);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Write the copy").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                });
            });

        match decision {
            Some(true) => {
                if let Some(dialog) = self.copying.take() {
                    self.write_copy(dialog);
                }
            }
            Some(false) => self.copying = None,
            None => {}
        }
    }

    /// Send the copy to the worker.
    fn write_copy(&mut self, dialog: Copying) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let mut copy = snapshot.copy_of(dialog.only_enabled);
        let name = dialog.name.trim().to_string();
        copy.name = (!name.is_empty()).then_some(name);
        self.say(format!(
            "copying {} window(s) into a session of their own",
            copy.window_count()
        ));
        self.worker.send(Command::SaveCopy {
            snapshot: Box::new(copy),
            directory: self.config.save_directory.clone(),
        });
    }

    /// The dialog for giving a session a name.
    fn draw_rename(&mut self, context: &egui::Context) {
        let Some(dialog) = &mut self.rename else {
            return;
        };

        let mut decision: Option<bool> = None;
        egui::Window::new("Name this session")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(420.0)
            .show(context, |ui| {
                ui.label("A name is shown instead of the capture date. The file keeps its own");
                ui.label("dated name, so renaming never moves anything.");
                ui.add_space(6.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut dialog.text)
                        .hint_text("Robotics reading, Teaching week 3, …")
                        .desired_width(f32::INFINITY),
                );
                response.request_focus();
                if response.lost_focus() && ui.input(|i| return i.key_pressed(egui::Key::Enter)) {
                    decision = Some(true);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Save name").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                    ui.weak("Leave it blank to go back to the date.");
                });
            });

        match decision {
            Some(true) => {
                if let Some(dialog) = self.rename.take() {
                    let name = dialog.text.trim().to_string();
                    let favourite = self
                        .library
                        .iter()
                        .find(|entry| return entry.path == dialog.path)
                        .is_some_and(|entry| return entry.favourite);
                    let name = (!name.is_empty()).then_some(name);
                    self.adopt_metadata(&dialog.path, &name, favourite);
                    self.worker.send(Command::UpdateMetadata {
                        path: dialog.path,
                        name,
                        favourite,
                    });
                }
            }
            Some(false) => self.rename = None,
            None => {}
        }
    }

    /// The side panel with the desktops and the actions.
    fn draw_desktops(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("desktops")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.draw_sessions_section(ui);
                self.draw_labels_section(ui);
                ui.add_space(6.0);
                ui.separator();
                ui.heading("Desktops");
                if !self.browsers.is_empty() {
                    clip::label(ui, format!("reading {}", self.browsers.join(", ")));
                }
                ui.separator();

                // Counts per desktop, so the list is informative on its own.
                let counts: Vec<(u32, String, usize, usize)> = self
                    .desktops
                    .iter()
                    .map(|desktop| {
                        let (windows, tabs) = match &self.snapshot {
                            Some(snapshot) => {
                                let on_it: Vec<&BrowserWindow> =
                                    snapshot.windows_on(desktop.index).collect();
                                (on_it.len(), on_it.iter().map(|w| return w.tabs.len()).sum())
                            }
                            None => (0, 0),
                        };
                        return (desktop.index, desktop.label(), windows, tabs);
                    })
                    .collect();

                egui::ScrollArea::vertical()
                    .id_salt("desktop-list")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for (index, label, windows, tabs) in &counts {
                            ui.horizontal(|ui| {
                                let mut ticked = self.selected.contains(index);
                                if ui.checkbox(&mut ticked, "").changed() {
                                    if ticked {
                                        self.selected.insert(*index);
                                    } else {
                                        self.selected.remove(index);
                                    }
                                }
                                let here = *index == self.current_desktop;
                                let text = if here {
                                    format!("▶ {label}")
                                } else {
                                    label.clone()
                                };
                                clip::label(ui, text);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        clip::label(ui, format!("{windows} w / {tabs} t"));
                                    },
                                );
                            });
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("All").clicked() {
                        self.selected = self.desktops.iter().map(|d| return d.index).collect();
                    }
                    if ui.button("None").clicked() {
                        self.selected.clear();
                    }
                    if ui.button("Current").clicked() {
                        self.selected.clear();
                        self.selected.insert(self.current_desktop);
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.heading("Restore");
                let can_restore = self.snapshot.is_some() && !self.is_busy();

                if ui
                    .add_enabled(
                        can_restore && !self.selected.is_empty(),
                        egui::Button::new("↩ Restore selected desktops"),
                    )
                    .clicked()
                {
                    let scope = RestoreScope::Desktops(self.selected.clone());
                    self.request_restore(scope);
                }
                if ui
                    .add_enabled(can_restore, egui::Button::new("↩ Restore everything"))
                    .clicked()
                {
                    self.request_restore(RestoreScope::Everything);
                }
                let is_session = self.editing_path().is_some();
                if ui
                    .add_enabled(
                        can_restore && is_session,
                        egui::Button::new("⇄ Match the screen to this session"),
                    )
                    .on_hover_text(
                        "Opens every switched-on window that is not open, and closes the \
                         browser windows this session does not hold. What is open now is \
                         saved first, and nothing already right is touched.",
                    )
                    .on_disabled_hover_text("Open a saved session first")
                    .clicked()
                {
                    self.request_apply();
                }

                ui.add_space(8.0);
                ui.separator();
                ui.heading("Close");
                ui.label("Saves first, then closes every browser window except on:");
                egui::ComboBox::from_id_salt("keep-desktop")
                    .selected_text(
                        self.desktops
                            .iter()
                            .find(|d| return d.index == self.keep_desktop)
                            .map(Desktop::label)
                            .unwrap_or_else(|| return format!("Desktop {}", self.keep_desktop)),
                    )
                    .show_ui(ui, |ui| {
                        for desktop in &self.desktops {
                            ui.selectable_value(
                                &mut self.keep_desktop,
                                desktop.index,
                                desktop.label(),
                            );
                        }
                    });
                if ui
                    .add_enabled(
                        !self.is_busy() && self.unavailable.is_none(),
                        egui::Button::new("✖ Save and close the rest"),
                    )
                    .clicked()
                {
                    self.confirm = Some(Confirm::Close {
                        desktop: self.keep_desktop,
                    });
                }
            });
    }

    /// The message area at the bottom.
    fn draw_status(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status")
            .resizable(true)
            .default_size(110.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    clip::label(ui, format!("Source: {}", self.source.describe()));
                    ui.separator();
                    if let Some(snapshot) = &self.snapshot {
                        let (joined, session_only, wm_only) = service::origin_counts(snapshot);
                        clip::label(
                            ui,
                            format!(
                                "{} windows, {} tabs; matched {joined}, session only \
                                 {session_only}, on screen only {wm_only}; {} addresses \
                                 recovered",
                                snapshot.window_count(),
                                snapshot.tab_count(),
                                snapshot.wrapped_tab_count()
                            ),
                        );
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("messages")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for message in &self.messages {
                            clip::styled(ui, message.as_str(), "this line", message);
                        }
                    });
            });
    }

    /// Width of the title column, taken from the longest title on show.
    ///
    /// Every row uses the same width, so the buttons on the right line up
    /// and a long title can never slide underneath them. When the panel is
    /// narrower than a row, the list scrolls sideways; that is how a title
    /// too long for the window is read in full.
    fn title_column_width(ui: &egui::Ui, windows: &[&BrowserWindow]) -> f32 {
        let mut titles: Vec<&str> = windows
            .iter()
            .map(|window| return window.display_title())
            .collect();
        if titles.is_empty() {
            return TITLE_WIDTH_MIN;
        }
        let rank = (((titles.len() - 1) as f32) * TITLE_DECILE) as usize;
        titles.select_nth_unstable_by_key(rank, |title| return title.chars().count());
        let sizing = titles[rank];

        let font = egui::TextStyle::Body.resolve(ui.style());
        let needed = ui
            .painter()
            .layout_no_wrap(truncate(sizing, TITLE_LIMIT), font, egui::Color32::WHITE)
            .size()
            .x;
        // A little slack for the padding a selectable label draws around
        // its text, so the longest title is not clipped by one pixel.
        return (needed + 16.0).clamp(TITLE_WIDTH_MIN, TITLE_WIDTH_MAX);
    }

    /// The bar of actions on the windows that are picked.
    fn draw_picking_bar(&mut self, ui: &mut egui::Ui, shown: &[u32]) {
        let editing = self.editing_path().is_some();
        let picked: Vec<u32> = self.picked.iter().copied().collect();

        // Gathered before the bar is drawn: the copy menu would otherwise
        // borrow the very state the buttons beside it change.
        let mut picked_titles = String::new();
        let mut picked_addresses = String::new();
        if let (false, Some(snapshot)) = (picked.is_empty(), &self.snapshot) {
            let chosen: Vec<&BrowserWindow> = snapshot
                .windows
                .iter()
                .filter(|window| return picked.contains(&window.id))
                .collect();
            picked_titles = chosen
                .iter()
                .map(|window| return window.display_title().to_string())
                .collect::<Vec<String>>()
                .join("\n");
            picked_addresses = chosen
                .iter()
                .flat_map(|window| return window.tabs.iter())
                .map(|tab| return tab.url.clone())
                .collect::<Vec<String>>()
                .join("\n");
        }

        let mut action: Option<Selection> = None;
        let desktops: Vec<(Option<u32>, String)> = match &self.snapshot {
            Some(snapshot) => {
                let mut listed: Vec<(Option<u32>, String)> = snapshot
                    .desktops
                    .iter()
                    .map(|desktop| return (Some(desktop.index), desktop.label()))
                    .collect();
                listed.push((None, "No desktop".to_string()));
                listed
            }
            None => Vec::new(),
        };
        let any = !picked.is_empty();
        let can_reach_the_screen = self.snapshot.is_some() && !self.is_busy();

        ui.horizontal_wrapped(|ui| {
            // One menu rather than a row of buttons: the actions belong to
            // the selection, and a row of them only appears once something
            // is selected, which is how they went unnoticed.
            ui.menu_button("☰ Selection", |ui| {
                ui.set_min_width(260.0);

                if ui
                    .add_enabled(!shown.is_empty(), egui::Button::new("Select all shown"))
                    .on_hover_text("Everything the filter leaves on screen")
                    .clicked()
                {
                    action = Some(Selection::All);
                    ui.close();
                }
                if ui
                    .add_enabled(any, egui::Button::new("Select none"))
                    .clicked()
                {
                    action = Some(Selection::Nothing);
                    ui.close();
                }

                ui.separator();
                let editable = any && editing;
                ui.add_enabled_ui(editable, |ui| {
                    if ui
                        .button("✔ Enable")
                        .on_hover_text("A restore reopens these")
                        .clicked()
                    {
                        action = Some(Selection::Enable(true));
                        ui.close();
                    }
                    if ui
                        .button("✖ Disable")
                        .on_hover_text("They stay on record and are skipped when restoring")
                        .clicked()
                    {
                        action = Some(Selection::Enable(false));
                        ui.close();
                    }
                    if ui
                        .button("⇄ Toggle")
                        .on_hover_text(
                            "Turn each of them the other way round, which keeps the shape \
                             of a selection that straddles both",
                        )
                        .clicked()
                    {
                        action = Some(Selection::Toggle);
                        ui.close();
                    }

                    ui.separator();
                    // The record changes, not the screen: see "Editing a
                    // session never touches the desktop" in CLAUDE.md.
                    ui.menu_button("⇉ Move to desktop…", |ui| {
                        ui.set_min_width(200.0);
                        ui.weak("Where a restore will put them.");
                        ui.weak("Nothing on your screen moves.");
                        ui.separator();
                        for (index, label) in &desktops {
                            if ui.button(label).clicked() {
                                action = Some(Selection::MoveTo(*index));
                                ui.close();
                            }
                        }
                    });
                    if ui
                        .button("🗑 Remove")
                        .on_hover_text("Take them out of the session; Ctrl-Z puts them back")
                        .clicked()
                    {
                        action = Some(Selection::Remove);
                        ui.close();
                    }

                    ui.separator();
                    if ui
                        .button("▣ Group…")
                        .on_hover_text("Put these windows in a group, or take them out of one")
                        .clicked()
                    {
                        action = Some(Selection::Group);
                        ui.close();
                    }
                    if ui.button("🔖 Tag…").clicked() {
                        action = Some(Selection::Tag);
                        ui.close();
                    }
                });

                ui.separator();
                ui.add_enabled_ui(any && can_reach_the_screen, |ui| {
                    if ui
                        .button("↩ Open these on screen")
                        .on_hover_text("Reopen them in the browser")
                        .clicked()
                    {
                        action = Some(Selection::Restore);
                        ui.close();
                    }
                    if ui
                        .button("✖ Close these on screen")
                        .on_hover_text(
                            "Saves what is open now, then closes the windows on screen these \
                             stand for. A window of the session that is not open is not missed.",
                        )
                        .clicked()
                    {
                        action = Some(Selection::Close);
                        ui.close();
                    }
                });

                ui.separator();
                ui.add_enabled_ui(any, |ui| {
                    if ui.button("⧉ Copy the titles").clicked() {
                        ui.ctx().copy_text(picked_titles.clone());
                        ui.close();
                    }
                    if ui.button("⧉ Copy the addresses").clicked() {
                        ui.ctx().copy_text(picked_addresses.clone());
                        ui.close();
                    }
                });

                if any && !editing {
                    ui.separator();
                    ui.weak("Open a saved session to edit its windows.");
                }
            })
            .response
            .on_hover_text("What to do with the windows that are selected");

            match any {
                true => {
                    let response = clip::clickable(
                        ui,
                        egui::RichText::new(format!("{} selected", picked.len())).strong(),
                    );
                    clip::menu(&response, |copying| {
                        copying.offer("the titles", || return picked_titles);
                        copying.offer("the addresses", || return picked_addresses);
                    });
                }
                false => {
                    ui.weak("nothing selected");
                }
            }

            ui.separator();
            ui.weak(
                "Click a title to select it · shift-click for a run · control-click to \
                 add or drop one · right-click anything to copy it",
            );
        });

        if let Some(action) = action {
            self.act_on_selection(action, shown, &picked);
        }
    }

    /// Carry out what the selection menu was asked for.
    ///
    /// Selecting is interface state and switching on is a field of the file,
    /// so everything here reads `picked` and writes to the session, never
    /// the other way round.
    fn act_on_selection(&mut self, action: Selection, shown: &[u32], picked: &[u32]) {
        match action {
            Selection::All => {
                self.picked = shown.iter().copied().collect();
                self.anchor = shown.first().copied();
            }
            Selection::Nothing => self.unpick(),
            Selection::Enable(enabled) => {
                let chosen = picked.to_vec();
                let changed = self.edit_session(move |snapshot| {
                    return snapshot.set_windows_enabled(&chosen, enabled);
                });
                let how = match enabled {
                    true => "switched on",
                    false => "switched off",
                };
                self.say(format!("{changed} window(s) {how}"));
            }
            Selection::Toggle => {
                let chosen = picked.to_vec();
                let changed = self
                    .edit_session(move |snapshot| return snapshot.toggle_windows_enabled(&chosen));
                self.say(format!("{changed} window(s) turned the other way round"));
            }
            Selection::MoveTo(desktop) => {
                let chosen = picked.to_vec();
                let moved = self.edit_session(move |snapshot| {
                    return snapshot.set_windows_desktop(&chosen, desktop);
                });
                let where_to = match desktop {
                    Some(index) => format!("desktop {index}"),
                    None => "no desktop".to_string(),
                };
                self.say(format!("{moved} window(s) now recorded on {where_to}"));
            }
            Selection::Remove => {
                let chosen = picked.to_vec();
                let gone =
                    self.edit_session(move |snapshot| return snapshot.remove_windows(&chosen));
                for id in picked {
                    self.expanded.remove(id);
                }
                self.picked.clear();
                self.anchor = None;
                self.say(format!("{gone} window(s) taken out; Ctrl-Z puts them back"));
            }
            Selection::Group | Selection::Tag => {
                let kind = match action {
                    Selection::Group => LabelKind::Group,
                    _ => LabelKind::Tag,
                };
                let known = match (&self.snapshot, kind) {
                    (Some(snapshot), LabelKind::Group) => snapshot.groups(),
                    (Some(snapshot), LabelKind::Tag) => snapshot.tags(),
                    (None, _) => Vec::new(),
                };
                self.labelling = Some(Labelling {
                    kind,
                    text: String::new(),
                    targets: picked.to_vec(),
                    known,
                });
            }
            Selection::Restore => self.request_restore(RestoreScope::windows(picked.to_vec())),
            Selection::Close => {
                self.confirm = Some(Confirm::CloseWindows {
                    scope: RestoreScope::windows(picked.to_vec()),
                    count: picked.len(),
                });
            }
        }
    }

    /// Two sessions set side by side, the way a diff sets two versions of
    /// one file.
    ///
    /// Neither side is privileged in the drawing: the only thing that marks
    /// one out is the icon saying it is what is on screen now. Windows both
    /// sessions hold are greyed; a window only one of them holds is
    /// coloured, because the differences are the reason to be here.
    fn draw_comparison(&mut self, ui: &mut egui::Ui) {
        if self.snapshot.is_none() {
            return;
        }
        let Some(comparing) = self.comparing.take() else {
            return;
        };
        let Comparing {
            other,
            origin,
            from_screen,
            verdict,
            mut picked,
            mut missing_left,
            mut missing_right,
            mut scope,
        } = comparing;
        let Some(mine) = &self.snapshot else {
            return;
        };

        let editing = self.editing_path().is_some();
        let live = !self.is_busy() && self.unavailable.is_none();
        let mine_name = mine.display_name();
        let lines = verdict.lines(&other, mine, scope);
        let left_windows: HashMap<u32, &BrowserWindow> = other
            .windows
            .iter()
            .map(|window| return (window.id, window))
            .collect();
        let right_windows: HashMap<u32, &BrowserWindow> = mine
            .windows
            .iter()
            .map(|window| return (window.id, window))
            .collect();
        // Both sessions name their desktops; either name will do, and the
        // left one is asked first because it is the side being read from.
        let desktop_name = |index: u32| -> String {
            let named = other
                .desktop_name(index)
                .or_else(|| return mine.desktop_name(index))
                .unwrap_or("");
            return match named.is_empty() {
                true => format!("Desktop {index}"),
                false => format!("{named} ({index})"),
            };
        };

        let mut close = false;
        let mut take = false;
        let mut again = false;

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading("Comparing");
                if ui
                    .button("✖ Close the comparison")
                    .on_hover_text("Go back to the window list")
                    .clicked()
                {
                    close = true;
                }
                if from_screen
                    && ui
                        .add_enabled(live, egui::Button::new("🔄 Look again"))
                        .on_hover_text("Read the screen again")
                        .clicked()
                {
                    again = true;
                }
                ui.separator();
                clip::label(
                    ui,
                    format!(
                        "{} in common · {} only on the left · {} only on the right",
                        verdict.shared(),
                        verdict.only_here(),
                        verdict.only_there(),
                    ),
                );
            });

            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("comparison-scope")
                    .selected_text(scope.label())
                    .show_ui(ui, |ui| {
                        for candidate in [Scope::All, Scope::Enabled, Scope::Disabled] {
                            ui.selectable_value(&mut scope, candidate, candidate.label());
                        }
                    })
                    .response
                    .on_hover_text("Which windows the comparison takes in, on both sides");
                ui.separator();
                ui.checkbox(&mut missing_left, "Missing on the left")
                    .on_hover_text(
                        "Show only what the left session has not got. Tick both boxes to \
                         see every difference and nothing else.",
                    );
                ui.checkbox(&mut missing_right, "Missing on the right")
                    .on_hover_text("Show only what the right session has not got");
                ui.separator();
                if ui
                    .button("Tick what is missing on the right")
                    .on_hover_text("Tick every window the right session has not got")
                    .clicked()
                {
                    picked = verdict.missing_from_there(&other).into_iter().collect();
                }
                if ui
                    .add_enabled(!picked.is_empty(), egui::Button::new("Tick none"))
                    .clicked()
                {
                    picked.clear();
                }
            });
            ui.separator();

            // Laid out once for the header and every row below it, so the
            // two sides line up down the whole list.
            let gutter = 26.0;
            let half = ((ui.available_width() - gutter - 24.0) / 2.0).max(120.0);
            let row = ui.spacing().interact_size.y;

            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(gutter, row),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(gutter);
                    },
                );
                for (name, screen) in [(&origin, from_screen), (&mine_name, false)] {
                    ui.allocate_ui_with_layout(
                        egui::vec2(half, row),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(half);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            if screen {
                                ui.label("🖵").on_hover_text("This side is what is on screen now");
                            }
                            clip::styled(ui, egui::RichText::new(name).strong(), "the name", name);
                        },
                    );
                }
            });
            ui.separator();

            // The button sits below the list, where it cannot be scrolled
            // out of reach.
            egui::Panel::bottom("comparison-actions").show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let count = picked.len();
                    if ui
                        .add_enabled(
                            editing && count > 0,
                            egui::Button::new(format!(
                                "➡ Take these {count} into “{mine_name}”"
                            )),
                        )
                        .on_hover_text(
                            "Copy the ticked windows into the session on the right. They \
                             arrive switched on, and the session on the left is left \
                             exactly as it is.",
                        )
                        .clicked()
                    {
                        take = true;
                    }
                    if !editing {
                        ui.weak("Open a saved session to take windows into it.");
                    } else {
                        ui.weak("Only a window the right session has not got can be ticked.");
                    }
                });
                ui.add_space(2.0);
            });

            ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical()
                .id_salt("comparison-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut heading: Option<Option<u32>> = None;
                    let mut drawn = 0;
                    for line in &lines {
                        let shared = line.is_shared();
                        // Neither box ticked shows the whole comparison;
                        // ticking one narrows it to that kind of difference.
                        let wanted = match (missing_left, missing_right) {
                            (false, false) => true,
                            (left, right) => {
                                (left && line.here.is_none()) || (right && line.there.is_none())
                            }
                        };
                        if !wanted {
                            continue;
                        }
                        if heading != Some(line.desktop) {
                            heading = Some(line.desktop);
                            ui.add_space(6.0);
                            let label = match line.desktop {
                                Some(index) => desktop_name(index),
                                None => "No desktop".to_string(),
                            };
                            clip::styled(
                                ui,
                                egui::RichText::new(&label).heading(),
                                "the desktop",
                                &label,
                            );
                            ui.separator();
                        }
                        drawn += 1;

                        ui.horizontal(|ui| {
                            let takeable = line.here.is_some() && line.there.is_none();
                            ui.allocate_ui_with_layout(
                                egui::vec2(gutter, row),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(gutter);
                                    if !takeable {
                                        return;
                                    }
                                    let id = line.here.unwrap_or_default();
                                    let mut ticked = picked.contains(&id);
                                    if ui
                                        .checkbox(&mut ticked, "")
                                        .on_hover_text("Take this one into the session on the right")
                                        .changed()
                                    {
                                        match ticked {
                                            true => picked.insert(id),
                                            false => picked.remove(&id),
                                        };
                                    }
                                },
                            );
                            diff_cell(
                                ui,
                                half,
                                line.here.and_then(|id| return left_windows.get(&id).copied()),
                                shared,
                            );
                            diff_cell(
                                ui,
                                half,
                                line.there.and_then(|id| return right_windows.get(&id).copied()),
                                shared,
                            );
                        });
                    }
                    if drawn == 0 {
                        ui.add_space(8.0);
                        ui.label("Nothing to show: the two sessions agree on everything the filters leave in.");
                    }
                });
        });

        if !close {
            self.comparing = Some(Comparing {
                other,
                origin,
                from_screen,
                verdict,
                picked,
                missing_left,
                missing_right,
                scope,
            });
        }
        if take {
            self.take_from_comparison();
        }
        if again {
            self.compare_with_screen();
        }
    }

    /// The list of windows and tabs.
    fn draw_windows(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(reason) = &self.unavailable {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("The desktop cannot be reached: {reason}"),
                );
                ui.label(
                    "memoweb needs an X11 session. Under Wayland an application is not \
                     allowed to list or move the windows of other applications.",
                );
                ui.label("Saved snapshots can still be opened and inspected.");
                ui.separator();
            }

            if let Some(focus) = self.focus.clone() {
                ui.horizontal(|ui| {
                    let kind = match focus {
                        Focus::Group(_) => "group",
                        Focus::Tag(_) => "tag",
                    };
                    ui.label(format!("Showing the {kind}"));
                    ui.strong(focus.label());
                    if ui.small_button("✖ show everything").clicked() {
                        self.focus = None;
                    }
                });
            }

            // Worked out first, and owned, so the bar above the list can be
            // drawn before the list borrows the snapshot again.
            let shown: Vec<u32> = {
                let windows = self.visible_windows();
                group_by_desktop(&windows)
                    .iter()
                    .flat_map(|(_, group)| return group.iter().map(|window| return window.id))
                    .collect()
            };
            if self.snapshot.is_some() {
                self.draw_picking_bar(ui, &shown);
                ui.separator();
            }

            let windows = self.visible_windows();
            if windows.is_empty() {
                ui.label("No window to show. Use Refresh, or open a saved snapshot.");
                return;
            }
            let by_desktop = group_by_desktop(&windows);

            let names: Vec<(u32, String)> = self
                .desktops
                .iter()
                .map(|desktop| return (desktop.index, desktop.label()))
                .collect();

            let title_width = Self::title_column_width(ui, &windows);
            let row_height = ui.spacing().interact_size.y;
            let badge_width = match windows
                .iter()
                .any(|window| return !window_badges(window).is_empty())
            {
                true => BADGE_WIDTH,
                false => 0.0,
            };

            let mut to_expand: Vec<u32> = Vec::new();
            let mut to_collapse: Vec<u32> = Vec::new();
            // Editing is offered only for a session read from a file: the
            // windows of a fresh capture describe what is on screen, and
            // ticking one off there would mean nothing.
            let editing = self.editing_path().is_some();
            let mut to_enable: Vec<(u32, bool)> = Vec::new();
            let mut to_remove: Vec<u32> = Vec::new();
            let mut desktop_enable: Vec<(u32, bool)> = Vec::new();
            let mut clicks: Vec<(u32, egui::Modifiers)> = Vec::new();
            let mut open_now: Option<u32> = None;
            let mut close_now: Option<u32> = None;

            // A visible bar, not the floating one: when a title is wider
            // than the panel, the way to read it has to be in plain sight.
            ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::both()
                .id_salt("window-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (desktop, group) in &by_desktop {
                        let live = group.iter().filter(|w| return w.enabled).count();
                        let count = match editing && live != group.len() {
                            true => format!("{live}/{} window(s)", group.len()),
                            false => format!("{} window(s)", group.len()),
                        };
                        let heading = match desktop {
                            Some(index) => names
                                .iter()
                                .find(|(candidate, _)| return candidate == index)
                                .map(|(_, label)| return label.clone())
                                .unwrap_or_else(|| return format!("Desktop {index}")),
                            None => "Not matched on screen".to_string(),
                        };
                        let tabs: usize = group.iter().map(|w| return w.tabs.len()).sum();

                        let header = egui::CollapsingHeader::new(format!(
                            "{heading} - {count}, {tabs} tab(s)"
                        ))
                        .id_salt(format!("desktop-{desktop:?}"))
                        .default_open(true)
                        .show(ui, |ui| {
                            if editing {
                                if let Some(index) = *desktop {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Enable all").clicked() {
                                            desktop_enable.push((index, true));
                                        }
                                        if ui.small_button("Disable all").clicked() {
                                            desktop_enable.push((index, false));
                                        }
                                        ui.weak("for this desktop");
                                    });
                                }
                            }
                            for window in group {
                                let shown_tabs = self.expanded.contains(&window.id);
                                let marker = if shown_tabs { "▼" } else { "▶" };
                                ui.horizontal(|ui| {
                                    // The only tick box on a row is the one
                                    // that switches the window on. Being
                                    // selected is shown by the title being
                                    // lit, never by a second box beside the
                                    // first: two boxes that mean different
                                    // things cannot be told apart.
                                    if editing {
                                        let mut enabled = window.enabled;
                                        if ui
                                            .checkbox(&mut enabled, "")
                                            .on_hover_text(
                                                "A window left unticked stays in the file \
                                                     but is skipped when restoring",
                                            )
                                            .changed()
                                        {
                                            to_enable.push((window.id, enabled));
                                        }
                                    }
                                    if ui
                                        .button(format!("{marker} {}", window.tabs.len()))
                                        .on_hover_text("Show or hide the tabs")
                                        .clicked()
                                    {
                                        if shown_tabs {
                                            to_collapse.push(window.id);
                                        } else {
                                            to_expand.push(window.id);
                                        }
                                    }

                                    // One fixed column for the title, so
                                    // the controls after it never move.
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(title_width, row_height),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            // Allocating the column is
                                            // not enough: a child ui
                                            // hands back only the space
                                            // it used, so the width has
                                            // to be claimed from inside
                                            // or the columns collapse
                                            // and the buttons go ragged.
                                            ui.set_min_width(title_width);
                                            // Elide at the column edge
                                            // rather than overflow into
                                            // the controls after it.
                                            ui.style_mut().wrap_mode =
                                                Some(egui::TextWrapMode::Truncate);
                                            let title = window.display_title().to_string();
                                            let picked = self.picked.contains(&window.id);
                                            let addresses = match window.tabs.len() {
                                                1 => "the address",
                                                _ => "the addresses",
                                            };
                                            let faded = editing && !window.enabled;
                                            let text = match faded {
                                                true => egui::RichText::new(title).weak().italics(),
                                                false => egui::RichText::new(title),
                                            };
                                            let response = ui
                                                .selectable_label(picked, text)
                                                .on_hover_text(window.display_title());
                                            clip::menu(&response, |copying| {
                                                copying.offer("the title", || {
                                                    return window.display_title().to_string();
                                                });
                                                copying.offer(addresses, || {
                                                    return window
                                                        .tabs
                                                        .iter()
                                                        .map(|tab| return tab.url.clone())
                                                        .collect::<Vec<String>>()
                                                        .join("\n");
                                                });
                                                copying.offer("the tab titles", || {
                                                    return window
                                                        .tabs
                                                        .iter()
                                                        .map(|tab| return tab.title.clone())
                                                        .collect::<Vec<String>>()
                                                        .join("\n");
                                                });
                                            });
                                            if response.clicked() {
                                                let modifiers =
                                                    ui.input(|input| return input.modifiers);
                                                clicks.push((window.id, modifiers));
                                            }
                                        },
                                    );

                                    // A second fixed column, so the
                                    // button sits at the same place on
                                    // every row whatever the labels say.
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(badge_width, row_height),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_min_width(badge_width);
                                            ui.style_mut().wrap_mode =
                                                Some(egui::TextWrapMode::Truncate);
                                            let badges = window_badges(window);
                                            if !badges.is_empty() {
                                                clip::styled(
                                                    ui,
                                                    egui::RichText::new(truncate(
                                                        &badges,
                                                        BADGE_LIMIT,
                                                    ))
                                                    .weak(),
                                                    "the labels",
                                                    &badges,
                                                )
                                                .on_hover_text(&badges);
                                            }
                                        },
                                    );

                                    // A window that is open cannot be
                                    // opened, and one that is not cannot be
                                    // closed: only the action that means
                                    // something is offered.
                                    let presence = self.on_screen(window);
                                    if presence != OnScreen::Yes
                                        && ui
                                            .small_button("↩")
                                            .on_hover_text(match presence {
                                                OnScreen::Unknown => {
                                                    "Open this window now. Nothing has looked \
                                                     at the screen since this session was \
                                                     saved, so memoweb cannot say whether it \
                                                     is already open; Compare with the screen \
                                                     to find out."
                                                }
                                                _ => "Open this window now",
                                            })
                                            .clicked()
                                    {
                                        open_now = Some(window.id);
                                    }
                                    if presence != OnScreen::No
                                        && ui
                                            .small_button("✖")
                                            .on_hover_text(
                                                "Close the window on screen this one stands for",
                                            )
                                            .clicked()
                                    {
                                        close_now = Some(window.id);
                                    }
                                    if editing
                                        && ui
                                            .small_button("🗑")
                                            .on_hover_text("Take this window out of the session")
                                            .clicked()
                                    {
                                        to_remove.push(window.id);
                                    }
                                });
                                if shown_tabs {
                                    ui.indent(("tabs", window.id), |ui| {
                                        for tab in &window.tabs {
                                            ui.horizontal(|ui| {
                                                if window.active_tab == Some(tab.index) {
                                                    ui.label("★");
                                                } else {
                                                    ui.label("  ");
                                                }
                                                // A click opens the page in
                                                // the user's default browser.
                                                let link = ui
                                                    .hyperlink_to(
                                                        truncate(&tab.title, TITLE_LIMIT),
                                                        &tab.url,
                                                    )
                                                    .on_hover_text(&tab.url);
                                                clip::menu(&link, |copying| {
                                                    copying.offer("the address", || {
                                                        return tab.url.clone();
                                                    });
                                                    copying.offer("the title", || {
                                                        return tab.title.clone();
                                                    });
                                                });
                                                if tab.was_wrapped() {
                                                    ui.weak("recovered");
                                                }
                                            });
                                        }
                                    });
                                }
                            }
                        });
                        // A whole desktop at once: the heading is where a
                        // subject's reading list is copied out of memoweb.
                        clip::menu(&header.header_response, |copying| {
                            copying.offer("the titles here", || {
                                return group
                                    .iter()
                                    .map(|window| return window.display_title().to_string())
                                    .collect::<Vec<String>>()
                                    .join("\n");
                            });
                            copying.offer("the addresses here", || {
                                return group
                                    .iter()
                                    .flat_map(|window| return window.tabs.iter())
                                    .map(|tab| return tab.url.clone())
                                    .collect::<Vec<String>>()
                                    .join("\n");
                            });
                        });
                    }
                });

            for id in to_expand {
                self.expanded.insert(id);
            }
            for id in to_collapse {
                self.expanded.remove(&id);
            }
            for (id, modifiers) in clicks {
                self.click_window(id, modifiers, &shown);
            }
            if let Some(id) = open_now {
                self.request_restore(RestoreScope::windows([id]));
            }
            if let Some(id) = close_now {
                self.confirm = Some(Confirm::CloseWindows {
                    scope: RestoreScope::windows([id]),
                    count: 1,
                });
            }

            // Through the one funnel, so that every one of them can be
            // undone: a window taken out by mistake is the thing people
            // most want back.
            if !to_enable.is_empty() {
                self.edit_session(|snapshot| {
                    let mut changed = 0;
                    for (id, enabled) in to_enable {
                        changed += usize::from(snapshot.set_window_enabled(id, enabled));
                    }
                    return changed;
                });
            }
            if !desktop_enable.is_empty() {
                self.edit_session(|snapshot| {
                    let mut changed = 0;
                    for (desktop, enabled) in desktop_enable {
                        changed += snapshot.set_desktop_enabled(desktop, enabled);
                    }
                    return changed;
                });
            }
            if !to_remove.is_empty() {
                let gone = {
                    let taken = to_remove.clone();
                    self.edit_session(move |snapshot| return snapshot.remove_windows(&taken))
                };
                for id in &to_remove {
                    self.expanded.remove(id);
                    self.picked.remove(id);
                }
                self.say(format!("{gone} window(s) taken out; Ctrl-Z puts them back"));
            }
        });
    }
    /// The settings window.
    fn draw_settings(&mut self, context: &egui::Context) {
        let mut open = self.settings_open;
        let mut pick_directory = false;
        let mut save_now = false;

        egui::Window::new("Settings")
            .open(&mut open)
            .resizable(false)
            .default_width(460.0)
            .show(context, |ui| {
                ui.label("Snapshots are written to:");
                ui.horizontal(|ui| {
                    let folder = self.config.save_directory.display().to_string();
                    clip::styled(
                        ui,
                        egui::RichText::new(&folder).monospace(),
                        "the folder",
                        &folder,
                    );
                    if ui.button("Change").clicked() {
                        pick_directory = true;
                    }
                });

                ui.separator();
                ui.add(
                    egui::Slider::new(&mut self.config.restore_delay_ms, 0..=5_000)
                        .text("Pause between windows (ms)"),
                )
                .on_hover_text(
                    "A browser asked to open many windows at once drops some of them. \
                     Raise this on a slow machine.",
                );
                ui.add(
                    egui::Slider::new(&mut self.config.window_timeout_ms, 500..=30_000)
                        .text("Wait for a new window (ms)"),
                )
                .on_hover_text(
                    "How long to wait for a launched window to appear before giving up on \
                     placing it. The tabs open either way.",
                );

                ui.separator();
                ui.checkbox(
                    &mut self.config.restore_desktop,
                    "Send restored windows to their desktop",
                );
                ui.checkbox(
                    &mut self.config.restore_geometry,
                    "Also restore position, size and maximised state",
                );

                ui.separator();
                if ui.button("Save settings").clicked() {
                    save_now = true;
                }
            });

        self.settings_open = open;
        if pick_directory {
            self.picker_purpose = PickerPurpose::SaveDirectory;
            let start = self.config.save_directory.clone();
            self.picker.open_at(PickerMode::Directory, &start);
        }
        if save_now {
            self.save_config();
        }
    }

    /// The confirmation window for the two actions that change the desktop a
    /// lot: reopening many windows, and closing almost everything.
    fn draw_confirm(&mut self, context: &egui::Context) {
        let Some(question) = &self.confirm else {
            return;
        };

        let (title, body, action) = match question {
            Confirm::Restore {
                window_count,
                tab_count,
                ..
            } => (
                "Reopen windows?",
                format!(
                    "This will open {window_count} browser window(s) holding {tab_count} tab(s), \
                     one at a time with a pause of {} ms. That takes roughly {} s and cannot be \
                     undone from here.",
                    self.config.restore_delay_ms,
                    *window_count as u64 * self.config.restore_delay_ms / 1000
                ),
                "Reopen",
            ),
            Confirm::Close { desktop } => (
                "Close windows?",
                format!(
                    "A snapshot will be written to {} first. Then every browser window that is \
                     not on desktop {desktop} will be asked to close. If the snapshot cannot be \
                     written, nothing is closed. This one is not optional: it closes almost \
                     everything, sight unseen.",
                    self.config.rescue_directory().display()
                ),
                "Save and close",
            ),
            Confirm::Apply { plan } => (
                "Match the screen to this session?",
                match plan.cold_start {
                    // Nothing is on screen to compare with, so the counts
                    // below would all read zero and mean nothing.
                    true => "No browser window is open. memoweb will start the browser with \
                             one window of this session and wait, because a browser that \
                             starts reopens its own last session. What it brings back is then \
                             compared with this session like anything else, and what the \
                             session does not hold is closed. How many that is cannot be known \
                             until the browser has finished."
                        .to_string(),
                    false => format!(
                        "{} window(s) will be opened, {} closed, and {} left exactly as they \
                         are.{}",
                        plan.open.len(),
                        plan.close.len(),
                        plan.keep,
                        match plan.unreadable {
                            0 => String::new(),
                            count => format!(
                                " {count} browser window(s) whose tabs could not be read are \
                                 left alone rather than closed."
                            ),
                        }
                    ),
                },
                "match the screen",
            ),
            Confirm::CloseWindows { count, .. } => (
                "Close these windows?",
                format!("The {count} picked window(s) will be asked to close."),
                "close",
            ),
            Confirm::DeleteSession { name, .. } => (
                "Delete this session?",
                format!(
                    "\u{201c}{name}\u{201d} will be removed from disk. Nothing on your desktop \
                     changes, but the record of that layout is gone for good."
                ),
                "Delete",
            ),
            Confirm::DiscardEdits { open_instead } => (
                "Discard your changes?",
                "The session on screen has edits that were never written. Leaving it now \
                 throws them away."
                    .to_string(),
                match open_instead {
                    Some(_) => "Discard and open",
                    None => "Discard and refresh",
                },
            ),
        };

        // Only the two operations that take windows off the screen offer
        // the copy; the others have nothing to write.
        let offers_rescue = matches!(
            self.confirm,
            Some(Confirm::Apply { .. }) | Some(Confirm::CloseWindows { .. })
        );
        let rescue_folder = self.config.rescue_directory().display().to_string();
        let action = match offers_rescue && self.rescue_first {
            true => format!("Save and {action}"),
            false => {
                let mut text = action.to_string();
                text[..1].make_ascii_uppercase();
                text
            }
        };

        let mut decision: Option<bool> = None;
        let mut rescue_first = self.rescue_first;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(460.0)
            .show(context, |ui| {
                ui.label(body);
                if offers_rescue {
                    ui.add_space(8.0);
                    ui.checkbox(&mut rescue_first, "Save what is open now first");
                    match rescue_first {
                        true => {
                            ui.weak(format!(
                                "into {rescue_folder}, kept apart from your sessions"
                            ));
                        }
                        false => {
                            ui.weak(
                                "nothing is written, and a window that closes cannot be brought \
                                 back",
                            );
                        }
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(&action).clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                });
            });
        self.rescue_first = rescue_first;

        match decision {
            Some(true) => {
                // Taken out before acting, so the window closes either way.
                if let Some(question) = self.confirm.take() {
                    match question {
                        Confirm::Restore {
                            scope,
                            window_count,
                            ..
                        } => self.start_restore(scope, window_count),
                        Confirm::Close { desktop } => {
                            let directory = self.config.rescue_directory();
                            self.busy = Some(Busy {
                                label: "Saving before closing".to_string(),
                                index: 0,
                                total: 0,
                            });
                            self.worker
                                .send(Command::CloseAllExcept { desktop, directory });
                        }
                        Confirm::Apply { .. } => {
                            if let Some(snapshot) = self.snapshot.clone() {
                                self.busy = Some(Busy {
                                    label: "Matching the screen".to_string(),
                                    index: 0,
                                    total: 0,
                                });
                                self.worker.send(Command::Apply {
                                    snapshot: Box::new(snapshot),
                                    config: Box::new(self.config.clone()),
                                    rescue: self
                                        .rescue_first
                                        .then(|| return self.config.rescue_directory()),
                                });
                            }
                        }
                        Confirm::CloseWindows { scope, .. } => {
                            if let Some(snapshot) = self.snapshot.clone() {
                                self.busy = Some(Busy {
                                    label: "Saving before closing".to_string(),
                                    index: 0,
                                    total: 0,
                                });
                                self.worker.send(Command::CloseWindows {
                                    snapshot: Box::new(snapshot),
                                    scope,
                                    rescue: self
                                        .rescue_first
                                        .then(|| return self.config.rescue_directory()),
                                });
                            }
                        }
                        Confirm::DeleteSession { path, .. } => {
                            // If the session on screen is the one going away,
                            // stop showing it as an editable file.
                            if self.editing_path().as_deref() == Some(path.as_path()) {
                                self.source = SnapshotSource::None;
                                self.snapshot = None;
                                self.dirty = false;
                            }
                            self.worker.send(Command::DeleteSession(path));
                        }
                        Confirm::DiscardEdits { open_instead } => {
                            self.dirty = false;
                            match open_instead {
                                Some(path) => self.load_snapshot(path),
                                None => self.request_capture(),
                            }
                        }
                    }
                }
            }
            Some(false) => {
                self.confirm = None;
                self.say("cancelled");
            }
            None => {}
        }
    }
}

/// What a window's group and tags read as in the list.
/// One side of a line of a comparison.
///
/// A fixed width whether or not there is a window to draw, so the two sides
/// stay in step down the whole list; grey when both sessions hold the
/// window, coloured when only one of them does.
fn diff_cell(ui: &mut egui::Ui, width: f32, window: Option<&BrowserWindow>, shared: bool) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.spacing().interact_size.y),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let Some(window) = window else {
                ui.weak("—");
                return;
            };
            let colour = match shared {
                true => ui.visuals().weak_text_color(),
                false => ui.visuals().warn_fg_color,
            };
            clip::styled(
                ui,
                egui::RichText::new(format!("{} t", window.tabs.len())).color(colour),
                "the addresses",
                &window.urls().join("\n"),
            );
            if !window.enabled {
                ui.label(egui::RichText::new("○").color(colour))
                    .on_hover_text("Switched off: a restore skips this one");
            }
            let title = window.display_title().to_string();
            clip::styled(
                ui,
                egui::RichText::new(truncate(&title, 90)).color(colour),
                "the title",
                &title,
            )
            .on_hover_text(&title);
        },
    );
}

fn window_badges(window: &BrowserWindow) -> String {
    let mut parts: Vec<String> = Vec::new();
    if window.origin != memoweb_core::WindowOrigin::Joined {
        parts.push("not on screen".to_string());
    }
    if let Some(group) = &window.group {
        parts.push(format!("▣ {group}"));
    }
    if !window.tags.is_empty() {
        parts.push(format!("🔖 {}", window.tags.join(", ")));
    }
    return parts.join("  ");
}

/// Group windows by desktop, in the order the list shows them.
///
/// Both the list and the shift-click range need this order, and they must
/// agree, so it is worked out in one place.
fn group_by_desktop<'a>(
    windows: &[&'a BrowserWindow],
) -> Vec<(Option<u32>, Vec<&'a BrowserWindow>)> {
    let mut by_desktop: Vec<(Option<u32>, Vec<&'a BrowserWindow>)> = Vec::new();
    for window in windows {
        match by_desktop
            .iter_mut()
            .find(|(desktop, _)| return *desktop == window.desktop)
        {
            Some((_, group)) => group.push(window),
            None => by_desktop.push((window.desktop, vec![window])),
        }
    }
    by_desktop.sort_by_key(|(desktop, _)| return desktop.unwrap_or(u32::MAX));
    return by_desktop;
}

/// What a restore was asked for, for the message area.
///
/// Worth spelling out: a restore that opens more than expected is otherwise
/// indistinguishable from one that was asked for more than the user thought.
fn describe_scope(scope: &RestoreScope) -> String {
    return match scope {
        RestoreScope::Everything => "the whole session".to_string(),
        RestoreScope::Desktops(indices) => {
            let listed: Vec<String> = indices.iter().map(u32::to_string).collect();
            format!("desktop {}", listed.join(", "))
        }
        RestoreScope::Windows(ids) => format!("{} window(s) picked", ids.len()),
    };
}

/// Shorten `text` for display, keeping whole characters.
fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    return format!("{kept}…");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_left_alone() {
        assert_eq!(truncate("hello", 10), "hello");
    }

    #[test]
    fn long_text_is_shortened_with_an_ellipsis() {
        assert_eq!(truncate("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn truncation_does_not_split_a_character() {
        // Counting bytes instead of characters would panic here.
        let text = "éèêëàùçœ";
        let shortened = truncate(text, 4);
        assert_eq!(shortened.chars().count(), 4);
    }
}
