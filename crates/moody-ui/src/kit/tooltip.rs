//! The tooltip (the design page, section `mouse`): after a rest of the pointer on anything
//! with a name, its name, its key and its action id in small. No icon is drawn without one.

use crate::pointer::Pointer;
use crate::theme::Theme;
use eframe::egui::{self, Rect};

pub(crate) const NAME_FONT: f32 = 12.0;
pub(crate) const KEY_FONT: f32 = 11.0;
pub(crate) const ACTION_FONT: f32 = 10.0;

/// After a rest of the pointer on `rect`, its name, its key and its action. Nothing is said
/// of what lies under the palette or a menu: `pointer` is the zone's, from `App::pointer_in`.
pub(crate) fn tooltip(
    ui: &egui::Ui,
    theme: &Theme,
    pointer: &Pointer,
    rect: Rect,
    (name, key, action): (&str, Option<&str>, &str),
) {
    // Named by its control, not by what it says: a tip whose words a press changed ("Show"
    // to "Hide") is the same tip, and changes in place.
    let id = ui.scope_id().with(("tooltip", rect.min.x.to_bits(), rect.min.y.to_bits()));
    show(ui, pointer, rect, id, |ui| body(ui, theme, (name, key, action)));
}

/// `contents` in a tip under `rect` once the pointer has rested on it as long as the style's
/// delay, from the zone's `pointer`: egui is not asked whether it hovers. Once up it stays
/// while the pointer is on `rect`, through a press and a move (`Pointer::tipped`).
pub(crate) fn show(ui: &egui::Ui, pointer: &Pointer, rect: Rect, id: egui::Id, contents: impl FnOnce(&mut egui::Ui)) {
    if pointer.over.is_none_or(|p| !rect.contains(p)) {
        return;
    }
    let wait = ui.style().interaction.tooltip_delay as f64 - pointer.still;
    if wait > 0.0 && pointer.tipped != Some(rect) {
        ui.ctx().request_repaint_after_secs(wait as f32);
        return;
    }
    crate::pointer::set_tip_up(ui.ctx(), Some(rect));
    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, egui::PopupAnchor::ParentRect(rect)).show(contents);
}

/// What a tooltip holds, laid out in `ui`: for a tip shown by other means.
pub(crate) fn body(ui: &mut egui::Ui, theme: &Theme, (name, key, action): (&str, Option<&str>, &str)) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).color(theme.text).size(NAME_FONT));
        if let Some(key) = key {
            ui.label(egui::RichText::new(key).color(theme.dim).monospace().size(KEY_FONT));
        }
        if !action.is_empty() {
            ui.label(egui::RichText::new(action).color(theme.faint).monospace().size(ACTION_FONT));
        }
    });
}
