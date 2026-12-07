=======
memoweb
=======

**Remember where your browsing lives.**

memoweb shows, for every open browser window, which virtual desktop it sits
on and which pages its tabs hold. It saves that to a dated JSON file,
restores a whole file or only the desktops you choose, and can close every
browser window except those on one desktop — after saving.

It was written for a working habit that no browser supports well: dozens of
windows spread across named virtual desktops, each desktop a subject. Closing
that loses it. memoweb writes it down first.

.. image:: doc/_static/screenshot.png
   :alt: The memoweb window, showing windows grouped by desktop
   :width: 100%

Status
======

Working and in use. On the machine it was written for it captures 121 windows
and 523 tabs across 14 named desktops, pairs every one of them with its
desktop, and recovers 150 addresses that a tab-suspender extension had
hidden.

Requirements
============

- Linux with an **X11** session and an EWMH-compliant window manager
  (Metacity, Mutter, Xfwm, KWin, i3, …)
- **Rust 1.95** or newer
- **Google Chrome** or Chromium

No GTK or Qt development package is needed. The interface is drawn with
``egui``, and even the file chooser is drawn by memoweb itself, so the build
has no system dependency beyond X11 itself.

Install
=======

.. code-block:: console

   $ cd memoweb
   $ cargo build --release

This produces two self-contained programs:

- ``target/release/memoweb`` — the application
- ``target/release/memoweb-cli`` — the same operations as text

Check what memoweb can see before anything else:

.. code-block:: console

   $ ./target/release/memoweb-cli diagnose
   x11                   connected
   browsers              ["Google Chrome"]
   windows               121 (121 matched, 0 session only, 0 on screen only)
   tabs                  523
   recovered addresses   150

Use
===

Graphically
-----------

.. code-block:: console

   $ ./target/release/memoweb

- **Save snapshot** writes the current state to
  ``memoweb-20261205-124233.json``. Files accumulate; a save never overwrites
  an earlier one.
- Tick desktops on the left, then **Restore selected desktops**, to pick up
  one subject again without reopening everything.
- **Save and close the rest** keeps one desktop and closes the others — but
  only once the snapshot has been written. If the save fails, nothing closes.

Saved sessions pile up, and a dated file name says when you saved, never
what. So the **Sessions** list lets you name one — *Robotics reading* rather
than *memoweb-20261205-133038* — and star the two or three you keep coming
back to, which pins them to the top.

Click a session to work on it. Each window gains a tick box: untick one and
it stays on record but is skipped when restoring, so a layout you reuse can
be trimmed to what you need today and put back tomorrow. **Add current
windows** appends what is open now, letting a session grow over several
sittings. Nothing here touches your desktop — you are editing the record of
a layout, not the windows you have open.

A hundred windows is unusable as a flat list, so they can be selected the
way a file manager selects files — click, shift-click for a run,
control-click to add or drop — and then, from the **Selection** menu,
switched on, off or over, sent to another desktop, removed, or given a
**group** (one per window: *Robotics reading*) or a **tag** (as many as you
like: *today*).
Both appear in the left panel and act as handles: show only those windows,
switch them all off, or reopen just that group. **Ctrl-Z** undoes any of it.

**Compare…** lays another session beside the one you are editing — what is on
screen now, or a second file — side by side and desktop by desktop, the way a
diff lays out two versions of one file: what both hold in grey, what only one
holds in colour. Tick what is missing and take it across; the session you
read from is left exactly as it was.

**Match the screen to this session** goes further than restoring: it opens
every switched-on window that is not open *and* closes the browser windows
the session does not hold, after saving what was there. A window already
holding what the session asks for is left exactly as it is. Picked windows
can also be closed on their own, under the same save-first rule.

Any text on screen is one right-click away from the clipboard: a title, an
address, every address on a desktop at once. What you get is the whole
value, never the shortened form the column had room for.

From the command line
---------------------

