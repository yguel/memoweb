//! memoweb: see, save and restore the browser windows of every desktop.
//!
//! This binary only starts the window. Everything it can do lives in
//! [`memoweb_core`], reached through the adapters in `memoweb_linux`; see
//! `CLAUDE.md` for why the separation is strict.

// This project requires explicit `return` on every value-returning expression.
// See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

mod app;
mod clip;
mod picker;
mod worker;

use app::MemowebApp;

/// Size the window opens at, wide enough for a long address to be readable.
const INITIAL_SIZE: [f32; 2] = [1280.0, 820.0];

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(INITIAL_SIZE)
            .with_min_inner_size([860.0, 520.0])
            .with_title("memoweb"),
        ..Default::default()
    };

    return eframe::run_native(
        "memoweb",
        options,
        Box::new(|creation| {
            return Ok(Box::new(MemowebApp::new(&creation.egui_ctx)));
        }),
    );
}
