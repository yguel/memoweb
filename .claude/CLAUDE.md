# CLAUDE.md

Guidance for Claude Code when working in this repository.
Amend freely: this file is the project's standing instructions.

## What memoweb is

A Linux desktop application that shows, for every open browser window, which
virtual desktop it sits on and which pages its tabs hold; saves that to a dated
JSON file; restores a whole file or only some desktops; and closes every
browser window except those on one desktop, after saving.

Saved sessions form a **library**: a session can be given a name, starred as
a favourite, and edited — windows added from a fresh capture, taken out, or
left in the file but disabled so a restore skips them. Windows can be picked
in bulk and given one group each and any number of tags, both of which act
as handles for showing, enabling and restoring part of a session.

Built for X11 (GNOME Flashback, Metacity). Chrome is the supported browser.

## Language rule

**All code, comments, identifiers, documentation, commit messages and log
messages are written in English**, even when the conversation with the user is
in French. Reply to the user in the language they write in; put nothing but
English into the repository.

## Code style

Explicit returns are mandatory. Every crate root carries:

```rust
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]
```

So write `return value;`, never a bare tail expression — including inside
closures (`|x| return x + 1`) and match arms that produce a value.
`cargo clippy --fix` applies this automatically if you forget.

Other conventions:

- `cargo fmt` with the repository `rustfmt.toml` (100 columns).
- `#![warn(missing_docs)]` in library crates: every public item is documented.
- Comments explain *why*, not *what*. Prefer one good sentence to three.
- Test names are sentences describing the behaviour under test, not
  `test_foo_1`.

## Architecture rules

The separation between the core logic and the interface is the main design
constraint of this project, so that the GUI can be replaced later. It is
enforced by the crate graph, not by discipline alone:

```
  memoweb-gui (egui)        memoweb-cli
          \                      /
           +--------+   +-------+
                    v   v
                 memoweb-core          no GUI, no X11, no browser
                      ^
                      | implements ports
                memoweb-linux          X11 (EWMH) + Chrome
```

Rules, in order of importance:

1. **`memoweb-core` must never depend on a GUI toolkit or on a windowing
   system.** No `eframe`, `egui`, `winit`, `x11rb`. Its `Cargo.toml` carries a
   comment saying so. If the core seems to need the system, it needs a new
   trait in `ports.rs` instead.
2. **All access to the outside world goes through `memoweb_core::ports`**:
   `WindowManager`, `TabSource`, `BrowserLauncher`, `Clock`, `Sleeper`.
   `memoweb-linux` implements them; `memoweb_core::testing` fakes them.
3. **`memoweb-gui/src/app.rs`, `clip.rs`, `picker.rs` and `main.rs` are the
   only files allowed to mention egui.** They hold no logic: a button sends a `Command`
   to the worker and state arrives back as an `Event`. Porting to another
   toolkit should mean rewriting those files and nothing else.
4. **Long work happens on the worker thread** (`memoweb-gui/src/worker.rs`),
   which owns its own `Platform` and therefore its own X11 connection. A
   restore of a hundred windows takes minutes and must never block painting.

When adding a feature, ask first: is this a decision (core), a way of reaching
the system (linux), or a way of showing something (gui)?

## Interface conventions

Defaults for anything new on screen. Each of them was asked for once; none
should have to be asked for twice.

- **Everything shown can be copied.** Every title, address, name, path,
  count and message carries a right-click menu offering its value for the
  clipboard. That menu is built only with the helpers in
  `memoweb-gui/src/clip.rs`, so the wording is the same everywhere and a
  new widget cannot quietly leave it out.
- **Copying yields the whole value, not what is drawn.** A title elided at
  the column edge, a name shortened to fit the panel, a list of labels cut
  at `BADGE_LIMIT`: the clipboard gets the full text. That is why
  `clip::styled` takes the value apart from the text it shows.
- **Whatever is shortened is readable in full on hover.** The title, the
  address, the whole list of labels.
- **Controls keep their place.** Anything that follows a text of varying
  width sits in a column of fixed width, so the buttons line up down the
  list and no label can push them out of reach.
- **A row too wide to fit scrolls sideways, visibly.** Solid scrollbars,
  not egui's floating ones: the way to read something has to be in plain
  sight.
- **A list is picked the way a file manager picks files.** Click,
  shift-click for a run, control-click to add or drop one.

## Safety invariants

These are not preferences; breaking one loses the user's data.

- **Never write to a browser's own session files.** They are read only.
  Chrome is running and writing to them; a concurrent write corrupts the state
  it falls back on after a crash. Restoring is done by launching the browser
  with addresses on its command line.
- **Closing windows always saves first, and is abandoned if the save fails.**
  See `SessionManager::close_all_except` and the integration test
  `nothing_is_closed_when_the_snapshot_cannot_be_written`.
- **Snapshots are written to a temporary file and renamed**, so an interrupted
  save never replaces a good snapshot with a half-written one.
- **Windows are closed with `_NET_CLOSE_WINDOW`**, the request the close button
  sends, never by killing a process.

## Domain knowledge worth keeping

Things that were discovered by reading real data and are easy to get wrong:

- **Chrome offers no API for listing tabs.** The remote debugging protocol
  needs `--remote-debugging-port`, which cannot be arranged for an already
  running browser. Session files are the only source that works live.