.. code-block:: console

   $ memoweb-cli list                                    # what is open now
   $ memoweb-cli save ~/sessions                         # capture to a folder
   $ memoweb-cli restore snap.json --desktops 5,9 --dry-run
   $ memoweb-cli restore snap.json --desktops 5,9
   $ memoweb-cli close-all-except 10

   $ memoweb-cli sessions                                # the library
   $ memoweb-cli name snap.json "Robotics reading"
   $ memoweb-cli favourite snap.json
   $ memoweb-cli windows snap.json --disable 3,7         # keep, do not reopen
   $ memoweb-cli group snap.json Reading --windows 1,2,5
   $ memoweb-cli tag snap.json today --windows group:Reading
   $ memoweb-cli restore snap.json --windows tag:today
   $ memoweb-cli apply snap.json --dry-run                # what it would change
   $ memoweb-cli close snap.json --windows tag:later      # saves first

The library commands touch only the files, so they need neither X11 nor a
browser.

How it works
============

Two sources have to be joined, because neither is enough on its own.

Chrome offers no interface for listing open tabs: its remote debugging
protocol only answers a browser started with ``--remote-debugging-port``,
which cannot be arranged for a browser already running. So memoweb reads the
session files Chrome keeps for crash recovery. Those know the tabs, but not
which virtual desktop a window sits on.

The window manager knows the desktop, through the usual EWMH properties, but
sees each window as a single title.

The bridge is that a browser names its window after its active tab. memoweb
scores every candidate pair of browser window and screen window, and assigns
them greedily, breaking ties by geometry and creation order. Windows that
cannot be paired are reported, never silently dropped.

One detail matters more than it sounds: **tab suspenders hide the real
address**, replacing it with ``chrome-extension://…?url=…``. Without
recovering it, a restore would reopen extension placeholder pages instead of
your pages. On the author's machine that is roughly a third of all tabs.

Safety
======

- Browser session files are **only ever read**. Chrome is writing to them,
  and they are what it falls back on after a crash; a second writer could
  destroy a session rather than save it. Restoring happens by launching the
  browser with addresses on its command line.
- Closing **always saves first**, and is abandoned entirely if the save
  fails.
- Snapshots are written to a temporary file and renamed, so an interrupted
  save cannot replace a good snapshot with half a file.
- Windows are closed with ``_NET_CLOSE_WINDOW``, the request the close button
  sends. No process is ever killed.

Project layout
==============

.. code-block:: text

   memoweb-gui (egui)        memoweb-cli
           \                      /
            +--------+   +-------+
                     v   v
                  memoweb-core        no GUI, no X11, no browser
                       ^
                       | implements ports
                 memoweb-linux        X11 (EWMH) + Chrome

The core holds every decision and depends on no toolkit and no windowing
system; it reaches the outside world only through traits. Replacing the
interface means rewriting three files in ``memoweb-gui`` and nothing else.
Adding Firefox, or a Wayland compositor, means one new implementation of a
trait in ``memoweb-linux`` and no change to the core.

Limitations
===========

- **X11 only.** Wayland forbids a client from listing or moving other
  applications' windows, by design. memoweb says so plainly rather than
  pretending.
- **Chrome only** for now. Firefox is in the data model; its
  ``recovery.jsonlz4`` reader is not written yet.
- Scroll position, form contents and per-tab history are not captured.

See ``doc/limitations.rst`` for what each would take.

Development
===========

.. code-block:: console

   $ cargo test --workspace                   # ~100 tests, no display needed
   $ cargo clippy --workspace --all-targets   # must print nothing
   $ cargo fmt --all
   $ make -C doc html                         # the manual

Explicit ``return`` is mandatory throughout, enforced by
``#![deny(clippy::implicit_return)]``. Everything in the repository is written
in English. ``CLAUDE.md`` holds the full conventions, and ``doc/`` the manual.

Documentation
=============

.. code-block:: console

   $ python3 -m pip install -r doc/requirements.txt
   $ make -C doc html
   $ xdg-open doc/_build/html/index.html

License
=======

MIT
