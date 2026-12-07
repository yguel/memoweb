=======
Formats
=======

The snapshot file
=================

A snapshot is one JSON file. It is meant to be readable and to survive this
program: nothing in it depends on memoweb being installed.

.. code-block:: json

   {
     "format_version": 3,
     "captured_at": "2026-12-05T12:42:33+01:00",
     "hostname": "workstation",
     "name": "Robotics reading",
     "favourite": true,
     "desktops": [
       { "index": 0, "name": "CC" },
       { "index": 5, "name": "ia" }
     ],
     "windows": [
       {
         "id": 42,
         "browser": "chrome",
         "desktop": 5,
         "geometry": { "x": 0, "y": 37, "width": 1920, "height": 1163 },
         "state": "maximized",
         "active_tab": 1,
         "origin": "joined",
         "enabled": true,
         "group": "Robotics reading",
         "tags": ["today", "urgent"],
         "tabs": [
           {
             "index": 0,
             "url": "https://huggingface.co/docs/lerobot/main/en/smolvla",
             "title": "SmolVLA · Hugging Face",
             "pinned": false
           },
           {
             "index": 1,
             "url": "https://huggingface.co/papers/2506.01844",
             "title": "Paper page - SmolVLA",
             "pinned": false,
             "wrapped_url": "chrome-extension://iaio.../replaced/index.html?url=..."
           }
         ]
       }
     ]
   }

Fields
------

.. list-table::
   :header-rows: 1
   :widths: 22 78

   * - Field
     - Meaning
   * - ``format_version``
     - Version of this layout, currently 3. memoweb refuses a file from a
       newer version rather than misreading it. Every field added since
       version 1 has a default, so an older file still reads: it simply has
       no name, no group and no tag, and every window counts as enabled.
   * - ``captured_at``
     - RFC 3339 with the local offset.
   * - ``hostname``
     - Where the capture was taken, so a restore elsewhere can warn.
   * - ``name``
     - The name you gave the session, shown instead of its date. Absent
       when it has none.
   * - ``favourite``
     - Whether the session is pinned to the top of the listings.
   * - ``desktops``
     - The desktop layout at capture time, names included.
   * - ``windows[].id``
     - A number unique within this file, used to refer to a window. It is
       the session's own numbering, not the window manager's, and the next
       capture numbers again from one: it means nothing outside this file.
   * - ``windows[].browser``
     - ``chrome`` or ``firefox``.
   * - ``windows[].desktop``
     - Index of the virtual desktop. Absent when unknown.
   * - ``windows[].state``
     - ``normal``, ``minimized``, ``maximized`` or ``fullscreen``.
   * - ``windows[].active_tab``
     - Index into ``tabs`` of the tab that was in front.
   * - ``windows[].origin``
     - ``joined``, ``session_file_only`` or ``window_manager_only``; see
       :ref:`usage:Reading the counts`.
   * - ``windows[].enabled``
     - Whether a restore reopens this window. A disabled window keeps all
       its tabs on record and is simply skipped; see
       :ref:`usage:Working on a saved session`. Missing means enabled.
   * - ``windows[].group``
     - The one group this window belongs to. Absent when it is in none; a
       group exists only as the name its windows share.
   * - ``windows[].tags``
     - Free labels, sorted and without duplicates. Absent when empty.
   * - ``tabs[].index``
     - Position in the tab strip, from zero, in display order.
   * - ``tabs[].title``
     - The page title as the browser knew it.
   * - ``tabs[].pinned``
     - Whether the tab was pinned.
   * - ``tabs[].url``
     - The address to reopen, already recovered from any extension wrapper.
   * - ``tabs[].wrapped_url``
     - Present only when the address had to be recovered; holds the original
       extension address, for the record.

Reading it with your own tools
------------------------------

The file is plain, indented JSON and holds nothing transient: no window
manager identifiers, no file paths, no timestamp other than ``captured_at``.
Everything memoweb knows about a window is in it, so a session file is a
usable record on its own.

