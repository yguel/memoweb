//! The background thread that does the slow work.
//!
//! Capturing reads a multi-megabyte session file and queries every window;
//! restoring opens windows one at a time with a pause in between and can run
//! for minutes. Neither may happen on the thread that paints the interface, so
//! both are sent to a worker and reported back as events.
//!
//! The worker owns its own [`Platform`], X11 connection included, which is why
//! nothing here needs to be shared between threads.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use memoweb_core::model::{Desktop, SessionSnapshot};
use memoweb_core::ports::Clock;
use memoweb_core::reconcile::Plan;
use memoweb_core::service::{
    ApplyReport, CloseReport, Progress, RestoreReport, RestoreScope, SessionManager,
};
use memoweb_core::store::{self, SnapshotFile};
use memoweb_core::Config;
use memoweb_linux::{Platform, SystemClock};

/// Work the interface asks for.
pub enum Command {
    /// Look at the desktops and the browsers, without writing anything.
    Capture,
    /// Look at the screen, to work out which windows of a session are open.
    ///
    /// Nothing is shown while it runs and nothing is written. The interface
    /// draws its rows before the answer arrives and settles them when it
    /// does, so a slow look never holds the window up.
    CheckScreen,
    /// Capture what is open now, to set beside the session being edited.
    ///
    /// The capture is handed back untouched: a comparison changes nothing by
    /// itself, and the user decides afterwards what crosses over.
    CaptureToCompare,
    /// Capture and write a dated snapshot into this directory.
    CaptureAndSave(PathBuf),
    /// Reopen part or all of a snapshot.
    Restore {
        /// The snapshot to reopen.
        snapshot: Box<SessionSnapshot>,
        /// Which of its windows to reopen.
        scope: RestoreScope,
        /// Pacing and placement settings.
        config: Box<Config>,
    },
    /// Work out what applying a session would change, without changing it.
    PlanApply {
        /// The session that would be applied.
        snapshot: Box<SessionSnapshot>,
    },
    /// Make the screen match a session: open what is missing, close the rest.
    Apply {
        /// The session to apply.
        snapshot: Box<SessionSnapshot>,
        /// Pacing and placement settings.
        config: Box<Config>,
        /// Where to write what is open now, or `None` to do without a copy.
        rescue: Option<PathBuf>,
    },
    /// Save, then close the windows on screen that a selection stands for.
    CloseWindows {
        /// The session the selection was made in.
        snapshot: Box<SessionSnapshot>,
        /// Which of its windows to close.
        scope: RestoreScope,
        /// Where to write what is open now, or `None` to do without a copy.
        rescue: Option<PathBuf>,
    },
    /// Save, then close every browser window outside one desktop.
    CloseAllExcept {
        /// Desktop to spare.
        desktop: u32,
        /// Where the mandatory snapshot goes.
        directory: PathBuf,
    },
    /// List the saved sessions held in this directory.
    RefreshLibrary(PathBuf),
    /// Change a saved session's name and favourite mark.
    UpdateMetadata {
        /// The session's file.
        path: PathBuf,
        /// Its new name, or `None` to go back to showing the date.
        name: Option<String>,
        /// Whether it is a favourite.
        favourite: bool,
    },
    /// Delete a saved session.
    DeleteSession(PathBuf),
    /// Write an edited session back over its own file.
    SaveEdits {
        /// The edited session.
        snapshot: Box<SessionSnapshot>,
        /// The file it came from.
        path: PathBuf,
    },
    /// Write a second session holding a copy of these windows.
    SaveCopy {
        /// What to write; already pruned to what the user asked for.
        snapshot: Box<SessionSnapshot>,
        /// The folder the library lists.
        directory: PathBuf,
    },
    /// Capture what is open now and add it to an edited session.
    ///
    /// The merged session is returned rather than written, so the user still
    /// decides whether to keep the change.
    MergeCurrent {
        /// The session being edited.
        snapshot: Box<SessionSnapshot>,
    },
}

