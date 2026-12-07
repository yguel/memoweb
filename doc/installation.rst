============
Installation
============

Requirements
============

.. list-table::
   :header-rows: 1
   :widths: 25 75

   * - Requirement
     - Why
   * - Linux with **X11**
     - memoweb reads and sets window properties through the Extended Window
       Manager Hints. A Wayland client is not allowed to do that; see
       :doc:`limitations`.
   * - A window manager that follows EWMH
     - Metacity, Mutter, Xfwm, KWin, i3 and the other common ones do.
   * - **Rust 1.95** or newer
     - Required by ``eframe`` 0.38. The core needs far less, but Cargo
       resolves the whole workspace against the lowest declared version.
   * - **Google Chrome**
     - The browser whose tabs memoweb can read today.

No GTK or Qt development package is needed: the interface is drawn by
``egui``, which talks to the GPU directly, and even the file chooser is
drawn by memoweb itself.

Installing Rust
===============

If ``rustc --version`` reports anything older than 1.95, install the current
toolchain with ``rustup``:

.. code-block:: console

   $ curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   $ source "$HOME/.cargo/env"
   $ rustc --version

A distribution package of Rust is often several years behind and will not
build this project.

Building
========

.. code-block:: console

   $ cd memoweb
   $ cargo build --release

The first build downloads and compiles the graphical stack and takes a few
minutes; later builds are quick. Two programs are produced:

``target/release/memoweb``
   The graphical application.

``target/release/memoweb-cli``
   The command line front end, useful for scripts and for diagnosing a
   problem.

Both are self-contained; copy them anywhere on your ``PATH``.

Checking that it works
======================

Before opening the interface, ask memoweb what it can see:

.. code-block:: console

   $ ./target/release/memoweb-cli diagnose
   home                  /home/you
   settings              /home/you/.config/memoweb/config.json
   default save folder   /home/you/.config/memoweb/sessions

   chrome profiles:
     Default      /home/you/.config/google-chrome/Default/Sessions/Session_13440943529819785

   x11                   connected
   browsers              ["Google Chrome"]
   windows               121 (121 matched, 0 session only, 0 on screen only)
   tabs                  523
   recovered addresses   150

The line to read is ``windows``. ``matched`` counts the windows for which
memoweb knows both the tabs and the desktop, which is what a full restore
needs. If that number is far below the total, see
:ref:`usage:When windows are not matched`.

Running
=======

.. code-block:: console

   $ ./target/release/memoweb

A desktop entry
===============

To start memoweb from your application menu, save this as
``~/.local/share/applications/memoweb.desktop`` and correct the path:

.. code-block:: ini

   [Desktop Entry]
   Type=Application
   Name=memoweb
   Comment=Save and restore browser windows across virtual desktops
   Exec=/home/you/bin/memoweb
   Terminal=false
   Categories=Utility;