- **Session files are SNSS**: `"SNSS"`, an `int32` version, then records of
  `uint16 size`, `uint8 id`, payload. The log is append-only and must be
  *replayed*: later commands override earlier ones, and a close command
  cancels what came before.
- **Payload shapes differ per command.** Some are `base::Pickle` (a `uint32`
  length header, fields padded to four bytes); others, such as
  `SetWindowBounds3` (id 14), are a bare sequence of `int32`. Getting this
  wrong silently yields no geometry.
- **A tab has a navigation history.** The address shown is the entry at
  `SetSelectedNavigationIndex`, not the last one written.
- **Extensions hide addresses.** Tab suspenders replace a tab's URL with
  `chrome-extension://.../...?url=<escaped>`, and viewers append the document
  to their own path. Without `url_unwrap`, a restore reopens extension pages
  instead of the user's pages. On the author's machine this affects roughly a
  third of all tabs.
- **Chrome does not know the virtual desktop**; `SetWindowWorkspace2` is empty
  under Metacity. The desktop comes from `_NET_WM_DESKTOP` via X11, which is
  why capture has to join two sources.
- **The join is by title**, because the two sources share no identifier: a
  browser names its window after its active tab. `matching.rs` scores every
  candidate pair and assigns greedily, breaking ties with geometry and list
  order. It is a heuristic; unmatched windows are reported, never dropped.
- **Stale profiles lie.** A profile closed months ago still has a session
  file. `ChromeTabSource::live_profiles` keeps only profiles written within
  `STALE_AFTER` of the freshest one; without it, phantom windows appear.
- **One launch, one window.** `google-chrome --new-window -- url1 url2` opens
  a single window with one tab per address. Verified on the real browser.
- **Restores must be paced.** A browser asked to open many windows at once
  drops some; `Config::restore_delay_ms` spaces them out.
- **A maximised window ignores a resize**, so `set_geometry` leaves the
  maximised state first and `set_state` reapplies it afterwards.
- **The snapshot format is at version 3.** Version 2 added `name`,
  `favourite` and per-window `enabled`; version 3 added per-window `group`
  and `tags`. Every one of them has a serde default, so an older file still
  loads. Keep that property: bumping the version must not strand a file the
  user saved. `tests/library.rs` and `tests/grouping.rs` pin it down.
- **A group is only the name its windows share.** There is no list of
  groups anywhere; `groups()` derives it from the windows. Clearing the
  last member dissolves the group, which is what makes the model
  impossible to leave inconsistent.
- **`enabled` is honoured in one place**, `SessionManager::restore`, next to
  the scope filter. The CLI and the GUI both go through it, so neither has
  to remember.
- **Editing a session never touches the desktop.** The library commands and
  the library half of the worker run without X11 at all: `worker.rs` handles
  them before it looks at the platform, so the GUI remains useful on a
  machine where `Platform::discover` failed.
- **A capture never lands on an open session.** `Event::Captured` is
  ignored while `source` is a `File`, because the first capture is still
  running when the library is already listed. Refresh clears `source`
  first, and asks when there are unsaved edits.
- **A plain label senses nothing.** A right-click menu needs a widget that
  senses clicks, which `ui.label` does not; `clip::clickable` draws the
  same thing with `Sense::click()`. Hanging two menus on one response does
  not work either — both claim the same popup id — so a widget gets one
  `clip::menu` call listing every value it offers.
- **Rows are laid out in fixed columns.** Allocating a column is not
  enough: a child `Ui` hands back only the space it used, so each column
  calls `set_min_width` from inside. Without it the buttons go ragged and
  a long title hides them, which is the bug that prompted the columns.

## Commands

```bash
cargo build --workspace                  # build everything
cargo test --workspace                   # unit, integration and doc tests
cargo clippy --workspace --all-targets   # must be silent
cargo fmt --all
cargo run -p memoweb-gui                 # the application
cargo run -p memoweb-cli -- diagnose     # what memoweb can see
cargo run -p memoweb-cli -- list         # windows and tabs, as text
cargo run -p memoweb-cli -- sessions     # the library, favourites first
cargo doc --workspace --no-deps --open   # API documentation
```

The Sphinx manual lives in `doc/`; build it with `make -C doc html`.

## Testing conventions

- Unit tests sit in a `mod tests` beside the code they test.
- Integration tests in `crates/memoweb-core/tests/` drive `SessionManager`
  against the fakes in `memoweb_core::testing`. That is where behaviour is
  pinned down: what a capture joins, what a restore reopens, and that a close
  cannot happen without a save.
- Session files for tests are built byte by byte with
  `memoweb_core::snss::builder`, never copied from a real profile, so the
  tests do not depend on the machine they run on.
- No test may need a display server, a browser, or the network.

## Things deliberately not done

- **Wayland is not supported.** A Wayland client may not enumerate or move
  other applications' windows. `X11WindowManager::connect` fails with a clear
  message rather than pretending.
- **Firefox is declared in the model but has no `TabSource` yet.** Its session
  lives in `sessionstore-backups/recovery.jsonlz4` (mozLz4: an `mozLz40\0`
  magic, then an LZ4 block). Adding it means one new implementation of
  `TabSource` and no change to the core.
- **Tab order within a restored window is the capture order**; the browser is
  not asked to restore scroll position or form state.

## Minimum supported Rust

1.95, required by `eframe` 0.38. The core itself needs far less; the floor
comes from the GUI. Cargo resolves versions against the lowest `rust-version`
in the workspace, so lowering it would silently pin an older egui.
