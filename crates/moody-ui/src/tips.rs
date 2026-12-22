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
    /// The action whose key does the same for what is selected, where `action` has none.
    or_key_of: Option<&'static str>,
}

impl App {
    /// A tooltip on `rect`, with `name`, the key of `action` and `action`, when the zone's
    /// `pointer` is over it.
    pub(crate) fn tip(&self, pointer: &Pointer, rect: Rect, name: impl Into<String>, action: &'static str) {
        if pointer.over.is_some_and(|p| rect.contains(p)) {
            *self.tip.borrow_mut() = Some(Tip { pointer: *pointer, rect, name: name.into(), action, or_key_of: None });
        }
    }

    /// A tooltip on `rect` named as `action` is in the menus.
    pub(crate) fn tip_of(&self, pointer: &Pointer, rect: Rect, action: &'static str) {
        if pointer.over.is_some_and(|p| rect.contains(p)) {
            let name = self.entry_of(action).map_or_else(|| action.to_string(), |e| e.title.to_string());
            self.tip(pointer, rect, name, action);
        }
    }

    /// `tip_of`, for a control whose key belongs to another action, `other`, that does the
    /// same for what is selected: a key of `action` itself still goes first.
    pub(crate) fn tip_or_key_of(&self, pointer: &Pointer, rect: Rect, action: &'static str, other: &'static str) {
        if pointer.over.is_some_and(|p| rect.contains(p)) {
            self.tip_of(pointer, rect, action);
            if let Some(tip) = self.tip.borrow_mut().as_mut() {
                tip.or_key_of = Some(other);
            }
        }
    }

    /// Shows the tip a zone asked for, after its rest.
    pub(crate) fn show_tip(&self, ui: &egui::Ui) {
        if let Some(tip) = self.tip.borrow_mut().take() {
            let key = if tip.action.is_empty() { None } else { self.key_label(tip.action) };
            let key = key.or_else(|| tip.or_key_of.and_then(|other| self.key_label(other)));
            crate::kit::tooltip(ui, &self.theme, &tip.pointer, tip.rect, (&tip.name, key.as_deref(), tip.action));
        }
    }
}
