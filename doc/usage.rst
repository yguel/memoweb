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
- **↩** and **✖** on a row reopen or close that one window on the desktop,
  without disturbing the rest. They sit next to the bin button, so one row
  carries everything that can be done to one window.

  The two are exclusive: a window that is open offers **✖** alone, one that
  is not offers **↩** alone. A session read from a file cannot say which is
  which — it was written weeks ago — so memoweb reads the screen in the
  background the moment you open it, and again whenever it has changed
  something there. Until that answer lands the rows offer both buttons and
  the editing row says *reading the screen…*; nothing waits for it, and you
  can work throughout. The **👁** button beside it reads the screen again
  and says how many of the session's windows are open.
- **Add current windows** captures what is open now and appends it to the
  session, so a layout can be grown over several sittings rather than
  captured in one go. Windows are renumbered, and any desktop name the
  capture knows that the session does not is added.
- **⧉ Copy…** writes a second session holding these windows, or only the ones
  switched on, and leaves this one exactly as it is. Give the copy a name, or
  leave the field blank and it shows its date. This is how a long session
  becomes three short ones without losing the long one.

Changes are held in memory and the row shows **• unsaved** until you press
**Save changes**, which writes the session back over its own file. Opening
another session, or pressing **Refresh**, while changes are pending asks
first.

Undoing a change
----------------

**Ctrl-Z** undoes the last change to the session, and **Ctrl-Shift-Z** does
it again; the **↶** and **↷** buttons in the editing row do the same. Thirty
changes are kept.

What is remembered is the whole session before and after, not the command
that changed it, so undoing a deletion brings the window back with its
group, its tags and its place in the list. Undo covers edits to the session:
it does not reach the desktop, and it will not reopen a window that was
closed on screen.

Nothing here touches your desktop: editing a session edits a record of a
layout, not the windows you have open.

Selecting several windows
-------------------------

Most of what you want to do to a session you want to do to a dozen windows
at once, so the list selects like a file manager.

**A selection is not the same thing as what is switched on.** Switching a
window on says *reopen this one next time*, and lives in the file. Selecting
says *these are the ones I am working on now*, and lives only as long as the
window is open. That is why a selected window has a tick box of its own, at
the left of its row, before the one that switches it on.

A selected window is shown by its title being lit. There is no tick box for
it: the only box on a row is the one that switches the window on, and a
second box beside it could not be told apart from the first.

- **Click a title** to select that window alone. Clicking the only selected
  window unselects it.
- **Shift-click** reaches from the last window you clicked to this one, in
  the order the list shows them, which is how a run is selected: click the
  first, shift-click the last.
- **Control-click** adds a window to the selection, or drops it if it was
  already in.

Everything that can then be done sits in the **☰ Selection** menu above the
list, whether or not anything is selected, so the list of what is possible
is never hidden:

- **Select all shown** takes everything the filter leaves on screen, which
  is how a whole desktop, group or tag is selected in one go. **Select
  none** clears the selection.
- **✔ Enable** and **✖ Disable** switch the selection on or off.
- **⇄ Toggle** switches each one the other way round, which is how a session
  is inverted: select everything, toggle, and what was on is off.
- **⇉ Move to desktop…** says which desktop a restore should put them on.
  This edits the record, not the screen: the windows will be *reopened*
  there next time, and nothing moves on your desktop now.
- **🗑 Remove** takes them out of the session. Ctrl-Z brings them back.
- **▣ Group…** and **🔖 Tag…** label them.
- **↩ Open these on screen** and **✖ Close these on screen** act on the
  browser, under the same save-first rule as everything else that closes.
- **⧉ Copy the titles** and **⧉ Copy the addresses** put the selection on
  the clipboard.

An entry that cannot apply is greyed rather than hidden, so the menu reads
the same every time.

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

Comparing two sessions
----------------------

A saved session and the desktop drift apart: windows are opened, others are
closed, and after a week it is no longer obvious what the file is missing.
**⚖ Compare…** in the editing row answers that, against what is on screen now
or against another saved session.

The two sessions are then laid out side by side, the way a diff lays out two
versions of one file: the one you are reading from on the left, the one you
are editing on the right, desktop by desktop. A window both sessions hold
takes one line and is drawn in grey; a window only one of them holds is
coloured, and the other side of its line is empty. Neither side is drawn
differently from the other — the only mark is a **🖵** against whichever side
is what is on screen now, if either is.

