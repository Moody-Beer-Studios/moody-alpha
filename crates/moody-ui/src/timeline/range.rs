//! The ruler and the time range: placing the playhead from the ruler, drawing the range
//! and dragging its edges, and drawing it over the lanes and in the ruler.

use super::{BAND_BOTTOM, BAND_TOP, Frame, Press, RULER_H};
use crate::app::App;
use crate::gestures::CMD;
use crate::gestures::{Kind, lanes, ruler};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Shape, Stroke, pos2};
use serde_json::json;

impl App {
    /// What a key for a range operation says when there is nothing for it to work on,
    /// where the action alone would do nothing without a word: `⌘C` with items selected
    /// and no range is the likely case. None when it can run.
    pub(crate) fn range_key_refused(&self, id: &str) -> Option<String> {
        const ON_RANGE: [&str; 5] = ["range.cut", "range.copy", "range.delete_time", "range.insert_silence", "range.duplicate"];
        let title = self.session.action(id)?.title;
        if ON_RANGE.contains(&id) && self.session.view().range.is_none() {
            return Some(format!(
                "{title} works on a time range across all tracks: draw one in the lower half of the ruler, or ⇧⌥-drag in the lanes"
            ));
        }
        if id == "range.paste" && self.session.clipboard().is_none() {
            return Some(match self.session.note_clip() {
                Some(_) => format!("{title}: notes were copied last, which are pasted in the Editor"),
                None => format!("{title}: no time has been copied; Copy time keeps the time range to paste"),
            });
        }
        None
    }

    /// Where the markers of the range's start and end are in the ruler: on their edge, in
    /// the lower half of the ruler.
    pub(crate) fn range_markers(&self, lanes: Rect) -> Option<(Pos2, Pos2)> {
        let (start, end) = self.session.view().range?;
        let y = self.ruler_rect(lanes).top() + RULER_H * 0.75;
        let x = |t: f64| self.x_of(lanes, t);
        Some((pos2(x(start), y), pos2(x(end), y)))
    }

    /// Where the range's band is in the ruler, left and right: the range, or the one that
    /// was turned off.
    pub(crate) fn ruler_band(&self, lanes: Rect) -> Option<(f32, f32)> {
        let view = self.session.view();
        let (start, end) = view.range.or(view.range_off)?;
        let x = |t: f64| self.x_of(lanes, t);
        Some((x(start), x(end)))
    }

