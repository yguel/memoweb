//! A file and folder chooser drawn with egui.
//!
//! The usual Rust chooser crates call out to GTK or to an XDG desktop portal.
//! Neither can be relied on here: this project was built for a desktop where
//! the GTK development files are absent, and a portal is not present in every
//! session. A chooser drawn by egui itself keeps the promise that the program
//! is one binary with no system dependency, at the cost of being plain.

use std::fs;
use std::path::{Path, PathBuf};

use crate::clip;

/// What the chooser is being used to select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerMode {
    /// Pick a directory, for the place snapshots are written to.
    Directory,
    /// Pick a snapshot file.
    SnapshotFile,
}

impl PickerMode {
    /// Title shown above the chooser.
    fn title(self) -> &'static str {
        return match self {
            Self::Directory => "Choose a folder for snapshots",
            Self::SnapshotFile => "Open a snapshot",
        };
    }
}

/// One row of the listing.
struct Entry {
    path: PathBuf,
    name: String,
    is_directory: bool,
}

/// A modal file chooser.
pub struct Picker {
    /// Whether the chooser is on screen.
    pub open: bool,
    mode: PickerMode,
    /// Directory being listed.
    current: PathBuf,
    entries: Vec<Entry>,
    /// File highlighted in file mode.
    selected: Option<PathBuf>,
    /// Editable path, so a location can be typed or pasted.
    typed: String,
    /// Whether to list names starting with a dot.
    show_hidden: bool,
    /// Problem reading the current directory, if any.
    error: Option<String>,
}

impl Default for Picker {
    fn default() -> Self {
        return Self {
            open: false,
            mode: PickerMode::Directory,
            current: PathBuf::from("/"),
            entries: Vec::new(),
            selected: None,
            typed: String::new(),
            show_hidden: false,
            error: None,
        };
    }
}

impl Picker {
    /// Show the chooser, starting at `start` or at its closest existing parent.
    pub fn open_at(&mut self, mode: PickerMode, start: &Path) {
        self.mode = mode;
        self.open = true;
        self.selected = None;
        self.error = None;
        self.navigate_to(first_existing(start));
    }

    /// List a directory, keeping the old listing if it cannot be read.
    fn navigate_to(&mut self, directory: PathBuf) {
        match read_directory(&directory, self.mode, self.show_hidden) {
            Ok(entries) => {
                self.entries = entries;
                self.current = directory;
                self.typed = self.current.to_string_lossy().into_owned();
                self.error = None;
            }
            Err(message) => self.error = Some(message),
        }
    }

    /// Draw the chooser. Returns the chosen path once the user confirms.
    pub fn show(&mut self, context: &egui::Context) -> Option<PathBuf> {
        if !self.open {
            return None;
        }

        let mut chosen = None;
        let mut keep_open = true;

        egui::Window::new(self.mode.title())
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .default_height(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                // Typed path, so a long location can be pasted in one go.
                ui.horizontal(|ui| {
                    ui.label("Path");
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.typed).desired_width(f32::INFINITY),
                    );
                    if response.lost_focus() && ui.input(|i| return i.key_pressed(egui::Key::Enter))
                    {
                        let typed = PathBuf::from(self.typed.trim());
                        self.navigate_to(first_existing(&typed));
                    }
                });

                ui.horizontal(|ui| {
                    if ui.button("⬆ Parent").clicked() {
                        if let Some(parent) = self.current.parent().map(Path::to_path_buf) {
                            self.navigate_to(parent);
                        }
                    }
                    if ui.button("🏠 Home").clicked() {
                        self.navigate_to(home_directory());
                    }
                    if ui.checkbox(&mut self.show_hidden, "Show hidden").changed() {
                        self.navigate_to(self.current.clone());
                    }
                });

                if let Some(error) = &self.error {
                    clip::styled(
                        ui,
                        egui::RichText::new(error).color(ui.visuals().error_fg_color),
                        "the message",
                        error,
                    );
                }

