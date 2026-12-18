//! Automation rows in the timeline (X-7): under a track's take rows while the track's
//! automation is shown (its header's icon; `A` for every track), one row per lane that is
//! not hidden, with a header of its own (`autohead.rs`). Where a row and its points are is
//! `AutoRowLayout`, which drawing, pressing and the tests share. A press picks points (`⇧` adds), drags them, and draws a rubber
//! band over them from empty space. `⌥` is the pencil: it adds a point with a click and
//! draws a stretch with a drag: a point on each grid line the hand passed (`⌘`: wherever
//! it went), less those a straight line between the others gives back, so that a ramp is
//! two points and a curve a handful; on a point it deletes it. `⇧⌥` inside the time range
//! drags the automation there. On the curve between two points `⌥`-dragging up or
//! down bends (as a fade's handle bends a fade: the curve follows the hand) and
//! `⌥`-double-click straightens. Without `⌥` a drag on the line lifts it (`#autoedit`): the
//! selected points when both its ends are selected, else its two, with a new point just
//! outside each edge. Two or more selected points get a box with four handles that tilt,
//! scale and squeeze them. A point under the pointer has its bar and value written beside
//! it. Each gesture is an action, previewed while it lasts, and one undo step.

use super::draw::{Paint, TrackRow};
use super::{Frame, Press, Release};
use crate::app::App;
use crate::gestures::{CMD, SHIFT};
use crate::gestures::{Kind, automation as on};
use crate::takes::Row;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2};
use moody_model::{AutoId, AutoLane, AutoMode, AutoPoint, TrackId, automation::thin};
use serde_json::json;

/// The actions an automation lane runs from a gesture rather than from a menu line: with
/// `menu::IN_PLACE`, how it is known that nothing is out of reach.
#[cfg(test)]
pub(crate) const AUTO_GESTURES: &[&str] = &[
    "automation.add_point",
    "automation.set_point",
    "automation.move_points",
    "automation.set_bend",
    "automation.delete_points",
    "automation.write",
    "automation.lift_points",
    "automation.shape_points",
    "automation.set_values",
    // The rows' own buttons, and the lists their name and "Add automation" open.
    "automation.show",
    "automation.set_target",
];

/// How near a point a press takes it, points.
const GRAB: f32 = 6.0;
/// What a drawn stroke leaves out when it is thinned: points that lie this
/// near, in points on screen, to a straight line between the ones kept; never less than
/// `STROKE_LEAST` of the control's travel, in a row so tall that a point is less.
const STROKE_THIN: f32 = 1.5;
const STROKE_LEAST: f64 = 0.004;
/// Grid lines a stroke puts points on, at most.
const STROKE_LINES: usize = 4096;
/// The box around selected points: how far it stands off them sideways and up and down,
/// and the least height it has. Its handles, drawn this big, are taken this near.
const BOX_PAD_X: f32 = 12.0;
const BOX_PAD_Y: f32 = 7.0;
const BOX_LEAST: f32 = 22.0;
const HANDLE: f32 = 7.0;
const HANDLE_GRAB: f32 = 9.0;

/// A handle on the box around two or more selected points of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TiltLeft,
    TiltRight,
    Scale,
    Squeeze,
}

impl Handle {
    pub const ALL: [Handle; 4] = [Handle::TiltLeft, Handle::Scale, Handle::TiltRight, Handle::Squeeze];

    fn place(self) -> crate::gestures::Place {
        match self {
            Handle::TiltLeft => on::TILT_LEFT,
            Handle::TiltRight => on::TILT_RIGHT,
            Handle::Scale => on::SCALE,
            Handle::Squeeze => on::SQUEEZE,
        }
    }

    /// What `automation.shape_points` calls it.
    fn shape(self) -> &'static str {
        match self {
            Handle::TiltLeft => "tilt_left",
            Handle::TiltRight => "tilt_right",
            Handle::Scale => "scale",
            Handle::Squeeze => "squeeze",
        }
    }

    /// What its tag says.
    pub fn says(self) -> &'static str {
        match self {
            Handle::TiltLeft => "Tilt the left end",
            Handle::TiltRight => "Tilt the right end",
            Handle::Scale => "Scale toward the floor",
            Handle::Squeeze => "Squeeze around the middle",
        }
    }
}

/// The box around the selected points of a row, two or more: dashed, with its handles.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeBox {
    pub rect: Rect,
    pub which: Vec<usize>,
}

impl ShapeBox {
    /// Where handle `h` is drawn.
    pub fn handle(&self, h: Handle) -> Pos2 {
        let r = self.rect;
        match h {
            Handle::TiltLeft => r.left_top(),
            Handle::TiltRight => r.right_top(),
            Handle::Scale => r.center_top(),
            Handle::Squeeze => r.right_center(),
        }
    }
}

/// Where an automation row is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoRowLayout {
    pub track: TrackId,
    pub lane: AutoId,
    /// The row's header, left of the lanes.
    pub head: Rect,
    /// The room of the dot that bypasses the row.
    pub dot: Rect,
    /// The name's room and the triangle's after it: a press opens the list of parameters.
    pub name: Rect,
    /// How many lines of the name the row has room for.
    pub lines: usize,
    /// W; on a frozen row the snowflake's place.
    pub write: Rect,
    /// The cross that hides the row, drawn while the pointer is on the row.
    pub hide: Rect,
    /// The value at the playhead as a bar, in the level's column.
    pub bar: Rect,
    /// Where the value is written under the bar, in a row of 40 points or more.
    pub value: Rect,
    /// A row of the chain's parameters on a frozen track: baked into the render.
    pub frozen: bool,
    /// The row in the lanes, as wide as they are.
    pub rect: Rect,
    /// Where values are drawn in `rect`: the least at its foot, the most at its top.
    pub plot: Rect,
}

