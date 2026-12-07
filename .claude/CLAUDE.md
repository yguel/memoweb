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
left in the file but disabled so a restore skips them. A session can also be
*applied*: the screen is made to match it, opening what is missing and
closing what it does not hold. Windows can be picked in bulk and given one
group each and any number of tags, both of which act as handles for showing,
enabling and restoring part of a session.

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
- **Closing windows saves first, and is abandoned if the save fails.**
  See `SessionManager::close_all_except` and the integration test
  `nothing_is_closed_when_the_snapshot_cannot_be_written`. `apply` and
  `close_windows` take `rescue: Option<&Path>`, and `None` — the user
  ticking the copy off in the dialogue — is the one way to do without it.
  The default is on, in both front ends, and `close_all_except` has no such
  option: it closes almost everything, sight unseen.
- **The copy is not a session.** It goes to `Config::rescue_directory()`,
  `rescue/` inside the save folder, which `store::list` does not reach.
  Writing it into the library would bury the sessions the user curates
  under one file per close — which is exactly what happened before.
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
- **A cold start reopens the browser's own session.** If no browser window
  is on screen, the first launch *starts* the browser, which then restores
  everything it had open before, on top of the selection. It looks exactly
  like a restore that ignored its scope, and it is not one. Nothing can be
  done about it from outside the browser, so `RestoreReport` carries
  `browser_was_running` and both front ends say so.
- **`apply` therefore starts the browser before it compares.** With nothing
  on screen there is nothing to close, so a plan made first would close
  nothing and the browser would then put its whole session back. It opens
  one window of the session, waits for the window count to stop changing
  (`wait_until_the_browser_settles`, stability rather than a fixed delay),
  and only then compares. `Plan::cold_start` says the counts in a dry run
  cannot mean anything yet.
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
- **Restoring adds; applying also takes away.** `SessionManager::restore`
  only opens windows. `apply` opens what is missing and closes the browser
  windows the session does not hold, and `close_windows` closes a chosen
  few. What they decide is worked out in `reconcile.rs`, which touches
  nothing: the service acts on its `Plan`.
- **The screen and a session are compared by their addresses.** They share
  no identifier — one was captured months ago — so two windows count as the
  same when they share half their addresses or more (`reconcile::overlap`).
  Titles are no use here: a window is named after its active tab, so it
  changes name when the user switches tab.
- **Two sessions are compared the same way as a session and the screen.**
  `compare.rs` pairs them with `reconcile::pair`, because the problem is the
  same one: no shared identifier, so the addresses decide. It returns a
  reading of the two, decides nothing and writes nothing;
  `SessionSnapshot::take_windows` is what acts on it.
- **Taking windows across copies them.** memoweb never writes to the session
  a comparison reads: only the session being edited changes, and only in
  memory until the user saves. A window that comes across is renumbered,
  switched on and marked `SessionFileOnly`, and the name of its desktop is
  carried over with it. `tests/comparing.rs` pins it down.
- **Selecting is not switching on.** `picked` is interface state, thrown
  away when the session is replaced; `enabled` is a field of the file.
  A row therefore carries exactly one tick box, the one for `enabled`;
  being selected is shown by the title being lit. Two boxes side by side
  were tried and could not be told apart. Everything the `Selection` menu
  offers acts on `picked` and writes to `enabled` or to the windows, never
  the other way round.
- **Selection is made by clicks alone**, plain, shift and control, through
  `click_window`. Dragging the pointer across rows was tried and removed:
  a row that moves under a held button selects whatever slides beneath it,
  and there is no reading of the pointer that makes that safe.
- **The actions live in a menu, not in a bar that appears.** A row of
  buttons that only exists once something is selected is a row nobody finds.
  `Selection` collects what the menu was asked for and `act_on_selection`
  carries it out afterwards, because the menu borrows the interface it has
  to change.
- **Moving a window to a desktop edits the record, not the screen.**
  `set_windows_desktop` says where a restore will reopen it. Nothing on the
  desktop moves, and the interface says so where the control sits.
- **Undo keeps whole snapshots, not commands.** `MemowebApp::remember`
  clones the session before each edit, thirty deep. A session is small
  enough to copy, and a copy cannot disagree with what it undoes — a command
  that has to invert itself can. Undo covers the session only: it never
  reaches the desktop.
- **A window memoweb could not read is never closed.** A browser window
  absent from the browser's own session data is counted as `unreadable` and
  left alone. Closing what we cannot describe would lose it for good.
- **`native_id` is the only field never written to a file.** It carries the
  window manager's identifier through a live capture so the interface can
  close exactly the window that was picked; it means nothing once the
  window is gone, hence `#[serde(skip)]`.
- **The file is the authority for a session's name and star.** The
  interface holds a copy of both from the moment a session is opened, and a
  rename made from the library list in the meantime would be undone by the
  next edit. `store::save_edits` re-reads them and keeps them; only the
  windows come from memory. `tests/library.rs` pins it down.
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
- **A tooltip hides what is under it from `contains_pointer`.** egui's
  tooltip is a layer above the panel, placed under the pointer, so a widget
  it covers reports no pointer at all. Anything that has to track the
  pointer across rows carrying hover text must hit test by hand, against
  `interact_pos` and the row's rect clipped to the scroll area — which is
  one of the reasons nothing does.
- **A comparison is drawn with neither side privileged.** The sides differ
  only by the 🖵 on whichever is a live capture; `compare::lines` lays them
  out as a diff does, paired windows on one line and a difference alone on
  its own, grouped by desktop. Colour carries the meaning: grey for what
  both hold, the warning colour for what only one does.
- **A row offers only the action that applies**, and the two are exclusive.
  `MemowebApp::on_screen` answers `Yes`, `No` or `Unknown`: `native_id`
  settles it, a live capture settles it, and otherwise the last background
  look at the screen does. `Unknown` is drawn with both buttons rather than
  guessed at.
- **The look at the screen is never waited for.** `Command::CheckScreen`
  sets no `busy`, blocks no button and shows no spinner: the list is drawn
  before the answer and settles when `Event::ScreenChecked` lands. It is
  asked for when a session is opened and after anything memoweb does to the
  desktop. Do not promote it to a busy operation to make the rows right
  sooner — a window that cannot be used while it reads is the thing this
  replaced.
- **`open_now` is meaningless until `screen_checked`.** An empty set before
  the answer arrives would read as "none of them are open", which is the
  opposite of not knowing.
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
cargo run -p memoweb-cli -- apply S.json --dry-run  # what applying would change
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
