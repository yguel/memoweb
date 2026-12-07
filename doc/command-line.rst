================
The command line
================

``memoweb-cli`` does everything the window does. It exists so the behaviour
can be exercised without a graphical toolkit, which makes it the right tool
for diagnosing a problem or driving memoweb from a script or a key binding.

.. code-block:: console

   $ memoweb-cli --help

Commands
========

``diagnose``
------------

Reports what memoweb can and cannot see: the profiles it found, whether X11
answered, and how many windows were matched. Start here when something looks
wrong.

``list``
--------

Prints the windows and tabs open right now, grouped by desktop.

.. code-block:: console

   $ memoweb-cli list

   === desktop 5 (ia) - 15 window(s) ===
     [42] SmolVLA · Hugging Face - 3 tab(s)
          https://huggingface.co/docs/lerobot/main/en/smolvla
        * https://huggingface.co/papers/2506.01844 (recovered)

An asterisk marks the active tab. ``(recovered)`` marks an address that was
extracted from an extension wrapper.

``desktops``
------------

Lists the virtual desktops and their names, marking the current one.

``save [DIRECTORY]``
--------------------

Captures and writes a dated snapshot. Without an argument it writes to the
folder set in the settings.

.. code-block:: console

   $ memoweb-cli save
   saved 121 window(s) and 523 tab(s) to
   /home/you/.config/memoweb/sessions/memoweb-20261205-124233.json

``show FILE``
-------------

Summarises a snapshot already on disk, in the same layout as ``list``,
without touching the desktop.

The session library
===================

These commands work on the files alone and need neither X11 nor a browser, so
a library can be tidied from a machine with no display.

``sessions [DIRECTORY]``
------------------------

Lists the saved sessions, favourites first and then by date. Without an
argument it lists the folder set in the settings.

.. code-block:: console

   $ memoweb-cli sessions
   /home/you/.config/memoweb/sessions
   * Robotics reading             121/123 window(s) enabled, 532 tab(s)  memoweb-20261205-133038.json
     Teaching week 3              44 window(s), 180 tab(s)              memoweb-20261130-091204.json

   2 session(s); * marks a favourite

``name FILE [NAME]``
--------------------

Gives a session a name, shown instead of its capture date. Leave ``NAME`` out
to drop the name and go back to the date. The file keeps its own dated name
either way: the name is stored inside it, so nothing on disk is renamed.

.. code-block:: console

   $ memoweb-cli name memoweb-20261205-133038.json "Robotics reading"
   memoweb-20261205-133038.json is now called Robotics reading

``favourite FILE [on|off]``
---------------------------

Marks a session as a favourite, which pins it to the top of every listing.
Defaults to ``on``.

``forget FILE``
---------------

Deletes a saved session. The file is read first, so a mistyped path fails
before anything is removed.

Naming windows
--------------

Every command that acts on windows takes them in any of four ways, so a
dozen windows never have to be listed by hand:

.. list-table::
   :header-rows: 1
   :widths: 24 76

   * - Written as
     - Means
   * - ``1,2,5``
     - those identifiers, as ``windows`` and ``show`` list them
   * - ``all``
     - every window of the session
   * - ``group:NAME``
     - every window of that group
   * - ``tag:NAME``
     - every window carrying that tag

``windows FILE [--enable WHICH] [--disable WHICH] [--remove WHICH]``
---------------------------------------------------------------------

Turns windows of a saved session on or off, or takes them out. With no option
it prints the current state instead of rewriting the file:

.. code-block:: console

   $ memoweb-cli windows session.json
   on  [1] SmolVLA · Hugging Face (3 tabs)
   off [2] Inbox - Gmail (1 tab)

   $ memoweb-cli windows session.json --disable 2 --remove 7
   2 change(s) written to session.json; 121 of 122 window(s) will be restored

   $ memoweb-cli windows session.json --disable tag:later
   6 change(s) written to session.json; 115 of 121 window(s) will be restored

A disabled window stays in the file, with all its tabs, but is skipped when
restoring — by the graphical interface and by ``restore`` alike. That is the
difference from ``--remove``, which is final.

Identifiers come from ``show`` or from ``windows`` itself; they are the
session's own numbering, not the window manager's, and ``--remove``
renumbers what is left.

``groups FILE`` and ``tags FILE``
---------------------------------

List the groups, or the tags, of a session with how many of their windows
are switched on, and how many windows have neither.

