//! The window's title bar on macOS (the design page, section `top`: the mock's
//! `.titlebar`). The system's bar is made see-through and the content runs under it, so the
//! bar is drawn here in the interface's colours, with the system's lights over its left end.
//! Since the content now takes the presses there, moving and zooming the window are this
//! part's to do (the table of gestures, `TITLE_BAR`).
//!
//! A window of its own (a panel's, the Comments, Properties) has the same bar with its own
//! title, so that every window of Moody's wears the main one's frame: the system's lights on
//! the left, the bar in the interface's colours. Elsewhere they keep the system's own frame.

use crate::app::App;
use crate::gestures::{Kind, overlays::TITLE_BAR};
use crate::pointer::Part;
use eframe::egui::{self, Align2, FontId};

/// As high as the system's own bar, so its lights sit in the middle of it.
pub(crate) const HEIGHT: f32 = 28.0;
const FONT: f32 = 12.0;

impl App {
    /// Draws the title bar or not, as `Options::title_bar` says at the start: for a test of
    /// the bar, which the rig leaves out.
    pub fn set_title_bar(&mut self, on: bool) {
        self.title_bar = on;
    }

    /// Whether the title bar is drawn this frame: not in full screen, where the system
    /// shows its own bar over the window when the pointer goes to the top.
    pub(crate) fn title_bar_shown(&self, ctx: &egui::Context) -> bool {
        self.title_bar && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    }

    /// A window of its own dressed as the main one where the main one draws its bar: the
    /// system's bar see-through over the content, which draws it (`second_title_bar`).
    /// Elsewhere these do nothing.
    pub(crate) fn dressed(&self, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        match self.title_bar {
            true => builder.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false),
            false => builder,
        }
    }

    /// The bar over a window of its own, `title` in the middle of it.
    pub(crate) fn second_title_bar(&mut self, ui: &mut egui::Ui, title: &str) {
        egui::Panel::top("title")
            .exact_size(HEIGHT)
            .resizable(false)
            .frame(egui::Frame::new().fill(self.theme.panel))
            .show(ui, |ui| self.title_bar_titled(ui, title));
    }

    pub(crate) fn title_bar(&mut self, ui: &mut egui::Ui) {
        let title = self.window_title.clone();
        self.title_bar_titled(ui, &title);
    }

    fn title_bar_titled(&mut self, ui: &mut egui::Ui, title: &str) {
        let rect = ui.max_rect();
        draw(ui.painter(), &self.theme, rect, title);
        let pointer = self.pointer_in(Part::Title, rect);
        if pointer.press().is_none() {
            return;
        }
        self.press_on(TITLE_BAR);
        let ctx = ui.ctx().clone();
        let double = self.title_pressed.is_some_and(|at| pointer.now - at < crate::panel::DOUBLE_CLICK);
        if double {
            self.does(Kind::Double);
            self.title_pressed = None;
            let zoomed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!zoomed));
        } else {
            self.does(Kind::Drag);
            self.title_pressed = Some(pointer.now);
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            self.hand.hand_over();
        }
    }
}

/// The bar's title in the middle of `rect`. Its foot is the panel's line, as the top bar's.
pub(crate) fn draw(painter: &egui::Painter, t: &crate::theme::Theme, rect: egui::Rect, title: &str) {
    painter.text(rect.center(), Align2::CENTER_CENTER, title, FontId::proportional(FONT), t.dim);
}