impl AutoRowLayout {
    /// The height of a value at `pos` along the lane's control (0 to 1).
    pub fn y_of(&self, pos: f64) -> f32 {
        self.plot.bottom() - pos.clamp(0.0, 1.0) as f32 * self.plot.height()
    }

    /// Where along the lane's control a height is.
    pub fn pos_at(&self, y: f32) -> f64 {
        ((self.plot.bottom() - y) / self.plot.height().max(1.0)).clamp(0.0, 1.0) as f64
    }
}

/// Lays out automation row `n` of `row`, whose top is at `top` on screen.
fn row_layout(lanes: Rect, header_w: f32, row: &Row, n: usize, top: f32, frozen: bool) -> AutoRowLayout {
    let h = row.auto_h(n);
    let bottom = top + h - 1.0;
    let right = lanes.left() - 1.0;
    let [dot, name, write, hide, bar, value] = super::autohead::head_parts(lanes, header_w, row.depth, top, h);
    AutoRowLayout {
        track: row.track,
        lane: row.autos[n],
        head: Rect::from_min_max(pos2(lanes.left() - header_w, top), pos2(right, bottom)),
        dot,
        name,
        lines: super::autohead::name_lines(h),
        write,
        hide,
        bar,
        value,
        frozen,
        rect: Rect::from_min_max(pos2(lanes.left(), top), pos2(lanes.right(), bottom)),
        plot: Rect::from_min_max(pos2(lanes.left(), top + 5.0), pos2(lanes.right(), bottom - 4.0)),
    }
}

impl App {
    /// Every automation row shown, on screen, in the order of the tracks.
    pub(crate) fn auto_rows(&self, lanes: Rect) -> Vec<AutoRowLayout> {
        let mut out = Vec::new();
        for row in self.track_rows() {
            for n in 0..row.autos.len() {
                out.push(self.auto_layout(lanes, &row, n));
            }
        }
        out
    }

    /// Automation row `n` of `row`, on screen.
    pub(super) fn auto_layout(&self, lanes: Rect, row: &Row, n: usize) -> AutoRowLayout {
        let top = lanes.top() + row.auto_top(n) - self.scroll_y;
        // A frozen track's file holds what its chain's lanes did: those rows are baked in.
        let track = self.session.project().track(row.track);
        let chain = |t: &moody_model::Track| t.automation.lane(row.autos[n]).is_some_and(|l| l.target.in_chain());
        // Inside a frozen folder its fader and pan are in the folder's files too: every row
        // but the level of a send that leaves the folder, which plays after them.
        let project = self.session.project();
        let leaves = |t: &moody_model::Track, above: &moody_model::Track| {
            let target = t.automation.lane(row.autos[n]).map(|l| &l.target);
            let Some(moody_model::AutoTarget::Send { send }) = target else { return false };
            moody_engine::freeze::leaving(above).iter().any(|(_, s)| s.id == *send)
        };
        let inside = track.is_some_and(|t| project.frozen_above(t.id).is_some_and(|above| !leaves(t, above)));
        let frozen = inside || track.is_some_and(|t| t.props.freeze.is_some() && chain(t));
        row_layout(lanes, self.header_w, row, n, top, frozen)
    }

    /// The automation row under `p`, header or lane, when it is on screen.
    pub(crate) fn auto_row_at(&self, lanes: Rect, p: Pos2) -> Option<AutoRowLayout> {
        if p.y < lanes.top() || p.x >= lanes.right() {
            return None;
        }
        let rows = self.track_rows();
        let (row, n) = crate::takes::auto_spot_in(&rows, p.y - lanes.top() + self.scroll_y)?;
        Some(self.auto_layout(lanes, &rows[row], n))
    }

    /// Where point `point` of `lane` is drawn in `row`.
    pub(crate) fn auto_point_pos(&self, row: &AutoRowLayout, lane: &AutoLane, point: AutoPoint) -> Pos2 {
        pos2(self.x_of(row.rect, point.t), row.y_of(lane.position(point.v)))
    }

    /// The point of the lane in `row` under `p`, the nearest when several are.
    pub(crate) fn auto_point_at(&self, row: &AutoRowLayout, p: Pos2) -> Option<usize> {
        let (_, lane) = self.auto_lane(row.lane)?;
        let near = lane.points.iter().enumerate().map(|(n, pt)| (n, (self.auto_point_pos(row, lane, *pt) - p).length()));
        near.filter(|(_, d)| *d <= GRAB).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
    }

    /// The segment of the lane in `row` whose curve is under `p`, by the point it starts
    /// at, when it can be bent: not a jump, not level, not a stepped lane's.
    pub(crate) fn auto_segment_at(&self, row: &AutoRowLayout, p: Pos2) -> Option<usize> {
        let (_, lane) = self.auto_lane(row.lane)?;
        if lane.stepped() || super::controllers::blocks(lane) {
            return None;
        }
        let t = self.time_of(row.rect, p.x);
        let n = lane.points.partition_point(|q| q.t <= t).checked_sub(1)?;
        let (a, b) = (lane.points[n], *lane.points.get(n + 1)?);
        if b.t <= a.t || a.v == b.v {
            return None;
        }
        // The curve itself, not the height at the pointer: a bent one can be steep.
        let near = (-GRAB as i32..=GRAB as i32).filter_map(|dx| {
            let x = p.x + dx as f32;
            let v = lane.value_at(self.time_of(row.rect, x))?;
            Some((pos2(x, row.y_of(lane.position(v))) - p).length())
        });
        near.fold(f32::INFINITY, f32::min).le(&GRAB).then_some(n)
    }

