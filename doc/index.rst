=======
memoweb
=======

**memoweb** remembers where your browsing lives.

It shows, for every open browser window, which virtual desktop it sits on and
which pages its tabs hold; it saves that to a dated JSON file; it restores a
whole file or only the desktops you pick; and it can close every browser
window except those on one desktop, after saving.

It was written for a working habit that no browser supports well: dozens of
windows spread across named virtual desktops, each desktop a subject. Closing
that by hand loses it; memoweb writes it down first.

.. note::

   memoweb needs an **X11** session and supports **Google Chrome**. See
   :doc:`limitations` for why, and what it would take to lift each
   restriction.

.. toctree::
   :maxdepth: 2
   :caption: Using memoweb

   installation
   usage
   command-line
   configuration

.. toctree::
   :maxdepth: 2
   :caption: Understanding memoweb

   architecture
   formats
   limitations

.. toctree::
   :maxdepth: 2
   :caption: Working on memoweb

   development

At a glance
===========

.. list-table::
   :header-rows: 1
   :widths: 30 70

   * - What you want
     - Where to look
   * - Install and run it
     - :doc:`installation`
   * - Save, restore, close
     - :doc:`usage`
   * - Drive it from a script
     - :doc:`command-line`
   * - Change the save folder
     - :doc:`configuration`
   * - Why it is built this way
     - :doc:`architecture`
   * - What the JSON file contains
     - :doc:`formats`
   * - Add Firefox, or Wayland
     - :doc:`limitations`

Indices
=======

* :ref:`genindex`
* :ref:`search`