    /// The range over the lanes as a quiet band, and in the ruler as a band between two
    /// markers that point inward, in the accent colour so they are not taken for the
    /// playhead. Each marker has its position, bars.beats, when there is room; when there
    /// is not, one label with the length takes their place.
    pub(super) fn draw_range(&self, painter: &egui::Painter, lane_clip: &egui::Painter, rect: Rect, lanes: Rect) {
        let Some((start, end)) = self.session.view().range else {
            // A range that is off leaves an outline in the ruler, to click it on again.
            if let Some((x0, x1)) = self.ruler_band(lanes) {
                let band = Rect::from_min_max(pos2(x0, rect.top() + BAND_TOP), pos2(x1.max(x0 + 1.0), rect.top() + BAND_BOTTOM));
                let ruler = painter
                    .with_clip_rect(Rect::from_min_max(pos2(lanes.left(), rect.top()), pos2(rect.right(), rect.top() + RULER_H)));
                ruler.rect_filled(band, 0.0, self.theme.faint.gamma_multiply(0.25));
                ruler.rect_stroke(band, 0.0, Stroke::new(1.0, self.theme.faint), egui::StrokeKind::Inside);
            }
            return;
        };
        let Some((a, b)) = self.range_markers(lanes) else { return };
        let (x0, x1) = (a.x, b.x);
        lane_clip.rect_filled(
            Rect::from_min_max(pos2(x0, lanes.top()), pos2(x1, lanes.bottom())),
            0.0,
            self.theme.accent.gamma_multiply(0.12),
        );
        for x in [x0, x1] {
            lane_clip.line_segment([pos2(x, lanes.top()), pos2(x, lanes.bottom())], Stroke::new(1.0, self.theme.accent));
        }
        let ruler = painter.with_clip_rect(Rect::from_min_max(
            pos2(lanes.left(), rect.top() + BAND_TOP),
            pos2(rect.right(), rect.top() + RULER_H),
        ));
        let (top, bottom) = (rect.top() + BAND_TOP, rect.top() + BAND_BOTTOM);
        // A looping range is the stronger band.
        let fill = if self.looping() { 0.5 } else { 0.3 };
        ruler.rect_filled(
            Rect::from_min_max(pos2(x0, top), pos2(x1.max(x0 + 1.0), bottom)),
            0.0,
            self.theme.accent.gamma_multiply(fill),
        );
        for (x, dir) in [(x0, 1.0), (x1, -1.0)] {
            // Inside the band, so that a range from the first bar has its edge whole.
            let edge = Rect::from_two_pos(pos2(x, top), pos2(x + dir * 2.0, bottom));
            ruler.rect_filled(edge, 0.0, self.theme.accent);
            let flag = vec![pos2(x, top), pos2(x + dir * 6.0, top), pos2(x, top + 6.0)];
            ruler.add(Shape::convex_polygon(flag, self.theme.accent, Stroke::NONE));
        }
        let font = FontId::monospace(9.0);
        let width = |text: &str| text.chars().count() as f32 * 5.4;
        let (first, last) = (self.ruler_position(start), self.ruler_position(end));
        let (bars, beats) = self.range_len(start, end);
        let len = format!("{bars}.{beats}");
        let y = (top + bottom) * 0.5;
        let room = x1 - x0 - 2.0 * 9.0;
        if room >= width(&first) + width(&last) + 6.0 {
            let left = x0.max(lanes.left());
            ruler.text(pos2(left + 9.0, y), Align2::LEFT_CENTER, first, font.clone(), self.theme.text);
            ruler.text(pos2(x1 - 9.0, y), Align2::RIGHT_CENTER, last, font, self.theme.text);
        } else if x1 - x0 >= width(&len) + 6.0 {
            ruler.text(pos2((x0 + x1) * 0.5, y), Align2::CENTER_CENTER, len, font, self.theme.text);
        } else {
            // Too narrow to hold it: the length goes beside the end marker.
            ruler.text(pos2(x1 + 5.0, y), Align2::LEFT_CENTER, len, font, self.theme.text);
        }
    }

    /// The far end of the range when `p` is on one of its markers in the ruler, which a
    /// drag then moves.
    pub(super) fn marker_at(&self, p: Pos2, lanes: Rect) -> Option<f64> {
        let (start, end) = self.session.view().range?;
        let (a, b) = self.range_markers(lanes)?;
        let ruler = self.ruler_rect(lanes);
        let near = |m: Pos2| (m.x - p.x).abs() <= 6.0 && p.y >= ruler.top() + RULER_H * 0.5 && p.y < ruler.bottom();
        match (near(a), near(b)) {
            (true, true) => Some(if (a.x - p.x).abs() <= (b.x - p.x).abs() { end } else { start }),
            (true, false) => Some(end),
            (false, true) => Some(start),
            _ => None,
        }
    }

    /// The time a press on the range starts from: the far end when `p` is on an edge of
    /// the range in the lanes, else the snapped time under `p`.
    pub(super) fn range_anchor(&self, p: Pos2, lanes: Rect, snap: bool) -> (f64, bool) {
        let at = |app: &Self| app.place_near(app.time_of(lanes, p.x), snap, &app.snap_points(false, false));
        let x = |t: f64| self.x_of(lanes, t);
        let edge =
            self.session.view().range.filter(|_| lanes.contains(p)).and_then(|(a, b)| {
                [(a, b), (b, a)].into_iter().find(|(near, _)| (x(*near) - p.x).abs() <= 5.0).map(|(_, far)| far)
            });
        match edge {
            Some(far) => (far, true),
            None => (at(self), false),
        }
    }

    /// The edges of the items of the track under `p` in the lanes (its lanes of takes
    /// too), and its transients while they are shown; none when `p` is not on a track.
    fn edges_on_track_at(&self, p: Pos2, lanes: Rect) -> Vec<f64> {
        if !lanes.contains(p) {
            return Vec::new();
        }
        let rows = self.rows();
        let project = self.session.project();
        let spot = self.spot(p.y - lanes.top() + self.scroll_y);
        let Some(track) = spot.and_then(|spot| rows.get(spot.row)).and_then(|(id, _)| project.track(*id)) else {
            return Vec::new();
        };
        let mut points: Vec<f64> = track.items().flat_map(|item| [item.start, item.end()]).collect();
        for item in track.items() {
            points.extend(self.shown_transients(item));
        }
        points
    }