    /// The line of the lane in `row` under `p`, by the point it starts at: within `GRAB` of
    /// the curve between two points, whatever way it goes. Not on a row drawn as blocks.
    pub(crate) fn auto_line_at(&self, row: &AutoRowLayout, p: Pos2) -> Option<usize> {
        let (_, lane) = self.auto_lane(row.lane)?;
        if super::controllers::blocks(lane) {
            return None;
        }
        let t = self.time_of(row.rect, p.x);
        let n = lane.points.partition_point(|q| q.t <= t).checked_sub(1)?;
        lane.points.get(n + 1)?;
        let near = (-GRAB as i32..=GRAB as i32).filter_map(|dx| {
            let x = p.x + dx as f32;
            let v = lane.value_at(self.time_of(row.rect, x))?;
            Some((pos2(x, row.y_of(lane.position(v))) - p).length())
        });
        near.fold(f32::INFINITY, f32::min).le(&GRAB).then_some(n)
    }

    /// What a drag on line `n` of `lane` lifts: the lane's selected points when both its
    /// ends are among them, else its two.
    pub(crate) fn auto_lift_set(&self, lane: AutoId, n: usize) -> Vec<usize> {
        let chosen = self.auto_selected(lane);
        match chosen.contains(&n) && chosen.contains(&(n + 1)) {
            true => chosen.into_iter().collect(),
            false => vec![n, n + 1],
        }
    }

