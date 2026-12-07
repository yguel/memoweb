============================
Limitations and what is next
============================

Each limitation below is a deliberate boundary, with what it would take to
move it.

X11 only
========

memoweb lists windows, reads which desktop each sits on, and moves and closes
them. Under X11 these are ordinary operations, published by the window
manager as properties on the root window and on each window, the same ones
``wmctrl`` uses.

Wayland removes them on purpose: a client may not enumerate, inspect or move
the windows of other applications. There is no flag to turn that back on. So
``memoweb`` does not pretend: it reports that the desktop cannot be reached
and still lets you open and read saved snapshots.

**What it would take.** A ``WindowManager`` implementation per compositor,
using whatever private interface that compositor exposes: the GNOME Shell
D-Bus ``Eval`` interface (disabled outside developer mode), KWin's scripting
interface, or the wlroots foreign-toplevel protocol. Each covers one
compositor and some cannot move a window at all. The core would not change.

Chrome only
===========

Chrome and Chromium are read today. Firefox is already in the data model but
has no reader.

**What it would take.** Firefox keeps its session in
``sessionstore-backups/recovery.jsonlz4``, which is JSON compressed with
mozLz4: the bytes ``mozLz40\0``, then a little-endian ``uint32`` of the
decompressed size, then a raw LZ4 block. Once decompressed it is plain JSON
with windows, tabs and each tab's history index, and it even carries window
geometry. That is one new implementation of ``TabSource`` in
``memoweb-linux`` and no change at all to the core.

The one wrinkle on this machine is that Firefox is installed as a Snap, so
its profile lives under ``~/snap/firefox/common/.mozilla/firefox/`` rather
than ``~/.mozilla/firefox/``. Both paths would have to be tried.

Matching is a heuristic
=======================

Windows are paired between the browser and the screen by title, because the
two sources share no identifier. It works, but it can be wrong when several
windows share a title and one of them has moved since the session file was
written.

**What it would take.** Nothing short of a browser extension. An extension
with a native messaging host could report Chrome's own window identifiers,
which could then be matched exactly against ``_NET_WM_PID`` and window
properties. That would also allow restoring tabs into an existing window
rather than a new one. The price is installing an unpacked extension and
keeping it working.

What is not captured
====================

A snapshot holds addresses, titles, order, the active tab, pinned state,
geometry and desktop. It does not hold scroll position, form contents,
session cookies, tab groups, or the back and forward history of each tab.
Reopening is a fresh load of the page.

Tab groups are visible in the session file and could be added; the rest
cannot be restored through the command line and would need an extension.

Several browser profiles
========================

Profiles that look like they belong to a running browser are read together.
A profile is considered closed when its session file was last written more
than half an hour before the freshest one, which keeps months-old profiles
from inventing windows that are not open anywhere.

The consequence is a corner case: a profile genuinely left open and untouched
for more than half an hour, while another profile is actively used, may be
skipped. Pressing **Refresh** after touching that profile brings it back.
