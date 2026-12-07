//! Platform-independent core of **memoweb**, a browser session manager.
//!
//! This crate holds everything that can be decided without touching the
//! screen: the snapshot data model, the decoding of Chromium session files,
//! the recovery of addresses hidden by extensions, the pairing of browser
//! windows with windows on screen, and the capture, restore and close
//! operations themselves.
//!
//! # Architecture
//!
//! The crate depends on no graphical toolkit and on no windowing system. It
//! reaches the outside world only through the traits in [`ports`]:
//!
//! ```text
//!   memoweb-gui   (egui)        memoweb-cli
//!          \                      /
//!           +--------+   +-------+
//!                    v   v
//!                 memoweb-core          <- this crate: no GUI, no X11
//!                      ^
//!                      | implements ports
//!                memoweb-linux          <- X11 (EWMH) and Chrome
//! ```
//!
//! Replacing the interface, or adding Wayland or another browser, means
//! writing a new crate around this one and changing nothing inside it. That
//! separation is a rule of the project, not an accident: see `CLAUDE.md`.
//!
//! # Where the data comes from
//!
//! Two sources are joined, because neither is sufficient on its own. A browser
//! knows its tabs but not which virtual desktop a window sits on; the window
//! manager knows the desktop but sees a window as a single title. See
//! [`matching`] for how the two are paired, and [`snss`] for how Chrome's
//! session files are read. [`reconcile`] goes the other way, working out
//! what to open and what to close for the screen to match a saved session.

// This project requires explicit `return` on every value-returning expression.
// See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]
#![warn(missing_docs)]

pub mod compare;
pub mod config;
pub mod matching;
pub mod model;
pub mod ports;
pub mod reconcile;
pub mod service;
pub mod snss;
pub mod store;
pub mod testing;
pub mod url_unwrap;

pub use config::Config;
pub use model::{
    Browser, BrowserWindow, Desktop, Geometry, SessionSnapshot, Tab, WindowOrigin, WindowState,
    FORMAT_VERSION,
};
pub use reconcile::Plan;
pub use service::{
    ApplyReport, CloseReport, Progress, RestoreReport, RestoreScope, ServiceError, SessionManager,
    WindowOutcome,
};
