============
Architecture
============

The shape of the program
========================

memoweb is a Cargo workspace of four crates. The split is not decoration: it
is what keeps the interface replaceable, and the compiler enforces it.

.. code-block:: text

     memoweb-gui (egui)        memoweb-cli
             \                      /
              +--------+   +-------+
                       v   v
                    memoweb-core        no GUI, no X11, no browser
                         ^
                         | implements ports
                   memoweb-linux        X11 (EWMH) + Chrome

``memoweb-core``
   Every decision the program makes: the data model, the decoding of session
   files, the recovery of hidden addresses, the pairing of windows, and the
   capture, restore and close operations. It depends on no graphical toolkit
   and on no windowing system. If it ever seems to need one, what it actually
   needs is a new trait.

``memoweb-linux``
   Every assumption about the host: talking to the window manager over X11,
   finding Chrome's profiles, reading its session files, starting it again.

``memoweb-gui``
   The window, drawn with ``egui``. Three files, no logic.

``memoweb-cli``
   The same operations as text.

Ports
=====

The core reaches the outside world only through traits, gathered in
``memoweb_core::ports``:

.. list-table::
   :header-rows: 1
   :widths: 28 72

   * - Trait
     - What it provides
   * - ``WindowManager``
     - List the desktops and the windows; move, resize and close a window.
   * - ``TabSource``
     - The windows and tabs one browser currently has open.
   * - ``BrowserLauncher``
     - Open a new browser window holding a list of addresses.
   * - ``Clock``
     - The current time, so snapshots are reproducible in tests.
   * - ``Sleeper``
     - Pauses, so a restore can be tested without waiting for it.

``memoweb-linux`` implements them against the real system;
``memoweb_core::testing`` implements them in memory. That is why the
behaviour that matters most, such as *a close must never happen without a
save*, can be stated as a test that runs in microseconds with no display
server and no browser.

Replacing the interface
=======================

Only ``memoweb-gui/src/app.rs``, ``picker.rs`` and ``main.rs`` mention
``egui``. They hold no logic: a button sends a ``Command`` to the worker
thread and new state arrives as an ``Event``. Porting memoweb to GTK, Qt,
Slint or anything else means rewriting those three files and touching
nothing else.

The worker thread
=================

Capturing reads a multi-megabyte session file and queries every window;
restoring opens windows one at a time and can run for minutes. Neither may
happen on the thread that paints the window, so both run on a worker that
owns its own ``Platform``, X11 connection included. Nothing is shared
between the two threads except two channels, so no locking is involved.

How a capture works
===================

Capture joins two sources that share no identifier.

.. code-block:: text

   Chrome session file            Window manager (X11)
   -------------------            --------------------
   windows, tabs, addresses       window id, title,
   titles, geometry               desktop, geometry
            \                            /
             \                          /
              +--- matched by title ---+
                         |
                   SessionSnapshot

The browser knows its tabs but not which virtual desktop a window sits on:
under Metacity, Chrome's own workspace field is empty. The window manager
knows the desktop but sees a window as a single title.

The only usable bridge is that a browser names its window after its active
tab. ``matching.rs`` scores every candidate pair — an exact title match
counts most, a long shared prefix less, and matching geometry adds a
bonus — then assigns greedily from the best score down, breaking remaining
ties by position in each list, which is close to creation order in both. On
the machine this was written for, 121 of 121 windows pair correctly.

It remains a heuristic. A window that cannot be paired is reported with the
reason rather than dropped.

Why the browser is not asked directly
=====================================

Chrome offers no interface for listing its open tabs. Its remote debugging
protocol would, but only to a browser started with
``--remote-debugging-port``, which cannot be arranged for a browser that is
already running and which would mean asking you to restart with a flag that
also weakens the browser's isolation.

The session files Chrome keeps for crash recovery are therefore the only
source that works on a live browser without reconfiguring it. They are an
internal format and may change between Chrome releases; the decoder is built
to survive that, ignoring commands it does not recognise and stopping
cleanly at a half-written one.

Why the session files are never written
=======================================

It would be tempting to restore a layout by writing Chrome's session file
directly. memoweb never does, and never should.

Chrome is running and appending to that file. A second writer races with it,
and the file is what Chrome falls back on after a crash: corrupting it turns
a crash into the loss of every window. Restoring is therefore done the way a
user would, by launching the browser with addresses on its command line.

Safety rules
============

Three rules are built into the core and covered by tests.

**A close is always preceded by a save, and abandoned if the save fails.**
The snapshot is the only way back, so closing without one is never allowed.

**A snapshot is written to a temporary file and then renamed.** The rename
is atomic on a POSIX filesystem, so an interrupted save can never replace a
good snapshot with half a file.

**Windows are closed with** ``_NET_CLOSE_WINDOW``, the same polite request
the close button sends, so the browser saves its own state. No process is
ever killed.
