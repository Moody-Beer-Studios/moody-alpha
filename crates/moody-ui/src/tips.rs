//! Tooltips asked for while a zone is drawn, where there is a painter and no `Ui` at hand:
//! the zone names the rect, and the tip is shown once the zone is drawn (`show_tip`).

use crate::app::App;
use crate::pointer::Pointer;
use eframe::egui::{self, Rect};

pub(crate) struct Tip {
    pointer: Pointer,
    rect: Rect,
    name: String,
    action: &'static str,
}

impl App {
    /// A tooltip on `rect`, with `name`, the key of `action` and `action`, when the zone's
    /// `pointer` is over it.
    pub(crate) fn tip(&self, pointer: &Pointer, rect: Rect, name: impl Into<String>, action: &'static str) {
        if pointer.over.is_some_and(|p| rect.contains(p)) {
            *self.tip.borrow_mut() = Some(Tip { pointer: *pointer, rect, name: name.into(), action });
        }
    }

    /// A tooltip on `rect` named as `action` is in the menus.
    pub(crate) fn tip_of(&self, pointer: &Pointer, rect: Rect, action: &'static str) {
        if pointer.over.is_some_and(|p| rect.contains(p)) {
            let name = self.entry_of(action).map_or_else(|| action.to_string(), |e| e.title.to_string());
            self.tip(pointer, rect, name, action);
        }
    }

    /// Shows the tip a zone asked for, after its rest.
    pub(crate) fn show_tip(&self, ui: &egui::Ui) {
        if let Some(tip) = self.tip.borrow_mut().take() {
            let key = if tip.action.is_empty() { None } else { self.key_label(tip.action) };
            crate::kit::tooltip(ui, &self.theme, &tip.pointer, tip.rect, (&tip.name, key.as_deref(), tip.action));
        }
    }
}
