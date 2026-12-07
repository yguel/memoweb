=============
Configuration
=============

Settings live in a small JSON file:

.. code-block:: text

   ~/.config/memoweb/config.json

It is written whenever you press *Save settings*, or when you change the save
folder from the interface. You may also edit it by hand; memoweb ignores
fields it does not know and fills in any that are missing, so a partial file
is valid.

.. code-block:: json

   {
     "save_directory": "/home/you/sessions",
     "restore_delay_ms": 900,
     "window_timeout_ms": 8000,
     "restore_desktop": true,
     "restore_geometry": true
   }

The settings
============

``save_directory``
------------------

Where snapshots are written, and the folder the session library lists.
Defaults to:

.. code-block:: text

   ~/.config/memoweb/sessions

It sits beside the settings on purpose: both are things you wrote rather than
things the program derived, and keeping them together means one folder to
copy to another machine or to back up.

Change it from **Settings → Change**, which opens a folder chooser; the
folder is created when the first snapshot is written. The library lists the
new folder as soon as the setting is saved — nothing is moved, so snapshots
left in the old folder stay there and can be opened with **Open snapshot**.

Putting it in a directory you synchronise or back up is worth doing: these
files are the only record of a layout you have closed.

``restore_delay_ms``
--------------------

Pause between opening one window and the next, in milliseconds. Default 900.

A browser asked to open many windows at once silently drops some of them,
which is why restoring is paced rather than parallel. Lower it to restore
faster and risk losing windows; raise it on a slow or loaded machine. The
cost is linear: a hundred windows at 900 ms take about a minute and a half.

``window_timeout_ms``
---------------------

How long to wait for a newly opened window to appear before giving up on
placing it, in milliseconds. Default 8000.

Giving up costs only the placement: the window is open and holds its tabs, it
simply stays where the browser put it. Raise this if your restores often
report *opened without placement*.

``restore_desktop``
-------------------

Whether to send each restored window to the desktop it was captured on.
Turn it off to reopen everything on the current desktop.

``restore_geometry``
--------------------

Whether to also restore each window's position, size and maximised state.

Values are clamped when read, so a hand-edited file cannot make the program
unusable: the pause is held to at most 30 seconds and the timeout to between
half a second and two minutes.

Where files go
==============

.. list-table::
   :header-rows: 1
   :widths: 40 60

   * - Path
     - Contents
   * - ``~/.config/memoweb/config.json``
     - The settings above.
   * - ``~/.config/memoweb/sessions/``
     - Saved snapshots, unless you moved them. This is the folder the
       session library lists.
   * - ``~/.config/memoweb/sessions/rescue/``
     - Copies written automatically before windows are closed. They are kept
       apart on purpose: they are safety copies, not sessions you chose to
       keep, and the library does not list them. Delete them freely — and
       look in here first if a close took something you wanted.
   * - ``~/.config/google-chrome/*/Sessions/``
     - Chrome's own session files. memoweb **only ever reads** these; see
       :ref:`architecture:Why the session files are never written`.