    /// Draws the range from its anchor to the pointer, as the action that sets it.
    pub(super) fn drag_range(&mut self, p: Pos2, lanes: Rect, snap: bool) {
        let Press::Range { anchor, at, moved, .. } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (anchor, from_ruler) = (*anchor, at.y < lanes.top());
        self.does_live(Kind::Drag, CMD);
        // A range drawn from the ruler snaps to the grid; to the edges of items only where
        // the pointer has gone down onto a track and is near one of its items' edges.
        let points = if from_ruler { self.edges_on_track_at(p, lanes) } else { self.snap_points(false, false) };
        let t = self.place_near(self.time_of(lanes, p.x), snap, &points);
        if (t - anchor).abs() > 1e-6 {
            self.act("range.set", json!({ "start": t.min(anchor), "end": t.max(anchor) }));
        }
    }

    /// A press in the ruler. A marker of the range moves that edge; elsewhere the press
    /// places the playhead, and in the lower half draws the range; `⌥` in the upper half
    /// listens.
    pub(super) fn press_ruler(&mut self, f: &Frame, p: Pos2) -> bool {
        let (rect, lanes, snap) = (f.rect, f.lanes, f.snap);
        if !(p.y < rect.top() + RULER_H && p.x >= lanes.left()) {
            return false;
        }
        if let Some(anchor) = self.marker_at(p, lanes) {
            // A marker of the range moves that edge and leaves the playhead alone.
            let before = self.session.view().range;
            self.press_on(ruler::FLAG);
            self.press = Press::Range { anchor, at: p, moved: false, before, click_clears: false, click_toggles: false };
            return true;
        }
        // A click on the range's band turns it off, or on again; the playhead stays.
        let on_band = p.y > rect.top() + RULER_H * 0.5 && self.ruler_band(lanes).is_some_and(|(x0, x1)| p.x >= x0 && p.x <= x1);
        let lower = p.y > rect.top() + RULER_H * 0.5;
        self.press_on(if on_band {
            ruler::BAND
        } else if lower {
            ruler::LOWER
        } else {
            ruler::UPPER
        });
        // `⌥` held in the upper half listens: the whole mix from there until let go, then
        // the playhead and the transport as they were (`#tools`).
        let m = f.mods;
        if !on_band && !lower && m.alt && !m.command && !m.shift && !m.ctrl {
            self.start_listen(f, p);
            return true;
        }
        if !on_band {
            self.does(Kind::Click);
            // The range's half of the ruler is on the grid alone, where a range drawn from it starts.
            let points = if lower { Vec::new() } else { self.snap_points(false, false) };
            let at = self.place_near(self.time_of(lanes, p.x), snap, &points);
            self.act("cursor.set", json!({ "seconds": at }));
        }
        // The lower half of the ruler draws the range; its upper half only places the
        // playhead.
        if lower {
            let anchor = self.place(self.time_of(lanes, p.x), snap);
            let before = self.session.view().range;
            self.press = Press::Range { anchor, at: p, moved: false, before, click_clears: false, click_toggles: on_band };
        }
        true
    }

    /// A `⇧⌥`-press in the lanes draws the range from anywhere, or moves the edge it is on
    /// (`#tools`).
    pub(super) fn press_range_pencil(&mut self, f: &Frame, p: Pos2) -> bool {
        if !(f.mods.shift && f.mods.alt && !f.mods.ctrl && f.lanes.contains(p)) {
            return false;
        }
        let (anchor, edge) = self.range_anchor(p, f.lanes, f.snap);
        let before = self.session.view().range;
        self.press_on(if edge { lanes::RANGE_EDGE } else { lanes::RANGED });
        self.range_on_folder(f.lanes, p);
        self.press = Press::Range { anchor, at: p, moved: false, before, click_clears: !edge, click_toggles: false };
        true
    }
}
