===========
Development
===========

Getting around
==============

.. code-block:: text

   memoweb/
   ├── CLAUDE.md                  standing instructions for the project
   ├── Cargo.toml                 the workspace
   ├── rustfmt.toml, clippy.toml  formatting and lint settings
   ├── crates/
   │   ├── memoweb-core/          decisions: no GUI, no X11
   │   │   ├── src/
   │   │   │   ├── model.rs       the snapshot, and what JSON it becomes
   │   │   │   ├── snss/          decoding Chrome session files
   │   │   │   ├── url_unwrap.rs  recovering addresses hidden by extensions
   │   │   │   ├── matching.rs    pairing browser windows with screen windows
   │   │   │   ├── ports.rs       the traits the core needs from outside
   │   │   │   ├── service.rs     capture, restore, close
   │   │   │   ├── store.rs       reading and writing snapshot files
   │   │   │   ├── config.rs      settings
   │   │   │   └── testing.rs     in-memory fakes of the ports
   │   │   └── tests/             behaviour, driven through the fakes
   │   ├── memoweb-linux/         X11 and Chrome
   │   ├── memoweb-gui/           the window, in egui
   │   └── memoweb-cli/           the same operations as text
   └── doc/                       this manual

Everyday commands
=================

.. code-block:: console

   $ cargo build --workspace
   $ cargo test --workspace
   $ cargo clippy --workspace --all-targets   # must print nothing
   $ cargo fmt --all
   $ cargo doc --workspace --no-deps --open
   $ make -C doc html

Code style
==========

**Explicit returns are mandatory.** Every crate root carries:

.. code-block:: rust

   #![deny(clippy::implicit_return)]
   #![allow(clippy::needless_return)]
   #![allow(unused_braces)]

So write ``return value;`` rather than a bare trailing expression, including
inside closures and in match arms that produce a value. ``cargo clippy --fix``
applies this for you.

Library crates also carry ``#![warn(missing_docs)]``: every public item is
documented.

**Everything in the repository is written in English** — code, comments,
documentation, commit messages — whatever language the discussion happens in.

Where a change belongs
======================

Ask which of three things it is:

*A decision* — what to capture, what to reopen, when to refuse — belongs in
``memoweb-core``.

*A way of reaching the system* — another window manager, another browser,
another way of starting one — belongs in ``memoweb-linux``, as an
implementation of a port.

*A way of showing something* belongs in ``memoweb-gui``.

The core must never gain a dependency on a toolkit or a windowing system. If
it appears to need one, it needs a new trait in ``ports.rs`` instead.

Testing
=======

Three layers, none of which needs a display, a browser, or the network:

**Unit tests** sit beside the code, in a ``mod tests``.

**Format tests** build Chrome session files byte by byte with
``memoweb_core::snss::builder`` rather than copying one from a real profile,
so they document the format and do not depend on the machine.

**Behaviour tests** in ``crates/memoweb-core/tests/service.rs`` drive
``SessionManager`` against the fakes in ``memoweb_core::testing``. This is
where the rules that matter are pinned down, for example:

.. code-block:: rust

   #[test]
   fn nothing_is_closed_when_the_snapshot_cannot_be_written() {
       // ...
       assert!(
           windows.closed.borrow().is_empty(),
           "a failed save must cancel the close entirely"
       );
   }

Name a test after the behaviour it describes, as a sentence. When a test
fails, its name should say what broke.

Adding a browser
================

#. Add a variant to ``Browser`` in ``model.rs``, with its command name and
   the suffix it puts in window titles.
#. Implement ``TabSource`` for it in ``memoweb-linux``.
#. Teach ``x11::browser_from_wm_class`` to recognise its windows.
#. Add it to the list in ``Platform::discover``.

Nothing in ``memoweb-core`` should need to change. If it does, the boundary
has been crossed somewhere.

Debugging
=========

``memoweb-cli diagnose`` reports what memoweb can see. For more detail:

.. code-block:: console

   $ RUST_LOG=debug cargo run -p memoweb-cli -- list

To inspect the raw window properties memoweb reads:

.. code-block:: console

   $ xprop -root _NET_CLIENT_LIST _NET_DESKTOP_NAMES _NET_CURRENT_DESKTOP
   $ xprop -id <window> _NET_WM_DESKTOP _NET_WM_NAME WM_CLASS
