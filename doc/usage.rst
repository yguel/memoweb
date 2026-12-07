=====
Usage
=====

The window
==========

The interface has four areas:

**The toolbar**
   *Refresh* looks at the desktops and the browsers again. *Save snapshot*
   writes the current state to a dated file. *Open snapshot* loads one back.
   *Settings* opens the preferences. The *Filter* box narrows the list to the
   windows holding a matching address or title.

**The desktops panel, on the left**
   One row per virtual desktop, with its name, how many browser windows sit
   on it and how many tabs those hold. The tick boxes choose which desktops a
   restore applies to. The desktop you are looking at is marked ``▶``.

**The window list, in the middle**
   Windows grouped by desktop. The button on the left of each window shows
   how many tabs it has and expands them. A tab title is a link: clicking it
   opens that page in your default browser.

**The status area, at the bottom**
   Where the current view came from, a count of what was found, and a log of
   what memoweb has done.

Saving
======

Press **Save snapshot**. memoweb captures the current state and writes it to
a file named after the moment of capture, for example::

   memoweb-20261205-124233.json

inside the save folder, which you can change in :doc:`configuration`. Files
accumulate: a save never overwrites an earlier one, so you can go back to any
previous state.

The name sorts chronologically as text, so an alphabetical listing is also a
listing by date.

The session library
===================

The **Sessions** list at the top of the left panel shows every session in the
save folder. Favourites come first, then the rest by date, most recent first.
Each line gives the session's name, how many of its windows are enabled, and
how many it holds in all.

Naming a session
----------------

A dated file name tells you when you saved, never what you saved. Give a
session a name with the pencil button and the list shows *Robotics reading*
instead of *memoweb-20261205-124233*.

The name is stored inside the file; the file itself keeps its dated name, so
naming never moves or renames anything on disk. Clearing the name brings the
date back.

Keeping one at hand
-------------------

The star marks a session as a favourite, which pins it to the top of the
list. It is meant for the two or three layouts you return to — a teaching
week, a paper you are writing — among the dozens of snapshots that accumulate
behind them.

Working on a saved session
--------------------------

Click a session's name to open it. A second toolbar row appears, naming what
you are editing, and the window list gains a tick box for each window:

- **Untick a window** and it stays in the file but is skipped when restoring.
  This is the useful operation on a session you reuse: keep the layout,
  silence the three windows you are done with, restore the rest. Ticking it
  again brings it back. **Enable all** and **Disable all** inside a desktop's
  group do the same for every window there at once.
- **The bin button** takes a window out of the session for good.
- **Add current windows** captures what is open now and appends it to the
  session, so a layout can be grown over several sittings rather than
  captured in one go. Windows are renumbered, and any desktop name the
  capture knows that the session does not is added.

Changes are held in memory and the row shows **• unsaved** until you press
**Save changes**, which writes the session back over its own file. Opening
another session, or pressing **Refresh**, while changes are pending asks
first.

Nothing here touches your desktop: editing a session edits a record of a
layout, not the windows you have open.

Picking several windows
-----------------------

Most of what you want to do to a session you want to do to a dozen windows
at once, so the list picks like a file manager:

- **Click** a window to pick it alone. Clicking the only picked window
  unpicks it.
- **Shift-click** picks everything from the last window you clicked to this
  one, in the order the list shows them.
- **Control-click** adds a window to the picking, or drops it if it was
  already in.

**Pick all shown** takes everything the filter leaves on screen, which is
how a whole desktop, group or tag is picked in one go. The bar above the
list then acts on all of them: enable, disable, group, tag, or reopen just
those windows.

Groups and tags
---------------

A session of a hundred windows is unusable as a flat list, and the desktop
it was captured on is not always the division that matters afterwards.

- A **group** names a part of the session: *Robotics reading*, *Teaching
  week 3*. A window belongs to one group at a time, so putting it in another
  moves it.
- A **tag** is a free label, and a window carries as many as you like. Tags
  cut across groups: *today* can mark two windows of one group and three of
  another.

Pick the windows, then **▣ Group…** or **🔖 Tag…**. Names already used in the
session are offered as buttons rather than retyped, which is what keeps
*Reading* from quietly becoming *reading*.

Both appear in the left panel with their counts, and each row carries two
buttons: **✔** enables every window in it and **✖** disables them all.
Clicking the name itself shows only those windows, which is the quick way to
work on one subject; click it again, or use **✖ show everything**, to come
back.

