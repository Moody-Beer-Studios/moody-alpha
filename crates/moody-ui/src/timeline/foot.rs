//! The foot of the track list (T-10, T-8): a line pinned under the headers, there while
//! tracks (or the master's or the monitor's row) are hidden or a visibility set is shown. It names the set ("Vocals", ", changed"
//! once a track has been hidden or shown on top of it), says how many tracks are hidden
//! and of them how many are armed or soloed (they still record and play), and that the
//! monitor is muted while its row is hidden; a click on it shows them all again. It stays in sight however far the list is scrolled, and is drawn
//! as a bar of its own, not a track: no colour, no buttons, the background's colour. The
//! master's and the monitor's pinned rows (`pinned.rs`) stand over it, and the tracks'
//! lanes end above those.

use super::Frame;
use crate::app::App;
use crate::gestures::{Kind, headers};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2};
use egui::text::{LayoutJob, TextFormat, TextWrapping};

pub(crate) const FOOT_H: f32 = 24.0;
const SHOW_ALL: &str = "Show all";

/// What the foot says.
struct Said {
    set: Option<(String, bool)>,
    hidden: usize,
    armed: usize,
    soloed: usize,
    /// The monitor's row is hidden with its Mute on: nothing is heard, and its M is out of sight.
    muted: bool,
}

impl App {
    fn foot_said(&self) -> Option<Said> {
        let view = self.session.view();
        let project = self.session.project();
        let hidden = view.hidden_tracks(project);
        let set = view.set_status(project).map(|(set, same)| (set.name.clone(), same));
        let ends = view.hidden_ends();
        if hidden.is_empty() && ends == 0 && set.is_none() {
            return None;
        }
        let armed = hidden.iter().filter(|t| t.props.armed).count();
        let soloed = hidden.iter().filter(|t| t.props.solo).count();
        let muted = view.monitor_hidden && self.monitor_section().mute;
        Some(Said { set, hidden: hidden.len() + ends, armed, soloed, muted })
    }

    /// How high the foot is; 0 while there is none.
    pub(super) fn foot_height(&self) -> f32 {
        self.foot_said().map_or(0.0, |said| if said.set.is_some() && said.hidden > 0 { 2.0 * FOOT_H } else { FOOT_H })
    }

    /// Where the foot of the track list is, while it is there: under the headers, at the
    /// bottom of the timeline. A line, or two when it names a set and counts hidden tracks:
    /// the set's name above, so that a long one never pushes the count out of sight.
    pub(crate) fn foot_rect(&self) -> Option<Rect> {
        let said = self.foot_said()?;
        let lines = if said.set.is_some() && said.hidden > 0 { 2.0 } else { 1.0 };
        let (window, right) = (self.window, self.lanes.left() - 1.0);
        Some(Rect::from_min_max(pos2(window.left(), window.bottom() - FOOT_H * lines), pos2(right, window.bottom())))
    }

    /// A press on the foot shows every hidden track; it is the foot's whatever it does.
    pub(super) fn press_foot(&mut self, _: &Frame, p: Pos2) -> bool {
        if !self.foot_rect().is_some_and(|r| r.contains(p)) {
            return false;
        }
        self.press_on(headers::FOOT);
        if self.foot_said().is_some_and(|s| s.hidden > 0) {
            self.does(Kind::Click);
            self.act("track.show_all", serde_json::Value::Null);
        }
        true
    }

    /// Over the headers, so that the last of them goes under it rather than over it.
    pub(super) fn draw_foot(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        let (Some(said), Some(foot)) = (self.foot_said(), self.foot_rect()) else { return };
        let t = &self.theme;
        let lit = said.hidden > 0 && hover.is_some_and(|p| foot.contains(p));
        painter.rect_filled(foot, 0.0, if lit { t.panel } else { t.bg });
        painter.line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, t.line));
        let font = FontId::proportional(11.0);
        let (left, mut right) = (foot.left() + 10.0, foot.right() - 8.0);
        let line = |job: LayoutJob, cy: f32, right: f32| {
            let mut job = job;
            job.wrap = TextWrapping::truncate_at_width((right - left).max(0.0));
            let galley = painter.layout_job(job);
            painter.galley(pos2(left, cy - galley.size().y * 0.5), galley, t.text);
        };
        let append = |job: &mut LayoutJob, text: &str, colour| {
            let sep = if job.text.is_empty() { "" } else { " · " };
            job.append(&format!("{sep}{text}"), 0.0, TextFormat::simple(font.clone(), colour));
        };
        let bottom = foot.bottom() - FOOT_H * 0.5;
        if let Some((name, same)) = &said.set {
            let mut job = LayoutJob::default();
            append(&mut job, name, t.text);
            if !same {
                append(&mut job, "changed", t.dim);
            }
            line(job, foot.top() + FOOT_H * 0.5, right);
        }
        if said.hidden == 0 {
            return;
        }
        let ink = if lit { t.text } else { t.accent };
        let shown = painter.text(pos2(right, bottom), Align2::RIGHT_CENTER, SHOW_ALL, font.clone(), ink);
        right = shown.left() - 8.0;
        let mut job = LayoutJob::default();
        append(&mut job, &format!("{} hidden", said.hidden), t.dim);
        // What a hidden track still does that would surprise: recording, silencing the rest.
        if said.armed > 0 {
            append(&mut job, &format!("{} armed", said.armed), t.armed);
        }
        if said.soloed > 0 {
            append(&mut job, &format!("{} soloed", said.soloed), t.solo);
        }
        if said.muted {
            append(&mut job, "monitor muted", t.mute_fill);
        }
        line(job, bottom, right);
    }
}