/// What the worker reports back.
pub enum Event {
    /// The platform was reached; here is the desktop layout.
    Ready {
        /// The virtual desktops.
        desktops: Vec<Desktop>,
        /// The desktop currently displayed.
        current: u32,
        /// Browsers whose sessions could be read.
        browsers: Vec<String>,
    },
    /// The platform could not be reached at all.
    Unavailable(String),
    /// A capture finished.
    Captured(Box<SessionSnapshot>),
    /// A capture meant for a comparison rather than for the main list.
    CapturedToCompare(Box<SessionSnapshot>),
    /// A background look at the screen finished; here is what was open.
    ScreenChecked(Box<SessionSnapshot>),
    /// A capture was written to disk.
    Saved {
        /// Where it went.
        path: PathBuf,
        /// What was written.
        snapshot: Box<SessionSnapshot>,
    },
    /// A long operation moved forward.
    Progress(Progress),
    /// A restore finished.
    Restored(Box<RestoreReport>),
    /// A close finished.
    Closed(Box<CloseReport>),
    /// What applying a session would change, for the user to confirm.
    ApplyPlanned(Box<Plan>),
    /// A session was applied to the screen.
    Applied(Box<ApplyReport>),
    /// The saved sessions were listed.
    Library(Vec<SnapshotFile>),
    /// A saved session was renamed, starred or deleted.
    LibraryChanged(String),
    /// An edited session was written back.
    EditsSaved(PathBuf),
    /// Windows open now were added to the session being edited.
    Merged {
        /// The session with the new windows in it, not yet written.
        snapshot: Box<SessionSnapshot>,
        /// How many windows were added.
        added: usize,
    },
    /// An operation failed.
    Failed(String),
}

/// Handle on the worker thread.
pub struct Worker {
    commands: Sender<Command>,
    events: Receiver<Event>,
}

impl Worker {
    /// Start the worker.
    ///
    /// `context` is used to wake the interface when an event arrives, so the
    /// window refreshes without polling.
    pub fn start(context: egui::Context) -> Self {
        let (command_sender, command_receiver) = mpsc::channel::<Command>();
        let (event_sender, event_receiver) = mpsc::channel::<Event>();

        thread::Builder::new()
            .name("memoweb-worker".to_string())
            .spawn(move || {
                run(command_receiver, event_sender, context);
            })
            .expect("the operating system refused to start a thread");

        return Self {
            commands: command_sender,
            events: event_receiver,
        };
    }

    /// Ask the worker to do something. Returns `false` if it has stopped.
    pub fn send(&self, command: Command) -> bool {
        return self.commands.send(command).is_ok();
    }

    /// Take every event that arrived since the last call.
    pub fn drain(&self) -> Vec<Event> {
        let mut events = Vec::new();
        // Stops on both Empty and Disconnected: either way there is nothing
        // more to read right now.
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        return events;
    }
}