.. code-block:: console

   $ memoweb-cli groups session.json
   Robotics reading         4/6 window(s) enabled
   Teaching                 4/4 window(s) enabled

   113 window(s) with no group

``group FILE [NAME] --windows WHICH``
-------------------------------------

Puts windows in a group. Leave ``NAME`` out to take them out of theirs; a
group with no windows left stops existing, since a group is only the name
its windows share.

.. code-block:: console

   $ memoweb-cli group session.json "Robotics reading" --windows 1,2,5
   3 window(s) put in "Robotics reading"
   $ memoweb-cli group session.json --rename "Robotics reading" Robotics
   3 window(s) moved from "Robotics reading" to "Robotics"

``tag FILE NAME --windows WHICH [--remove]``
--------------------------------------------

Adds a tag, or with ``--remove`` takes it off those windows. ``--drop``
takes it off every window at once, which is how a tag is deleted.

.. code-block:: console

   $ memoweb-cli tag session.json today --windows group:Robotics
   "today" put on 6 window(s)
   $ memoweb-cli tag session.json today --drop
   "today" taken off 6 window(s)

``restore FILE [--desktops 1,2] [--windows WHICH] [--dry-run]``
----------------------------------------------------------------

Reopens a snapshot. ``--desktops`` limits it to the windows captured on those
desktops, and ``--windows`` to the windows named any of the ways above, so a
group or a tag can be reopened on its own. ``--dry-run`` prints what would be
opened and stops, which is the safe way to check a selection. Windows
disabled in the file are never reopened, whatever the selection, and the dry
run says how many it passed over:

.. code-block:: console

   $ memoweb-cli restore snapshot.json --windows group:Teaching --dry-run
   would reopen 2 window(s):
     desktop  10  2 tab(s)  Local lerobot policy training setup
     desktop   5  5 tab(s)  fast.ai - Making neural nets uncool again

   2 window(s) in range are switched off and would be skipped

``apply FILE [--dry-run] [--no-snapshot] [DIRECTORY]``
-------------------------------------------------------

Makes the screen match the session: opens every switched-on window that is
not open, and closes the browser windows the session does not hold. What is
open now is captured into ``DIRECTORY`` first — by default
``sessions/rescue/``, which the library does not list — and nothing is closed
if that write fails. ``--no-snapshot`` does without the copy entirely, which
is yours to decide and cannot be undone.

A window already holding what the session asks for is left exactly as it is,
so applying a session twice changes nothing the second time. A browser window
whose tabs could not be read is never closed; it is reported instead.

.. code-block:: console

   $ memoweb-cli apply session.json --dry-run
   would open 3, close 14, leave 11 as they are
     open   Local lerobot policy training setup
     open   fast.ai - Making neural nets uncool again
     open   Partage: Réception (249)
     close  0x3a00007

``close FILE --windows WHICH [--no-snapshot] [DIRECTORY]``
-----------------------------------------------------------

Captures, writes a snapshot, and then closes the windows on screen that the
chosen windows of the session stand for — found by their addresses, so one
that is not open is simply not missed. ``--windows`` is required: closing
every window of a session by omission would be too easy.

Unlike ``restore``, this ignores whether a window is switched on. Switching a
window off is how you say *not this one today*, which is a reason to close
it, not a reason to spare it.

.. code-block:: console

   $ memoweb-cli close session.json --windows tag:later
   snapshot written to /home/you/sessions/memoweb-20261207-101502.json
   closed 6, left 116 open

``close-all-except DESKTOP [DIRECTORY]``
-----------------------------------------

Captures, writes a snapshot, and then closes every browser window that is not
on ``DESKTOP``. If the snapshot cannot be written, nothing is closed.

.. code-block:: console

   $ memoweb-cli close-all-except 10
   snapshot written to /home/you/.config/memoweb/sessions/memoweb-20261205-124233.json
   closed 110, kept 11 on desktop 10

Exit status and logging
=======================

The program exits with status ``0`` on success and ``1`` on failure, printing
the reason on standard error, so it composes with shell scripts.

Set ``RUST_LOG`` for more detail:

.. code-block:: console

   $ RUST_LOG=debug memoweb-cli diagnose

Examples
========

Save before logging out, from a session script:

.. code-block:: bash

   memoweb-cli save "$HOME/sessions" || notify-send "memoweb could not save"

Keep only the desktop you are on, bound to a key:

.. code-block:: bash

   memoweb-cli close-all-except "$(memoweb-cli desktops | awk '/^\*/{print $2}')"
