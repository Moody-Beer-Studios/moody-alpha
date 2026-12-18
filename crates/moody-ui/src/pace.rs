//! How soon the window comes round again on its own. In front it redraws as often as what
//! moves asks: the playhead at the display's rate, the meters at 30 a second, so that it
//! feels smooth under the hand. Behind another app nobody works it and few watch it closely,
//! and every frame lays out and draws the whole window, so what moves comes round ten times
//! a second and the idle tick once a second: the device checks and the file watchers can
//! wait that long. What finishes work (a recording's post-roll, a load, a measurement)
//! keeps its own pace, and coming back to the front is an event that redraws at once.
//!
//! "In front" is Moody or the helper of one of its plug-ins being the active app: at a
//! plug-in's editor the meters and the playhead are still Moody's to show.

use std::time::Duration;

use eframe::egui;

use crate::app::App;

/// The least wait between frames of what moves while Moody is behind another app.
pub(crate) const BEHIND: Duration = Duration::from_millis(100);

/// The idle tick in front, which notices device changes and edited files.
pub(crate) const IDLE: Duration = Duration::from_millis(250);

/// The idle tick behind another app.
pub(crate) const BEHIND_IDLE: Duration = Duration::from_secs(1);

impl App {
    /// The window comes round once more at once, or behind another app after `BEHIND`.
    pub(crate) fn repaint_moving(&self, ctx: &egui::Context) {
        match self.in_front {
            true => ctx.request_repaint(),
            false => ctx.request_repaint_after(BEHIND),
        }
    }

    /// The window comes round once more after `wait`, and behind another app after at
    /// least `BEHIND`.
    pub(crate) fn repaint_moving_after(&self, ctx: &egui::Context, wait: Duration) {
        ctx.request_repaint_after(if self.in_front { wait } else { wait.max(BEHIND) });
    }

    /// The window comes round while nothing moves, to keep ticking.
    pub(crate) fn repaint_idle(&self, ctx: &egui::Context) {
        ctx.request_repaint_after(if self.in_front { IDLE } else { BEHIND_IDLE });
    }
}