/// The worker's loop.
fn run(commands: Receiver<Command>, events: Sender<Event>, context: egui::Context) {
    /// Send an event and wake the interface.
    macro_rules! emit {
        ($event:expr) => {{
            if events.send($event).is_err() {
                return;
            }
            context.request_repaint();
        }};
    }

    // The desktop may be out of reach, under Wayland for instance. That must
    // not stop the saved sessions from being listed, renamed or pruned, so
    // the platform is optional and only the commands that need it fail.
    let platform = match Platform::discover() {
        Ok(platform) => Some(platform),
        Err(error) => {
            emit!(Event::Unavailable(format!("{error}")));
            None
        }
    };

    if let Some(platform) = &platform {
        let manager = manager_for(platform);
        // Report the layout straight away so the interface has something to
        // show before the first capture finishes.
        match (manager.desktops(), manager.current_desktop()) {
            (Ok(desktops), Ok(current)) => emit!(Event::Ready {
                desktops,
                current,
                browsers: platform
                    .browser_labels()
                    .iter()
                    .map(|label| return (*label).to_string())
                    .collect(),
            }),
            (Err(error), _) | (_, Err(error)) => emit!(Event::Failed(format!("{error}"))),
        }
    }

    while let Ok(command) = commands.recv() {
        // Commands that only touch files are answered whatever the desktop
        // is doing.
        match command {
            Command::RefreshLibrary(directory) => {
                match store::list(&directory) {
                    Ok(entries) => emit!(Event::Library(entries)),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
                continue;
            }
            Command::UpdateMetadata {
                path,
                name,
                favourite,
            } => {
                match store::update_metadata(&path, name, favourite) {
                    Ok(entry) => emit!(Event::LibraryChanged(format!(
                        "{} updated",
                        entry.display_name()
                    ))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
                continue;
            }
            Command::DeleteSession(path) => {
                match store::delete(&path) {
                    Ok(()) => {
                        emit!(Event::LibraryChanged(format!("deleted {}", path.display())))
                    }
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
                continue;
            }
            Command::SaveEdits { snapshot, path } => {
                match store::save_edits(&snapshot, &path) {
                    Ok(()) => emit!(Event::EditsSaved(path)),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
                continue;
            }
            Command::SaveCopy {
                snapshot,
                directory,
            } => {
                // A copy is a file like any other in the library, so it is
                // dated like any other. No platform is needed for that,
                // which is why this sits with the library commands.
                let stamp = SystemClock.now_file_stamp();
                match store::save(&snapshot, &directory, &stamp) {
                    Ok(path) => emit!(Event::LibraryChanged(format!(
                        "copied to {}",
                        path.display()
                    ))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
                continue;
            }
            _ => {}
        }

        let Some(platform) = &platform else {
            emit!(Event::Failed(
                "the desktop is not reachable; memoweb needs an X11 session".to_string()
            ));
            continue;
        };
        let manager = manager_for(platform);

        match command {
            Command::Capture => match manager.capture() {
                Ok(snapshot) => emit!(Event::Captured(Box::new(snapshot))),
                Err(error) => emit!(Event::Failed(format!("{error}"))),
            },
            // A background look says nothing when it fails: the rows
            // simply stay as they were, offering both actions.
            Command::CheckScreen => {
                if let Ok(snapshot) = manager.capture() {
                    emit!(Event::ScreenChecked(Box::new(snapshot)));
                }
            }
            Command::CaptureToCompare => match manager.capture() {
                Ok(snapshot) => emit!(Event::CapturedToCompare(Box::new(snapshot))),
                Err(error) => emit!(Event::Failed(format!("{error}"))),
            },
            Command::CaptureAndSave(directory) => match manager.capture_and_save(&directory) {
                Ok((snapshot, path)) => emit!(Event::Saved {
                    path,
                    snapshot: Box::new(snapshot),
                }),
                Err(error) => emit!(Event::Failed(format!("{error}"))),
            },
            Command::Restore {
                snapshot,
                scope,
                config,
            } => {
                let outcome = manager.restore(&snapshot, &scope, &config, |progress| {
                    // Ignore a send failure: the window may have been closed
                    // while a long restore was still running.
                    let _ = events.send(Event::Progress(progress));
                    context.request_repaint();
                });
                match outcome {
                    Ok(report) => emit!(Event::Restored(Box::new(report))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
            }
            Command::PlanApply { snapshot } => match manager.plan_apply(&snapshot) {
                Ok(plan) => emit!(Event::ApplyPlanned(Box::new(plan))),
                Err(error) => emit!(Event::Failed(format!("{error}"))),
            },
            Command::Apply {
                snapshot,
                config,
                rescue,
            } => {
                let outcome = manager.apply(&snapshot, &config, rescue.as_deref(), |progress| {
                    let _ = events.send(Event::Progress(progress));
                    context.request_repaint();
                });
                match outcome {
                    Ok(report) => emit!(Event::Applied(Box::new(report))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
            }
            Command::CloseWindows {
                snapshot,
                scope,
                rescue,
            } => {
                let outcome =
                    manager.close_windows(&snapshot, &scope, rescue.as_deref(), |progress| {
                        let _ = events.send(Event::Progress(progress));
                        context.request_repaint();
                    });
                match outcome {
                    Ok(report) => emit!(Event::Closed(Box::new(report))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
            }
            Command::CloseAllExcept { desktop, directory } => {
                let outcome = manager.close_all_except(desktop, &directory, |progress| {
                    let _ = events.send(Event::Progress(progress));
                    context.request_repaint();
                });
                match outcome {
                    Ok(report) => emit!(Event::Closed(Box::new(report))),
                    Err(error) => emit!(Event::Failed(format!("{error}"))),
                }
            }
            Command::MergeCurrent { snapshot } => match manager.capture() {
                Ok(current) => {
                    let mut merged = *snapshot;
                    let added = merged.add_windows(current.windows);
                    emit!(Event::Merged {
                        snapshot: Box::new(merged),
                        added,
                    });
                }
                Err(error) => emit!(Event::Failed(format!("{error}"))),
            },
            // Already dealt with above, before the platform was needed.
            Command::RefreshLibrary(_)
            | Command::UpdateMetadata { .. }
            | Command::DeleteSession(_)
            | Command::SaveEdits { .. }
            | Command::SaveCopy { .. } => {}
        }
    }
}

/// Build a manager over the platform's adapters.
///
/// Cheap: it only gathers references, so it is rebuilt per command rather
/// than held across the loop, which would borrow the platform for ever.
fn manager_for(platform: &Platform) -> SessionManager<'_> {
    return SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );
}