                ui.separator();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(300.0)
                    .show(ui, |ui| {
                        // Collected first: navigating inside the loop would
                        // invalidate the listing being iterated.
                        let mut go_to = None;
                        for entry in &self.entries {
                            let icon = if entry.is_directory { "📁" } else { "📄" };
                            let label = format!("{icon} {}", entry.name);
                            let highlighted = self.selected.as_deref() == Some(&entry.path);
                            let response = ui.selectable_label(highlighted, label);
                            clip::menu(&response, |copying| {
                                copying.offer("the path", || {
                                    return entry.path.display().to_string();
                                });
                                copying.offer("the name", || return entry.name.clone());
                            });
                            if response.clicked() {
                                if entry.is_directory {
                                    go_to = Some(entry.path.clone());
                                } else {
                                    self.selected = Some(entry.path.clone());
                                }
                            }
                            if response.double_clicked() && !entry.is_directory {
                                self.selected = Some(entry.path.clone());
                            }
                        }
                        if let Some(directory) = go_to {
                            self.navigate_to(directory);
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    let (label, ready) = match self.mode {
                        PickerMode::Directory => ("Use this folder", true),
                        PickerMode::SnapshotFile => ("Open", self.selected.is_some()),
                    };
                    if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                        chosen = match self.mode {
                            PickerMode::Directory => Some(self.current.clone()),
                            PickerMode::SnapshotFile => self.selected.clone(),
                        };
                        keep_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                    if self.mode == PickerMode::SnapshotFile {
                        if let Some(selected) = &self.selected {
                            clip::styled(
                                ui,
                                selected
                                    .file_name()
                                    .map(|name| return name.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                "the path",
                                &selected.display().to_string(),
                            );
                        }
                    }
                });
            });

        self.open = keep_open;
        return chosen;
    }
}

/// List `directory`, directories first, then the files the mode accepts.
fn read_directory(
    directory: &Path,
    mode: PickerMode,
    show_hidden: bool,
) -> Result<Vec<Entry>, String> {
    let listing = fs::read_dir(directory)
        .map_err(|error| return format!("cannot open {}: {error}", directory.display()))?;

    let mut entries: Vec<Entry> = Vec::new();
    for item in listing.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let is_directory = path.is_dir();
        if !is_directory {
            // In directory mode the files are noise; in file mode only
            // snapshots are worth offering.
            let wanted = match mode {
                PickerMode::Directory => false,
                PickerMode::SnapshotFile => {
                    path.extension().and_then(|e| return e.to_str()) == Some("json")
                }
            };
            if !wanted {
                continue;
            }
        }
        entries.push(Entry {
            path,
            name,
            is_directory,
        });
    }

    entries.sort_by(|a, b| {
        return b
            .is_directory
            .cmp(&a.is_directory)
            .then_with(|| return a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    });
    return Ok(entries);
}

/// The nearest ancestor of `path` that exists, or the home directory.
fn first_existing(path: &Path) -> PathBuf {
    let mut candidate = path;
    loop {
        if candidate.is_dir() {
            return candidate.to_path_buf();
        }
        match candidate.parent() {
            Some(parent) => candidate = parent,
            None => return home_directory(),
        }
    }
}

/// The user's home directory, falling back to the filesystem root.
fn home_directory() -> PathBuf {
    return std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| return path.is_dir())
        .unwrap_or_else(|| return PathBuf::from("/"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_existing_directory_is_returned_unchanged() {
        let temporary = std::env::temp_dir();
        assert_eq!(first_existing(&temporary), temporary);
    }

    #[test]
    fn a_missing_path_falls_back_to_its_closest_parent() {
        let missing = std::env::temp_dir().join("memoweb-absent/deeper/still");
        assert_eq!(first_existing(&missing), std::env::temp_dir());
    }

    #[test]
    fn directory_mode_lists_only_directories() {
        let root = std::env::temp_dir().join(format!("memoweb-pick-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("subfolder")).unwrap();
        fs::write(root.join("snapshot.json"), b"{}").unwrap();
        fs::write(root.join("notes.txt"), b"x").unwrap();

        let listed = read_directory(&root, PickerMode::Directory, false).unwrap();
        let names: Vec<&str> = listed
            .iter()
            .map(|entry| return entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["subfolder"]);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn file_mode_lists_directories_first_then_snapshots_only() {
        let root = std::env::temp_dir().join(format!("memoweb-pick2-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("b.json"), b"{}").unwrap();
        fs::write(root.join("a.json"), b"{}").unwrap();
        fs::write(root.join("notes.txt"), b"x").unwrap();

        let listed = read_directory(&root, PickerMode::SnapshotFile, false).unwrap();
        let names: Vec<&str> = listed
            .iter()
            .map(|entry| return entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["sub", "a.json", "b.json"]);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn hidden_entries_appear_only_when_asked_for() {
        let root = std::env::temp_dir().join(format!("memoweb-pick3-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::create_dir_all(root.join("visible")).unwrap();

        let without = read_directory(&root, PickerMode::Directory, false).unwrap();
        assert_eq!(without.len(), 1);
        let with = read_directory(&root, PickerMode::Directory, true).unwrap();
        assert_eq!(with.len(), 2);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_unreadable_directory_is_an_error() {
        assert!(read_directory(
            Path::new("/nonexistent/memoweb/picker"),
            PickerMode::Directory,
            false
        )
        .is_err());
    }
}
