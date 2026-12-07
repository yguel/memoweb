//! Copying what is on screen.
//!
//! Everything memoweb shows is something the user may want to paste
//! elsewhere: a title into a note, an address into a terminal, a file name
//! into a message. Selecting text with the mouse is not enough, because a
//! title elided at the column edge would be copied elided, and a label
//! squeezed between two buttons is awkward to drag across.
//!
//! So every piece of text carries a right-click menu offering the value in
//! full. The helpers here are the only way that menu is built, so the
//! wording stays the same everywhere and a new widget cannot forget it.

use egui::{Label, Response, Sense, Ui, WidgetText};

/// The menu a right-click opens, with one entry per thing worth copying.
pub struct Copying<'a> {
    ui: &'a mut Ui,
}

impl Copying<'_> {
    /// Offer one value under the name `what`: "the title", "the address".
    ///
    /// The value is read only when the entry is clicked, so an entry may
    /// gather something expensive — every address of a window, say — without
    /// costing anything on the frames where the menu is closed.
    pub fn offer(&mut self, what: &str, value: impl FnOnce() -> String) {
        if self.ui.button(format!("Copy {what}")).clicked() {
            self.ui.ctx().copy_text(value());
            self.ui.close();
        }
    }
}

/// Hang a copy menu on a widget that already senses clicks.
///
/// Buttons, hyperlinks, selectable labels and collapsing headers all do; a
/// plain label does not, which is what [`label`] and [`styled`] are for.
pub fn menu(response: &Response, entries: impl FnOnce(&mut Copying<'_>)) {
    response.context_menu(|ui| {
        let mut copying = Copying { ui };
        entries(&mut copying);
    });
}

/// A label that senses clicks, so a copy menu can hang on it.
///
/// It is drawn exactly like a plain label; only the right button answers.
pub fn clickable(ui: &mut Ui, text: impl Into<WidgetText>) -> Response {
    return ui.add(Label::new(text).sense(Sense::click()));
}

/// A label whose own text is what a right-click copies.
pub fn label(ui: &mut Ui, text: impl Into<String>) -> Response {
    let text = text.into();
    let response = clickable(ui, text.clone());
    menu(&response, |copying| {
        copying.offer("this", || return text);
    });
    return response;
}

/// A styled label — weak, strong, monospace — and the value it stands for.
///
/// The value is given separately because what is drawn is often shortened:
/// copying has to yield the whole of it.
pub fn styled(ui: &mut Ui, text: impl Into<WidgetText>, what: &str, value: &str) -> Response {
    let response = clickable(ui, text);
    menu(&response, |copying| {
        copying.offer(what, || return value.to_string());
    });
    return response;
}