.. code-block:: console

   $ jq -r '.windows[] | select(.enabled) | .tabs[].url' session.json
   $ jq -r '.windows[] | "\(.desktop)\t\(.tabs | length)"' session.json
   $ jq '[.windows[] | select(.group == "Robotics reading")] | length' session.json

A field with nothing to say is left out rather than written as ``null``, so
read them with a default: ``.name // "untitled"``, ``.enabled // true``,
``.tags // []``.

Two fields belong to the library rather than to the capture: ``name`` and
``favourite``. The file is the authority for both, so editing the windows of
a session never changes them.

Addresses hidden by extensions
==============================

Several common extensions replace a tab's address with one of their own:

**Tab suspenders** put the real address in a query parameter::

   chrome-extension://<id>/replaced/index.html?state=redirect
       &title=Terminator%20II%20%7C%20CNRS
       &url=https%3A%2F%2Flejournal.cnrs.fr%2Fbillets%2Fterminator

**Older suspenders** used the fragment instead::

   chrome-extension://<id>/suspended.html#ttl=Hello&uri=https%3A%2F%2F...

**Document viewers**, including the PDF viewer bundled with Chrome, append
the document to their own path::

   chrome-extension://oemmndcbldboiebfnladdacbdfmadadm/https://arxiv.org/pdf/2611.15135

memoweb unwraps all three during capture. This is not cosmetic: without it a
restore would reopen extension pages instead of your pages. On the machine
this program was written for, roughly a third of all tabs were suspended.

An address that cannot be recovered is kept exactly as it is: restoring an
odd address is better than losing a tab. A recovered address is also checked
to be an ordinary web address, so a stray parameter is never mistaken for a
page.

Chrome session files (SNSS)
===========================

For the curious, and for whoever has to repair the decoder after a Chrome
update.

A session file is **not a snapshot but an append-only log of commands**, and
decoding it means replaying it: a later command overrides an earlier one, and
a close command cancels what was said before.

.. code-block:: text

   "SNSS"              4 bytes, magic
   version             int32, little endian (3 in current Chrome)
   repeated records:
     size              uint16, size of (id + payload)
     id                uint8, which command this is
     payload           size - 1 bytes

The commands memoweb reads:

.. list-table::
   :header-rows: 1
   :widths: 8 34 20 38

   * - Id
     - Command
     - Payload shape
     - What it says
   * - 0
     - ``SetTabWindow``
     - two ``int32``
     - This tab belongs to this window.
   * - 2
     - ``SetTabIndexInWindow``
     - two ``int32``
     - Where the tab sits in the strip.
   * - 3
     - ``TabClosed``
     - ``int32`` and more
     - Forget this tab.
   * - 4
     - ``WindowClosed``
     - ``int32`` and more
     - Forget this window and its tabs.
   * - 6
     - ``UpdateTabNavigation``
     - pickle
     - A history entry: tab, index, address, title.
   * - 7
     - ``SetSelectedNavigationIndex``
     - two ``int32``
     - Which history entry the tab is on.
   * - 8
     - ``SetSelectedTabInIndex``
     - two ``int32``
     - Which tab is in front.
   * - 9
     - ``SetWindowType``
     - two ``int32``
     - ``0`` is a tabbed window; others are popups.
   * - 12
     - ``SetPinnedState``
     - pickle
     - Whether the tab is pinned.
   * - 14
     - ``SetWindowBounds3``
     - six ``int32``
     - Position, size and show state.
   * - 15
     - ``SetWindowWorkspace2``
     - pickle
     - Workspace name; empty under Metacity.

Two traps are worth naming.

**The payload shape differs per command.** Some payloads are a
``base::Pickle``: a ``uint32`` length header followed by fields padded to
four-byte boundaries, with strings written as a length and then the bytes.
Others, such as ``SetWindowBounds3``, are a bare run of ``int32`` with no
header at all. Reading one as the other yields no error, only silently
missing data.

**A tab has a history.** The address on screen is the entry named by
``SetSelectedNavigationIndex``, not the last one written. Taking the last
would restore pages the user had already navigated away from.

Anything memoweb does not recognise is skipped, and a record that runs past
the end of the file simply ends the decoding: Chrome may well be writing to
the file as it is read, and that is normal rather than an error.