    /// The box around the selected points of the lane in `row`, when two or more are
    /// selected and the row is not frozen or drawn as blocks.
    pub(crate) fn auto_box(&self, row: &AutoRowLayout) -> Option<ShapeBox> {
        let (_, lane) = self.auto_lane(row.lane)?;
        let which: Vec<usize> = self.auto_selected(row.lane).into_iter().collect();
        if which.len() < 2 || row.frozen || super::controllers::blocks(lane) {
            return None;
        }
        let at: Vec<Pos2> = which.iter().map(|n| self.auto_point_pos(row, lane, lane.points[*n])).collect();
        let (mut lo, mut hi) = (Pos2::new(f32::INFINITY, f32::INFINITY), Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
        for p in &at {
            (lo, hi) = (lo.min(*p), hi.max(*p));
        }
        let (mut top, mut bottom) = (lo.y - BOX_PAD_Y, hi.y + BOX_PAD_Y);
        if bottom - top < BOX_LEAST {
            let mid = (top + bottom) / 2.0;
            (top, bottom) = (mid - BOX_LEAST / 2.0, mid + BOX_LEAST / 2.0);
        }
        // The handles on its top stay in the row.
        let top = top.max(row.rect.top() + HANDLE / 2.0 + 1.0);
        let rect = Rect::from_min_max(pos2(lo.x - BOX_PAD_X, top), pos2(hi.x + BOX_PAD_X, bottom.max(top + 1.0)));
        Some(ShapeBox { rect, which })
    }

    /// The box around the selected points of lane `id`, while its row shows.
    pub fn auto_shape_box(&self, id: AutoId) -> Option<ShapeBox> {
        let row = self.auto_rows(self.layout().lanes).into_iter().find(|r| r.lane == id)?;
        self.auto_box(&row)
    }

    /// The handle of the box in `row` under `p`, with the box.
    pub(crate) fn auto_handle_at(&self, row: &AutoRowLayout, p: Pos2) -> Option<(Handle, ShapeBox)> {
        let b = self.auto_box(row)?;
        let h = Handle::ALL.into_iter().find(|h| (b.handle(*h) - p).abs().max_elem() <= HANDLE_GRAB)?;
        Some((h, b))
    }

    /// A time and a value from where the pointer is in `row`: the time on the grid unless
    /// `snap` is off.
    fn auto_at(&self, row: &AutoRowLayout, lane: &AutoLane, p: Pos2, snap: bool) -> AutoPoint {
        let t = self.place_near(self.time_of(row.rect, p.x), snap, &self.snap_points(false, false));
        AutoPoint::new(t, lane.value(row.pos_at(p.y)))
    }

    /// A press on an automation row: its header's controls (`autohead.rs`); in the lane,
    /// a point, the curve or empty space. Or on the row under them where one is added.
    /// Whether it was one.
    pub(super) fn press_automation(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(row) = self.auto_row_at(f.lanes, p) else { return self.press_auto_add(f, p) };
        if p.x < f.lanes.left() {
            self.press_auto_head(&row, p);
            return true;
        }
        // A handle of the box around the selected points, before a point.
        if let Some((handle, b)) = self.auto_handle_at(&row, p) {
            self.press_on(handle.place());
            self.press = Press::AutoShape { lane: row.lane, at: p, handle, which: b.which, moved: false };
            return true;
        }
        let hit = self.auto_point_at(&row, p);
        let m = f.mods;
        // The curve is the segment `⌥` bends where it can be bent, else the line a drag lifts.
        let line = self.auto_line_at(&row, p).filter(|_| !m.alt);
        let place = match hit {
            Some(_) => on::POINT,
            None if m.alt && self.auto_segment_at(&row, p).is_some() => on::SEGMENT,
            None if line.is_some() => on::LINE,
            None => on::EMPTY,
        };
        // `⇧⌥` inside the range takes hold of the row's automation there, to move it with
        // the range; outside it, the range is drawn as anywhere in the lanes.
        if m.shift && m.alt && !m.command && !m.ctrl {
            let t = self.time_of(f.lanes, p.x);
            let Some(range) = self.session.view().range.filter(|r| t >= r.0 && t <= r.1) else { return false };
            self.press_on(place);
            self.press = Press::AutoRange { lane: row.lane, at: p, moved: false, from: range };
            return true;
        }
        self.press_on(place);
        let Some((_, lane)) = self.auto_lane(row.lane).map(|(o, l)| (o, l.clone())) else { return true };
        if let (None, Some(n)) = (hit, line) {
            // What it lifts is known at the press; the selection becomes it once it moves.
            let which = self.auto_lift_set(row.lane, n);
            let from = self.time_of(row.rect, p.x);
            self.press = Press::AutoLift { lane: row.lane, at: p, orig: lane.points.clone(), which, from, moved: false };
            return true;
        }
        match (hit, self.auto_segment_at(&row, p).filter(|_| m.alt)) {
            // `⌥` takes away what it would draw: the point goes, at the press.
            (Some(n), _) if m.alt && !m.shift => {
                self.does(Kind::Click);
                self.autos.points.clear();
                self.act("automation.delete_points", json!({ "lane": row.lane.to_string(), "points": n.to_string() }));
            }
            (Some(n), _) => self.press_auto_point(row.lane, &lane, n, p, m),
            (None, Some(n)) => {
                // Up raises the curve, whichever way the segment goes.
                let up = if lane.points[n + 1].v > lane.points[n].v { 1.0 } else { -1.0 };
                self.press = Press::AutoBend { lane: row.lane, point: n, at: p, orig: lane.points[n].bend, up, moved: false };
            }
            // `⌥`, the pencil, draws.
            (None, None) if m.alt => self.press_auto_draw(&row, &lane, p, f.snap),
            (None, None) => {
                let add = m.shift || m.command;
                if !add {
                    self.autos.points.clear();
                }
                let base = self.autos.points.clone();
                self.press = Press::AutoEmpty { at: p, base, add, moved: false };
            }
        }
        true
    }

    /// A press that draws: a point if it is let go where it is, a stroke if it is dragged.
    fn press_auto_draw(&mut self, row: &AutoRowLayout, lane: &AutoLane, p: Pos2, snap: bool) {
        let first = self.auto_at(row, lane, p, snap);
        self.press = Press::AutoDraw { lane: row.lane, at: p, stroke: vec![first], last: first.t, moved: false };
    }

    /// The points a stroke writes: on each grid line it passed, at the height it had
    /// there, or with `snap` off wherever the hand went; then without those a straight line
    /// between the others gives back.
    fn stroke_points(&self, row: &AutoRowLayout, lane: &AutoLane, stroke: &[AutoPoint], snap: bool) -> Vec<AutoPoint> {
        let (Some(first), Some(last)) = (stroke.first(), stroke.last()) else { return Vec::new() };
        let tolerance = ((STROKE_THIN / row.plot.height().max(1.0)) as f64).max(STROKE_LEAST);
        if !snap {
            return thin(lane, stroke, tolerance);
        }
        // The stroke's height at a time, along the lane's law as it is drawn.
        let height = |t: f64| {
            let n = stroke.partition_point(|q| q.t < t);
            match (n.checked_sub(1).and_then(|n| stroke.get(n)), stroke.get(n)) {
                (Some(a), Some(b)) if b.t > a.t => {
                    let (pa, pb) = (lane.position(a.v), lane.position(b.v));
                    lane.value(pa + (pb - pa) * (t - a.t) / (b.t - a.t))
                }
                (_, Some(b)) => b.v,
                (Some(a), None) => a.v,
                (None, None) => first.v,
            }
        };
        let (tempo, grid) = (self.tempo(), self.snap_grid());
        let (from, to) = (self.place(first.t, true), self.place(last.t, true));
        let mut points = vec![AutoPoint::new(from, height(from))];
        let mut t = from;
        while t < to - 1e-9 && points.len() < STROKE_LINES {
            // The next line: the grid starts again at each bar, where a step may be cut short.
            let ahead = tempo.secs_at(tempo.beat_at(t) + grid);
            let next = self.place(ahead, true);
            t = if next > t + 1e-9 { next.min(to) } else { ahead.min(to) };
            points.push(AutoPoint::new(t, height(t)));
        }
        thin(lane, &points, tolerance)
    }

    /// A press on point `n`: `⇧` takes it in or out of the selection
    /// at once, `⌘` after the press (it may become a drag, where `⌘` suspends snap).
    fn press_auto_point(&mut self, id: AutoId, lane: &AutoLane, n: usize, p: Pos2, mods: egui::Modifiers) {
        let mut chosen = self.auto_selected(id);
        if mods.shift {
            self.does(Kind::Click);
            if !chosen.remove(&n) {
                chosen.insert(n);
            }
            self.autos.points.insert(id, chosen);
            return;
        }
        let release = match (mods.command, chosen.contains(&n)) {
            (true, true) => Release::Remove,
            (true, false) => {
                chosen.insert(n);
                Release::Keep
            }
            (false, true) => Release::Only,
            // A point that was not selected is the selection, in every lane.
            (false, false) => {
                self.autos.points.clear();
                chosen = [n].into();
                Release::Only
            }
        };
        self.autos.points.insert(id, chosen.clone());
        let which = chosen.into_iter().collect();
        let lanes: Vec<AutoId> = self.autos.points.keys().copied().filter(|other| *other != id).collect();
        let others = lanes.into_iter().filter_map(|other| {
            let points: Vec<usize> = self.auto_selected(other).into_iter().collect();
            let orig = self.auto_lane(other)?.1.points.clone();
            (!points.is_empty()).then_some((other, points, orig))
        });
        let others = others.collect();
        self.press =
            Press::AutoPoints { lane: id, at: p, orig: lane.points.clone(), grabbed: n, which, others, moved: false, release };
    }

    /// Follows a drag on an automation row: points, a drawn stroke, or the
    /// automation of the time range.
    pub(super) fn drag_automation(&mut self, p: Pos2, lanes: Rect, snap: bool, mods: egui::Modifiers) {
        if matches!(self.press, Press::AutoEmpty { .. }) {
            return self.drag_auto_band(p, lanes);
        }
        let at = match &mut self.press {
            Press::AutoPoints { at, moved, .. }
            | Press::AutoDraw { at, moved, .. }
            | Press::AutoRange { at, moved, .. }
            | Press::AutoLift { at, moved, .. }
            | Press::AutoShape { at, moved, .. }
            | Press::AutoBend { at, moved, .. } => {
                if !*moved && (p - *at).length() < 3.0 {
                    return;
                }
                *moved = true;
                *at
            }
            _ => return,
        };
        let id = match &self.press {
            Press::AutoPoints { lane, .. }
            | Press::AutoDraw { lane, .. }
            | Press::AutoRange { lane, .. }
            | Press::AutoLift { lane, .. }
            | Press::AutoShape { lane, .. }
            | Press::AutoBend { lane, .. } => *lane,
            _ => return,
        };
        let Some(row) = self.auto_rows(lanes).into_iter().find(|r| r.lane == id) else { return };
        // As it was when the gesture began: a preview changes it.
        let Some(lane) = self.rest_lane(id) else { return };
        self.does_live(Kind::Drag, CMD | SHIFT);
        // Up and down, ⇧ held makes it finer, read every frame: what was dragged before it
        // changed stays. Time goes with the pointer.
        let rise = -self.finer.moved(p, mods.shift, crate::finer::FINE).y as f64;
        let drawn = AutoPoint::new(self.time_of(row.rect, p.x).max(0.0), lane.value(row.pos_at(p.y)));
        match &mut self.press {
            Press::AutoPoints { orig, grabbed, which, others, .. } => {
                let (orig, grabbed, which, others) = (orig.clone(), *grabbed, which.clone(), others.clone());
                let by = rise / row.plot.height().max(1.0) as f64;
                let grabbed_at = orig[grabbed];
                let t = self.place_near(grabbed_at.t + (p.x - at.x) as f64 / self.pps, snap, &self.snap_points(false, false));
                let args = match which.as_slice() {
                    // With points of other lanes: all by the same time and part of their travel.
                    _ if !others.is_empty() => {
                        let all = std::iter::once((id, which.clone()))
                            .chain(others.iter().map(|(lane, points, _)| (*lane, points.clone())));
                        json!({ "picks": App::picks_arg(all), "seconds": t - grabbed_at.t, "by": by })
                    }
                    [one] => {
                        let value = lane.value(lane.position(orig[*one].v) + by);
                        json!({ "lane": id.to_string(), "point": one, "seconds": t.max(0.0), "value": value })
                    }
                    _ => {
                        let list: Vec<String> = which.iter().map(|n| n.to_string()).collect();
                        json!({ "lane": id.to_string(), "points": list.join(","), "seconds": t - grabbed_at.t, "by": by })
                    }
                };
                let action =
                    if which.len() == 1 && others.is_empty() { "automation.set_point" } else { "automation.move_points" };
                self.preview(action, args);
            }
            Press::AutoLift { orig, which, .. } => {
                let (orig, which) = (orig.clone(), which.clone());
                let by = rise / row.plot.height().max(1.0) as f64;
                let list: Vec<String> = which.iter().map(|n| n.to_string()).collect();
                self.preview("automation.lift_points", json!({ "lane": id.to_string(), "points": list.join(","), "by": by }));
                // The lifted points are the selection, where the new point before them put them.
                let first = orig[which[0]].t;
                let now = self.auto_lane(id).map(|(_, l)| l.points.clone()).unwrap_or_default();
                let before = |points: &[AutoPoint]| points.iter().filter(|q| q.t < first).count();
                let shift = before(&now).saturating_sub(before(&orig));
                self.autos.points.clear();
                self.autos.points.insert(id, which.iter().map(|n| n + shift).collect());
            }
            Press::AutoShape { handle, which, .. } => {
                let by = rise / row.plot.height().max(1.0) as f64;
                let list: Vec<String> = which.iter().map(|n| n.to_string()).collect();
                let args = json!({ "lane": id.to_string(), "points": list.join(","), "shape": handle.shape(), "by": by });
                self.preview("automation.shape_points", args);
            }
            Press::AutoBend { point, orig, up, .. } => {
                let by = rise / super::items::BEND_POINTS as f64;
                let bend = (*orig + *up * by).clamp(-1.0, 1.0);
                let args = json!({ "lane": id.to_string(), "point": *point, "bend": bend });
                self.preview("automation.set_bend", args);
            }
            Press::AutoDraw { stroke, last, .. } => {
                // The hand goes either way, and going back over the stroke draws it again:
                // what it has swept since it was last seen gives way to where it is.
                let (lo, hi) = (last.min(drawn.t), last.max(drawn.t));
                stroke.retain(|q| q.t <= lo || q.t >= hi);
                stroke.retain(|q| q.t != drawn.t);
                stroke.insert(stroke.partition_point(|q| q.t < drawn.t), drawn);
                *last = drawn.t;
                let stroke = stroke.clone();
                let points = self.stroke_points(&row, &lane, &stroke, snap);
                let (start, end) = (points[0].t, points[points.len() - 1].t);
                let text: Vec<String> = points.iter().map(|q| format!("{}:{}", q.t, q.v)).collect();
                if end > start {
                    let args = json!({ "lane": id.to_string(), "start": start, "end": end, "points": text.join(" ") });
                    self.preview("automation.write", args);
                } else if self.session.previewing() {
                    // Back inside one grid step: nothing is written until it leaves again.
                    self.session.cancel_preview();
                }
            }
            Press::AutoRange { from: (start, end), .. } => {
                let (start, end) = (*start, *end);
                let to = self.place_near(start + (p.x - at.x) as f64 / self.pps, snap, &self.snap_points(false, false));
                let args = json!({ "lane": id.to_string(), "seconds": to - start, "start": start, "end": end });
                self.preview("automation.move_range", args);
            }
            _ => {}
        }
    }

    /// A rubber band from a press on empty lane space: the points it holds, of every lane
    /// it crosses, are the ones selected, with those selected before when it adds.
    fn drag_auto_band(&mut self, p: Pos2, lanes: Rect) {
        let Press::AutoEmpty { at, base, add, moved } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (at, mut chosen) = (*at, if *add { base.clone() } else { Default::default() });
        self.does(Kind::Drag);
        for (lane, points) in self.auto_points_in(Rect::from_two_pos(at, p.clamp(lanes.min, lanes.max)), lanes) {
            chosen.entry(lane).or_default().extend(points);
        }
        self.autos.points = chosen;
    }

    /// The lane `id` as it was before the drag being previewed.
    fn rest_lane(&self, id: AutoId) -> Option<AutoLane> {
        let project = self.rest.as_ref().filter(|_| self.session.previewing()).unwrap_or(self.session.project());
        let tracks = project.tracks_flat();
        let found = tracks.iter().find_map(|(t, _)| t.automation.lane(id));
        found.or_else(|| project.props.master.automation.lane(id)).cloned()
    }

    /// Lets go of a press on an automation row.
    pub(super) fn release_automation(&mut self, press: &Press, f: &Frame) {
        match press {
            Press::AutoValue { lane, moved, .. } => self.release_auto_value(*lane, *moved, f.lanes),
            // A click on the line is a click beside the points: plain, it deselects them.
            Press::AutoLift { at, moved: false, .. } => {
                self.does(Kind::Click);
                if !(f.mods.shift || f.mods.command) {
                    self.autos.points.clear();
                }
                let t = self.place_near(self.time_of(f.lanes, at.x), f.snap, &self.snap_points(false, false));
                self.act("cursor.set", json!({ "seconds": t }));
            }
            Press::AutoShape { moved: false, .. } => self.does(Kind::Click),
            Press::AutoEmpty { at, moved: false, .. } => {
                self.does(Kind::Click);
                let t = self.place_near(self.time_of(f.lanes, at.x), f.snap, &self.snap_points(false, false));
                self.act("cursor.set", json!({ "seconds": t }));
            }
            Press::AutoPoints { lane, grabbed, moved: false, release, .. } => {
                self.does(Kind::Click);
                let mut chosen = self.auto_selected(*lane);
                match release {
                    Release::Only => {
                        self.autos.points.clear();
                        chosen = [*grabbed].into();
                    }
                    Release::Remove => _ = chosen.remove(grabbed),
                    Release::Keep => {}
                }
                self.autos.points.insert(*lane, chosen);
            }
            // A drag of points leaves them selected where they went: they are the ones
            // that were not there before.
            Press::AutoPoints { lane, moved: true, orig, others, .. } => {
                let lanes = std::iter::once((*lane, orig)).chain(others.iter().map(|(lane, _, orig)| (*lane, orig)));
                for (lane, orig) in lanes {
                    let now = self.auto_lane(lane).map(|(_, l)| l.points.clone()).unwrap_or_default();
                    let chosen: std::collections::BTreeSet<usize> =
                        now.iter().enumerate().filter(|(_, p)| !orig.contains(p)).map(|(n, _)| n).collect();
                    if !chosen.is_empty() {
                        self.autos.points.insert(lane, chosen);
                    }
                }
            }
            // A second `⌥`-click on a segment soon after the first straightens it.
            Press::AutoBend { lane, point, moved: false, .. } => match self.autos.bend_click.take() {
                Some((last, n, at)) if (last, n) == (*lane, *point) && f.now - at < 0.5 => {
                    self.does(Kind::Double);
                    self.act("automation.set_bend", json!({ "lane": lane.to_string(), "point": point, "bend": 0.0 }));
                }
                _ => self.autos.bend_click = Some((*lane, *point, f.now)),
            },
            // A click, and a drag that never left the grid step it began in, add a point.
            Press::AutoDraw { lane, stroke, moved, last, .. } if !*moved || !self.session.previewing() => {
                if !*moved {
                    self.does(Kind::Click);
                }
                let at = stroke.iter().find(|q| q.t == *last).or(stroke.first());
                if let Some(point) = at {
                    let t = if *moved { self.place(point.t, f.snap) } else { point.t };
                    let args = json!({ "lane": lane.to_string(), "seconds": t, "value": point.v });
                    self.act("automation.add_point", args);
                }
            }
            _ => {}
        }
    }

    /// The automation rows of a track, under its take rows: a quiet header with the lane's
    /// name and its value at the playhead, the curve, its points, and while a drag holds a
    /// point or a pass writes, the value as text.
    pub(super) fn draw_auto_rows(&self, d: &Paint, t: &TrackRow) {
        let lanes = d.f.lanes;
        let place = t.place;
        let mode = t.track.automation.mode;
        for n in 0..place.autos.len() {
            let top = lanes.top() + place.auto_top(n) - self.scroll_y;
            if top + place.auto_h(n) < lanes.top() || top > lanes.bottom() {
                continue;
            }
            let row = self.auto_layout(lanes, place, n);
            let Some(lane) = t.track.automation.lane(row.lane) else { continue };
            self.draw_auto_head(d, t, &row, lane, mode);
            self.draw_auto_lane(d, t, &row, lane, mode);
        }
        self.draw_auto_add(d, t);
    }

    /// Whether a MIDI item of `track` has events of controller `kind`.
    pub(super) fn items_have(&self, track: moody_model::TrackId, kind: moody_model::ControlKind) -> bool {
        let Some(track) = self.session.project().track(track) else { return false };
        let mut items = track.items().filter_map(|i| i.midi());
        items.any(|m| m.clip.controls.iter().any(|c| moody_core::of_kind(c.kind, kind)))
    }

    fn draw_auto_lane(&self, d: &Paint, t: &TrackRow, row: &AutoRowLayout, lane: &AutoLane, mode: AutoMode) {
        let clip = &d.lane_clip;
        clip.line_segment([row.rect.left_top(), row.rect.right_top()], Stroke::new(1.0, self.theme.line));
        // A row that is not read, bypassed or its track's automation off, goes dim and
        // dashed; a frozen one grey under the frost.
        let read = mode.reads() && !lane.bypass;
        let colour = super::autohead::curve_colour(self, t, read, row.frozen);
        if row.frozen {
            crate::mediapanel::hatch(clip, row.rect, self.theme.frozen.gamma_multiply(0.14));
        }
        let (left, right) = (row.rect.left().max(clip.clip_rect().left()), row.rect.right().min(clip.clip_rect().right()));
        if lane.points.is_empty() {
            // No points: the control's own value plays, a quiet line where it stands.
            let owner = moody_model::AutoOwner::Track(row.track);
            if let Some(v) = self.control_value(owner, &lane.target) {
                let y = row.y_of(lane.position(v));
                let mut x = left;
                while x < right {
                    clip.line_segment([pos2(x, y), pos2((x + 4.0).min(right), y)], Stroke::new(1.0, self.theme.faint));
                    x += 8.0;
                }
            }
        } else if super::controllers::blocks(lane) {
            self.draw_controller_blocks(d, row, lane, colour);
        } else {
            // The curve as it plays, and through each point exactly: a bent segment leaves
            // its point steeply, and a sample beside it would cut the corner.
            let mut line = Vec::new();
            let mut points = lane.points.iter().map(|p| self.auto_point_pos(row, lane, *p)).peekable();
            let mut x = left;
            while x <= right + 1.0 {
                while let Some(at) = points.next_if(|at| at.x <= x) {
                    if at.x >= left {
                        line.push(at);
                    }
                }
                if let Some(v) = lane.value_at(self.time_of(row.rect, x)) {
                    line.push(pos2(x, row.y_of(lane.position(v))));
                }
                x += 1.0;
            }
            match read || row.frozen {
                true => _ = clip.add(egui::Shape::line(line, Stroke::new(1.5, colour))),
                false => clip.extend(egui::Shape::dashed_line(&line, Stroke::new(1.5, colour), 3.0, 3.0)),
            }
        }
        // A pass being written, over the curve.
        for stretch in self.pass_points(lane.id) {
            let line: Vec<Pos2> = stretch.iter().map(|p| self.auto_point_pos(row, lane, *p)).collect();
            if line.len() > 1 {
                clip.add(egui::Shape::line(line, Stroke::new(2.0, self.theme.accent)));
            }
        }
        let chosen = self.auto_selected(lane.id);
        let hover = d.f.hover.filter(|p| row.rect.contains(*p)).and_then(|p| self.auto_point_at(row, p));
        let held = match &self.press {
            Press::AutoPoints { lane: id, grabbed, moved: true, .. } if *id == lane.id => Some(*grabbed),
            _ => None,
        };
        for (n, point) in lane.points.iter().enumerate() {
            let at = self.auto_point_pos(row, lane, *point);
            if at.x < left - 6.0 || at.x > right + 6.0 {
                continue;
            }
            let lit = chosen.contains(&n);
            let r = if hover == Some(n) { 4.0 } else { 3.0 };
            clip.circle_filled(at, r, if lit { self.theme.accent } else { self.theme.lane });
            clip.circle_stroke(at, r, Stroke::new(1.5, if lit { self.theme.accent } else { colour }));
        }
        let pointer = d.f.hover.filter(|p| row.rect.contains(*p));
        let idle = matches!(self.press, Press::None);
        // The line a plain drag would lift, in the accent while pointed at and while lifted.
        let lifting = match &self.press {
            Press::AutoLift { lane: id, which, .. } if *id == lane.id => Some(which.clone()),
            _ => None,
        };
        let pointed = pointer
            .filter(|p| idle && !d.f.mods.alt && hover.is_none() && !row.frozen && self.auto_handle_at(row, *p).is_none())
            .and_then(|p| Some((p, self.auto_line_at(row, p)?)));
        let lit_line = match (&lifting, pointed) {
            (Some(which), _) => self.lifted_now(lane, which),
            (None, Some((_, n))) => Some(self.auto_lift_set(lane.id, n)),
            _ => None,
        };
        if let Some(which) = lit_line.filter(|w| w.len() > 1) {
            let (a, b) = (lane.points[which[0]], lane.points[which[which.len() - 1]]);
            let (x0, x1) = (self.auto_point_pos(row, lane, a).x.max(left), self.auto_point_pos(row, lane, b).x.min(right));
            let mut line = Vec::new();
            let mut x = x0;
            while x <= x1 {
                if let Some(v) = lane.value_at(self.time_of(row.rect, x)) {
                    line.push(pos2(x, row.y_of(lane.position(v))));
                }
                x += 1.0;
            }
            line.push(pos2(x1, row.y_of(lane.position(b.v))));
            clip.add(egui::Shape::line(line, Stroke::new(2.5, self.theme.accent)));
        }
        // The box around the selected points, and its handles.
        let shaping = matches!(&self.press, Press::AutoShape { lane: id, .. } if *id == lane.id);
        let boxed = self.auto_box(row).filter(|_| idle || shaping);
        let on_handle = pointer.and_then(|p| self.auto_handle_at(row, p)).map(|(h, _)| h);
        if let Some(b) = &boxed {
            let r = b.rect;
            let edge = Stroke::new(1.0, self.theme.accent.gamma_multiply(0.7));
            for (from, to) in [
                (r.left_top(), r.right_top()),
                (r.right_top(), r.right_bottom()),
                (r.right_bottom(), r.left_bottom()),
                (r.left_bottom(), r.left_top()),
            ] {
                clip.extend(egui::Shape::dashed_line(&[from, to], edge, 3.0, 3.0));
            }
            for h in Handle::ALL {
                let held = matches!(&self.press, Press::AutoShape { handle, .. } if *handle == h);
                let square = Rect::from_center_size(b.handle(h), egui::vec2(HANDLE, HANDLE));
                let fill = if held || on_handle == Some(h) { self.theme.accent } else { self.theme.lane };
                clip.rect_filled(square, 1.0, fill);
                clip.rect_stroke(square, 1.0, Stroke::new(1.0, self.theme.accent), egui::StrokeKind::Inside);
            }
        }
        // What is under the pointer or held, in a tag.
        let (tag, by_pointer) = match &self.press {
            Press::AutoPoints { lane: id, moved: true, .. } if *id == lane.id => (
                held.and(d.f.hover).and_then(|p| self.nearest_point(row, lane, p)).map(|q| (self.point_tag(lane, q), Some(q))),
                false,
            ),
            Press::AutoDraw { lane: id, stroke, last, .. } if *id == lane.id => {
                (stroke.iter().find(|q| q.t == *last).map(|q| (self.auto_text(lane, q.v), Some(*q))), false)
            }
            Press::AutoLift { lane: id, orig, from, moved: true, .. } if *id == lane.id => {
                let was = AutoLane { points: orig.clone(), ..lane.clone() };
                let tag = was.value_at(*from).zip(lane.value_at(*from)).map(|(a, b)| {
                    let (a_text, b_text) = (self.auto_text(lane, a), self.auto_text(lane, b));
                    match auto_diff(lane, a, b) {
                        Some(diff) => format!("{diff} · {a_text} → {b_text}"),
                        None => format!("{a_text} → {b_text}"),
                    }
                });
                (tag.map(|t| (t, None)), true)
            }
            Press::AutoShape { lane: id, handle, which, moved: true, .. } if *id == lane.id => {
                (self.shape_tag(lane, *handle, which).map(|t| (t, None)), true)
            }
            Press::None => match (hover, on_handle, pointed) {
                (_, Some(h), _) => (Some((h.says().to_string(), None)), true),
                (Some(n), ..) => (Some((self.point_tag(lane, lane.points[n]), Some(lane.points[n]))), false),
                (None, None, Some((_, n))) => {
                    let which = self.auto_lift_set(lane.id, n);
                    let says = match which.len() {
                        2 => "Lift this line".to_string(),
                        k => format!("Lift the {k} selected points"),
                    };
                    (Some((says, None)), true)
                }
                _ => (None, false),
            },
            _ => (None, false),
        };
        if let Some((text, point)) = tag {
            let font = FontId::proportional(10.0);
            let galley = clip.layout_no_wrap(text, font, self.theme.text);
            let rect = match (point, by_pointer, pointer) {
                // Beside the pointer, above it where there is room, off the curve.
                (_, true, Some(p)) => {
                    let above = p.y - 26.0 >= row.rect.top() + 1.0;
                    let y = if above { p.y - 22.0 } else { (p.y + 12.0).min(row.rect.bottom() - galley.size().y - 3.0) };
                    let x = (p.x + 10.0).min(right - galley.size().x - 6.0);
                    Align2::LEFT_TOP.anchor_size(pos2(x, y), galley.size()).expand(2.0)
                }
                (Some(point), ..) => {
                    let at = self.auto_point_pos(row, lane, point);
                    let above = at.y - 8.0 > row.rect.top() + 10.0;
                    let (anchor, y) = if above { (Align2::CENTER_BOTTOM, at.y - 6.0) } else { (Align2::CENTER_TOP, at.y + 6.0) };
                    anchor.anchor_size(pos2(at.x, y), galley.size()).expand(2.0)
                }
                _ => Rect::NOTHING,
            };
            if rect.is_positive() {
                clip.rect_filled(rect, 3.0, self.theme.panel);
                clip.galley(rect.min + egui::vec2(2.0, 2.0), galley, self.theme.text);
            }
        }
    }

    /// Where the points of a lift are now: the new point before them moves them one on.
    fn lifted_now(&self, lane: &AutoLane, which: &[usize]) -> Option<Vec<usize>> {
        let Press::AutoLift { orig, .. } = &self.press else { return None };
        let first = orig.get(*which.first()?)?.t;
        let before = |points: &[AutoPoint]| points.iter().filter(|q| q.t < first).count();
        let shift = before(&lane.points).saturating_sub(before(orig));
        let now: Vec<usize> = which.iter().map(|n| n + shift).filter(|n| *n < lane.points.len()).collect();
        Some(now)
    }

    /// `bar.beat · value` of a point.
    fn point_tag(&self, lane: &AutoLane, point: AutoPoint) -> String {
        format!("{} · {}", self.ruler_position(point.t), self.auto_text(lane, point.v))
    }

    /// What a handle being dragged has done: the end tilted to, or how much it scaled.
    fn shape_tag(&self, lane: &AutoLane, handle: Handle, which: &[usize]) -> Option<String> {
        let rest = self.rest_lane(lane.id)?;
        let was: Vec<f64> = which.iter().filter_map(|n| rest.points.get(*n)).map(|q| rest.position(q.v)).collect();
        let now: Vec<f64> = which.iter().filter_map(|n| lane.points.get(*n)).map(|q| lane.position(q.v)).collect();
        let (lo, hi) = was.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let (now_lo, now_hi) = now.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let times = |f: f64| format!("×{f:.2}");
        Some(match handle {
            Handle::TiltLeft => format!("{}: {} at the start", handle.says(), self.auto_text(lane, lane.value(*now.first()?))),
            Handle::TiltRight => format!("{}: {} at the end", handle.says(), self.auto_text(lane, lane.value(*now.last()?))),
            Handle::Scale => format!("{}: {}", handle.says(), times(if hi > 0.0 { now_hi / hi } else { 1.0 })),
            Handle::Squeeze => {
                let mid = lane.value((lo + hi) / 2.0);
                let f = if hi > lo { (now_hi - now_lo) / (hi - lo) } else { 1.0 };
                format!("Squeeze around {}: {}", self.auto_text(lane, mid), times(f))
            }
        })
    }

    /// The point of `lane` nearest the pointer in time: the one being dragged.
    fn nearest_point(&self, row: &AutoRowLayout, lane: &AutoLane, p: Pos2) -> Option<AutoPoint> {
        let t = self.time_of(row.rect, p.x);
        lane.points.iter().copied().min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
    }
}

/// How far a lift has moved a level, in dB; other values have no difference worth saying.
fn auto_diff(lane: &AutoLane, a: f64, b: f64) -> Option<String> {
    match lane.target {
        moody_model::AutoTarget::Gain | moody_model::AutoTarget::Send { .. } if a.is_finite() && b.is_finite() => {
            Some(format!("{:+.1} dB", b - a).replace('-', "−"))
        }
        _ => None,
    }
}