A group is nothing but the name its windows share, so taking its last window
out dissolves it. Nothing is lost when that happens: the windows stay.

Reading a long title
--------------------

Browser titles run long — on the session this was written against the median
is 54 characters and the longest 632. The list sizes its title column so
that nine titles in ten fit exactly, elides the rest, and shows the whole of
any title when you hover it.

The buttons sit in a column of their own after the titles, at the same place
on every row, so a long title can no longer hide the one that takes a window
out of the session. When a row is wider than the panel, the slider along the
bottom of the list moves the whole thing sideways.

Copying anything on screen
--------------------------

Right-click any text memoweb shows and a short menu offers it for the
clipboard. What lands there is always the whole value, never the shortened
form on screen: a title cut at the column edge is copied in full.

.. list-table::
   :header-rows: 1
   :widths: 34 66

   * - Right-click on
     - Offers
   * - A window title
     - its title, its addresses, its tab titles
   * - A tab
     - its address, its title
   * - A desktop heading
     - every title on that desktop, every address on it
   * - The *N picked* count
     - the titles of the picked windows, their addresses
   * - A session in the list
     - its name, the path of its file
   * - A group or a tag
     - its name
   * - A count, a message, the save folder, a file in the chooser
     - the line itself, the path in full

Addresses come out one per line, which is what both a mail and a shell
loop want. Copying a desktop heading is therefore the quickest way to send
a subject's reading list somewhere memoweb does not reach.

Restoring
=========

Restoring everything
--------------------

Load a file with **Open snapshot**, then press **Restore everything**.

Restoring some desktops
-----------------------

Tick the desktops you want in the left panel, then press **Restore selected
desktops**. The windows captured on the other desktops are left alone. This
is the usual way to pick up one subject again without reopening the rest.

What a restore does
-------------------

For each window, in turn:

#. The browser is asked to open one new window holding that window's
   addresses, the first as the active tab.
#. memoweb waits for the new window to appear, then sends it to the desktop
   it was captured on.
#. If *restore position and size* is on, the window is moved, resized, and
   maximised again if it was maximised.
#. memoweb pauses, then moves to the next window.

.. warning::

   A restore opens real browser windows and cannot be undone from memoweb.
   Above eight windows it asks for confirmation first and tells you roughly
   how long it will take.

Why it is slow on purpose
-------------------------

Windows are opened one at a time with a pause in between. A browser asked to
open a hundred windows at once drops some of them. At the default pause of
900 ms, a hundred windows take about a minute and a half. You can shorten the
pause in :doc:`configuration`, at the risk of losing windows.

Closing everything but one desktop
==================================

Choose the desktop to spare in the **Close** section, then press **Save and
close the rest**. memoweb will:

#. capture and write a snapshot;
#. **stop there if the snapshot could not be written**;
#. otherwise ask every browser window outside that desktop to close.

Windows are asked to close the way the close button does, so the browser
saves its own state too, and the snapshot is written *before* anything is
closed. The path of that snapshot is printed in the status area; it is your
way back.

Reading the counts
==================

The status line reads, for example::

   121 windows, 523 tabs; matched 121, session only 0, on screen only 0;
   150 addresses recovered

**matched**
   The window was found both in the browser's session data and on screen, so
   memoweb knows its tabs *and* its desktop. Only these can be restored to
   the right place.

**session only**
   The browser mentions the window, but it could not be paired with anything
   on screen. Its tabs are known, its desktop is not. It is still saved and
   can still be reopened, just not placed.

**on screen only**
   A browser window is on screen that the session data does not describe.
   Only its title is known.

**addresses recovered**
   Tabs whose real address was hidden behind an extension page and had to be
   extracted. See :ref:`formats:Addresses hidden by extensions`.

When windows are not matched
============================

memoweb pairs the two sources by window title, because they share no
identifier: a browser names its window after its active tab. The pairing is
reliable in practice but it is a guess, and a few things upset it.

*A page changed its title just after the session file was written.* Press
**Refresh**; Chrome rewrites its session file as you browse and the two
usually agree again within a few seconds.

*A window was opened seconds ago.* Same remedy.

*Many windows share one title.* memoweb assigns them in order and breaks ties
with window position, which is right as long as none of them moved since the
file was written.

Unmatched windows are never dropped: they appear in the list under *Not
matched on screen*, and the **On screen only** tick box in the toolbar hides
them when you want a clean view.
