//! Linux adapters for **memoweb**.
//!
//! This crate implements the traits of [`memoweb_core::ports`] against the
//! real system: X11 with the EWMH conventions for the desktops and the
//! windows, and Chrome's own session files for the tabs. It holds every
//! assumption about the host, which is what keeps
//! [`memoweb_core`] portable.
//!
//! It contains no user interface. The graphical and command line front ends
//! both build their collaborators from here and then speak only to
//! [`memoweb_core::service::SessionManager`].
//!
//! # Platform support
//!
//! X11 only. Under Wayland an application is not allowed to enumerate or move
//! the windows of other applications, so [`x11::X11WindowManager::connect`]
//! fails there with a clear message rather than pretending to work.

// This project requires explicit `return` on every value-returning expression.
// See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]
#![warn(missing_docs)]

pub mod chrome;
pub mod system;
pub mod x11;

use std::path::Path;

use memoweb_core::model::Browser;
use memoweb_core::ports::PortResult;

pub use chrome::{ChromeProfile, ChromeTabSource, CommandLineLauncher};
pub use system::{Locations, SystemClock, ThreadSleeper};
pub use x11::X11WindowManager;

/// Everything the core needs on this platform, built and ready to use.
///
/// Held by a front end for the life of the program; it owns the X11
/// connection, so it must not be rebuilt on every refresh.
pub struct Platform {
    /// The window manager, reached over X11.
    pub window_manager: X11WindowManager,
    /// One tab source per browser family we found on disk.
    pub tab_sources: Vec<ChromeTabSource>,
    /// Starts browsers when restoring.
    pub launcher: CommandLineLauncher,
    /// The system clock.
    pub clock: SystemClock,
    /// Real pauses.
    pub sleeper: ThreadSleeper,
    /// Standard file locations.
    pub locations: Locations,
}

impl Platform {
    /// Connect to the display and locate the browser profiles.
    pub fn discover() -> PortResult<Self> {
        let locations = Locations::discover();
        let window_manager = X11WindowManager::connect()?;

        // Keep only the browsers that actually have something to read, so the
        // interface does not report failures for a browser that is not
        // installed.
        let tab_sources = [Browser::Chrome, Browser::Chromium]
            .into_iter()
            .map(|browser| return ChromeTabSource::discover(browser, &locations.home))
            .filter(|source| return source.is_available())
            .collect();

        return Ok(Self {
            window_manager,
            tab_sources,
            launcher: CommandLineLauncher::new(),
            clock: SystemClock,
            sleeper: ThreadSleeper,
            locations,
        });
    }

    /// The tab sources as trait objects, in the shape the core expects.
    pub fn sources(&self) -> Vec<&dyn memoweb_core::ports::TabSource> {
        return self
            .tab_sources
            .iter()
            .map(|source| return source as &dyn memoweb_core::ports::TabSource)
            .collect();
    }

    /// Whether any browser session could be read at all.
    pub fn has_browser(&self) -> bool {
        return !self.tab_sources.is_empty();
    }

    /// Names of the browsers found, for a message in the interface.
    pub fn browser_labels(&self) -> Vec<&'static str> {
        return self
            .tab_sources
            .iter()
            .map(|source| {
                use memoweb_core::ports::TabSource as _;
                return source.browser().label();
            })
            .collect();
    }
}

/// Locate the Chrome profiles under `home`, for diagnostics.
pub fn chrome_profiles(home: &Path) -> Vec<ChromeProfile> {
    return chrome::profile_roots(Browser::Chrome, home)
        .iter()
        .flat_map(|root| return ChromeProfile::discover(root))
        .collect();
}
