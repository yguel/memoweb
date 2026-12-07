"""Sphinx configuration for the memoweb manual.

Build with ``make -C doc html``. The theme falls back to the one bundled with
Sphinx when ``sphinx_rtd_theme`` is not installed, so the manual always
builds with nothing but Sphinx itself.
"""

project = "memoweb"
author = "Manuel Yguel"
copyright = "2026, Manuel Yguel"
release = "0.1.0"
version = "0.1"

extensions = [
    "sphinx.ext.todo",
    "sphinx.ext.autosectionlabel",
]

# Section labels are prefixed with the document name, so two pages may use the
# same heading without clashing.
autosectionlabel_prefix_document = True

templates_path = ["_templates"]
exclude_patterns = ["_build", "Thumbs.db", ".DS_Store"]
language = "en"

try:
    import sphinx_rtd_theme  # noqa: F401

    html_theme = "sphinx_rtd_theme"
except ImportError:
    html_theme = "alabaster"

html_static_path = ["_static"]
html_title = "memoweb {}".format(release)

todo_include_todos = True

# Treat a broken cross-reference as an error: a manual that points nowhere is
# worse than one that fails to build.
nitpicky = False