The two share no identifier — a window's number means nothing outside the
file it was written in — so they are paired the way a session is paired with
the screen, by the addresses their windows hold.

Three controls narrow what is shown:

- **Every window / Only those switched on / Only those switched off** sets
  which windows either session brings to the comparison. A pair survives
  even when only one of its two sides is in scope, because half a pair
  would read as a difference that is not one.
- **Missing on the left** shows only the lines the left session has nothing
  on, and **Missing on the right** only those the right has nothing on.
  Ticking both shows every difference and nothing else; ticking neither
  shows the whole comparison.

Tick the windows the right session has not got and press **➡ Take these
into…**. They are copied in, renumbered so they cannot collide, switched on,
and the name of the desktop they sat on comes with them. **Tick what is
missing on the right** ticks them all in one go. Only a window the right
session lacks can be ticked: there is nothing to take across about a window
it already holds.

Taking a window across copies it. The session on the left is left exactly as
it was, and memoweb does not write to a file you did not ask it to change.
The change to the session on the right is held in memory like any other
edit: it shows **• unsaved**, Ctrl-Z undoes it, and **Save changes** writes
it.

**🔄 Look again** re-reads the desktop when the comparison was made against
it, which is the quick way to see what has changed since. **✖ Close the
comparison** goes back to the window list.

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

.. warning::

   **If the browser is not running, starting it reopens its own last session
   too.** memoweb asks the browser to open the windows you selected; a
   browser that was closed restores everything it had open before, alongside
   them. The result looks exactly like a restore that ignored your
   selection. memoweb cannot prevent it — it is the browser's own *continue
   where you left off* — but it says so in the message area whenever it had
   to start the browser itself. To keep a selection clean, leave one browser
   window open, or let the browser finish restoring and then close what you
   did not want.

Making the screen match a session
---------------------------------

**Restore** only ever adds: it opens windows and leaves everything else
alone. **Match the screen to this session**, under it, is the stronger
request — *make my desktop look like this*:

#. what is open now is captured and written to a snapshot;
#. nothing goes further if that snapshot could not be written;
#. every browser window the session does not hold is asked to close;
#. every switched-on window of the session that is not open is opened.

A window that is already what the session asks for is **left exactly as it
is**: not closed and reopened, so nothing loses its scroll position or its
history for nothing. Applying the same session twice therefore changes
nothing the second time.

Two windows count as the same window when they share half their addresses or
more, which tolerates a tab opened or closed since the capture without
mistaking two different windows for one.

Before any of that, what is open now is captured and written to a copy in
``sessions/rescue/``, and nothing proceeds if that write fails. The copy is
kept out of the session library, so it does not bury the sessions you named;
the message area says where it went.

You can decline it. The confirmation carries **Save what is open now first**,
ticked by default; unticked, nothing at all is written and a window that
closes cannot be brought back. The choice is remembered for the next
dialogue. **Save and close the rest** does not offer it: it closes almost
everything, sight unseen, and the copy is the only way back from that.

**If the browser is not running**, memoweb starts it first — with one window
of the session — and then waits. A browser that starts reopens its own last
session, which can be a hundred windows, and comparing before it has finished
would close windows it is in the middle of bringing back. Once it settles,
what it brought back is compared with the session like anything else, and
what the session does not hold is closed. The status area counts the windows
as they appear, so the wait is visible. Nothing can be known in advance in
that case, so the confirmation says what will happen rather than how many.

.. warning::

   A browser window whose tabs memoweb could not read is never closed. It is
   counted apart and left alone: memoweb does not know what it holds, so it
   is in no position to decide it is unwanted.

The confirmation names the three counts — opened, closed, left as they are —
and they come from a real comparison with the desktop, not from the session
alone. A session with every window switched off is refused rather than taken
to mean *close everything*; that is what the **Close** section is for, and it
says so.

Closing the windows you picked
------------------------------

Pick windows in the list, then press **Close these N** in the bar above it.
The current state is saved first, exactly as for any other close, and then
those windows are asked to close.

Picked in the live view, a window is closed by its own identifier, so one of
two windows holding the same pages goes and the other stays. Picked in a
saved session, it is looked for on screen by its addresses; one that is not
open is simply not missed.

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
