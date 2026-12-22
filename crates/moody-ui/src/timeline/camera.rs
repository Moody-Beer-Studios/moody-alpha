//! The camera: zoom in time and in track height, scrolling, the middle-button pan and
//! following the playhead.

use super::{Frame, Press, Zone};
use crate::app::App;
use crate::gestures::{Kind, navigation};
use eframe::egui::{self, CursorIcon, Pos2, Rect, Vec2, pos2, vec2};

/// The timeline never ends before this, so there is room to record into.
const MIN_EXTENT: f64 = 30.0;

/// How long the first notch of a wheel burst waits for a possible middle press, and how
/// long after a middle release wheel notches are ignored. Seconds.
const WHEEL_GUARD: f64 = 0.06;

/// How long paging still waits once a press is let go, seconds: the eye sees where the
/// thing let go landed before the view moves on to the playhead.
pub(crate) const PAGE_AFTER_DRAG: f64 = 0.5;

/// How far inside an edge of the lanes a drag begins to scroll the view, points.
const EDGE_MARGIN: f32 = 24.0;
/// How fast it scrolls for each point the pointer is into the margin or past the edge,
/// points per second: 480 at the edge itself.
const EDGE_SPEED: f32 = 20.0;
/// The fastest it scrolls, points per second, reached 36 points past the edge.
const EDGE_MAX: f32 = 1200.0;
/// The longest step of time one frame scrolls for, seconds: a stalled frame does not jump.
const EDGE_STEP: f64 = 1.0 / 20.0;

/// The view under a press: held still against paging while the press lasts, and scrolled
/// by a drag at the edges.
#[derive(Default)]
pub(crate) struct DragView {
    /// Whether a press was held at the last frame.
    pub(crate) held: bool,
    /// Window time until which paging still waits after a press was let go.
    pub(crate) until: f64,
    pub(crate) edge: EdgeScroll,
}

/// A drag scrolling the view at the edges of a rect, smoothly: by time elapsed, faster the
/// further the pointer is into the margin or past the edge.
#[derive(Default)]
pub(crate) struct EdgeScroll {
    /// Where the pointer was pressed. The depth into a margin is counted from here when
    /// that is nearer, so that a drag begun inside the margin scrolls only once it has
    /// moved towards the edge, and gently at first.
    origin: Option<Pos2>,
    /// When it last scrolled, window time.
    last: Option<f64>,
}

impl EdgeScroll {
    /// For a press at `p` that is told to `step` only from a later frame on.
    pub(crate) fn pressed_at(p: Pos2) -> Self {
        EdgeScroll { origin: Some(p), last: None }
    }

    /// For a press held at `p` in `rect`, whose drag may scroll `along` x and `across` y:
    /// the speed, points per second (to the right and down are positive) after `open` has
    /// kept what can still go that way, and the seconds since the last step. None while it
    /// does not scroll. The first `p` of a press is where it was pressed; a `p` of None
    /// ends the press.
    pub(crate) fn step(
        &mut self,
        rect: Rect,
        p: Option<Pos2>,
        now: f64,
        along: bool,
        across: bool,
        open: impl Fn(Vec2) -> Vec2,
    ) -> Option<(Vec2, f32)> {
        let Some(p) = p else {
            *self = Self::default();
            return None;
        };
        let o = *self.origin.get_or_insert(p);
        let speed = |into: f32, moved: f32| (into.min(moved).max(0.0) * EDGE_SPEED).min(EDGE_MAX);
        let axis = |on: bool, p: f32, o: f32, lo: f32, hi: f32| match on {
            true => speed(p - (hi - EDGE_MARGIN), p - o) - speed(lo + EDGE_MARGIN - p, o - p),
            false => 0.0,
        };
        let v = open(vec2(axis(along, p.x, o.x, rect.left(), rect.right()), axis(across, p.y, o.y, rect.top(), rect.bottom())));
        if v == Vec2::ZERO {
            self.last = None;
            return None;
        }
        let dt = self.last.map_or(0.0, |last| (now - last).clamp(0.0, EDGE_STEP));
        self.last = Some(now);
        Some((v, dt as f32))
    }
}

impl App {
    /// `view.zoom_to`: the timeline zoomed so a stretch fills the lanes with a little room
    /// either side. Items a second time, with the view as it left it, goes back.
    pub(crate) fn zoom_to(&mut self, args: &serde_json::Value) {
        let to = args.get("to").and_then(serde_json::Value::as_str).unwrap_or("song");
        let view = self.session.view();
        let items = || {
            let project = self.session.project();
            let spans = view.selection.items.iter().filter_map(|id| project.item(*id)).map(|r| (r.item.start, r.item.end()));
            spans.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        };
        let (span, what) = match to {
            "range" => (view.range, "a range"),
            "items" => (items(), "items"),
            "selection" => (view.range.or_else(items), "a range or items"),
            // The song as far as it goes, not the room to record into past it.
            _ => (
                Some((0.0, Some(self.session.project().end().max(self.cursor())).filter(|e| *e > 0.0).unwrap_or(MIN_EXTENT))),
                "",
            ),
        };
        let Some((start, end)) = span.filter(|(s, e)| e > s) else {
            return self.message = format!("select {what} to zoom to");
        };
        let now = (self.pps, self.scroll_t);
        let by_items = to == "items" || (to == "selection" && view.range.is_none());
        if by_items
            && let Some((before, after)) = self.zoom_back.take()
            && after == now
        {
            (self.pps, self.scroll_t) = before;
            return;
        }
        let view_w = self.view_dur * self.pps;
        let room = 0.04 * (end - start);
        self.pps = (view_w / (end - start + 2.0 * room)).clamp(self.min_pps, 20_000.0);
        self.scroll_t = (start - room).max(0.0);
        self.zoom_back = by_items.then_some((now, (self.pps, self.scroll_t)));
    }

    /// `view.track_heights`: every track low, every track the height of the lanes, or the
    /// selected tracks sharing what the others, kept low, leave. The same again, with the
    /// heights still as it left them, goes back.
    pub(crate) fn track_heights(&mut self, args: &serde_json::Value) {
        use crate::app::{MAX_TRACK_H, MIN_TRACK_H};
        let to = args.get("to").and_then(serde_json::Value::as_str).unwrap_or("small");
        let now = (self.track_h, self.track_scale.clone());
        if let Some((last, before, after)) = self.heights_back.take()
            && last == to
            && after == now
        {
            (self.track_h, self.track_scale) = before;
            return;
        }
        self.track_scale.clear();
        match to {
            "tall" => self.track_h = self.view_h.clamp(MIN_TRACK_H, MAX_TRACK_H),
            "focus" => {
                let selected = self.session.view().selection.tracks.clone();
                if selected.is_empty() {
                    (self.track_h, self.track_scale) = now;
                    return self.message = "select a track to give it the room".into();
                }
                let rows = self.track_rows().len();
                let others = rows.saturating_sub(selected.len()) as f32 * MIN_TRACK_H;
                let each = ((self.view_h - others) / selected.len() as f32).clamp(MIN_TRACK_H, MAX_TRACK_H);
                self.track_h = MIN_TRACK_H;
                for id in selected {
                    self.track_scale.insert(id, each / MIN_TRACK_H);
                }
            }
            _ => self.track_h = MIN_TRACK_H,
        }
        // Keep the selected track in sight.
        if let Some(y) = self.selection_y().filter(|y| *y < 0.0 || *y > self.view_h) {
            self.scroll_y = (self.scroll_y + y - 0.5 * self.view_h).max(0.0);
        } else if to != "tall" {
            self.scroll_y = self.scroll_y.min((self.rows_height() - self.view_h).max(0.0));
        }
        self.heights_back = Some((to.to_string(), now, (self.track_h, self.track_scale.clone())));
    }

    /// Zoom time around a fixed screen x so the content under it does not move.
    pub(crate) fn zoom_time(&mut self, factor: f64, anchor_px: f32) {
        let t = self.scroll_t + anchor_px as f64 / self.pps;
        self.pps = (self.pps * factor).clamp(self.min_pps, 20_000.0);
        self.scroll_t = (t - anchor_px as f64 / self.pps).max(0.0);
    }

    /// Screen y (within the lanes) of the centre of the selected track, or of the track of
    /// the selected item.
    pub(crate) fn selection_y(&self) -> Option<f32> {
        let selection = &self.session.view().selection;
        let track = selection.tracks.first().copied().or_else(|| {
            let item = selection.items.first()?;
            Some(self.session.project().item(*item)?.track.id)
        })?;
        let row = self.track_rows().into_iter().find(|r| r.track == track)?;
        Some(row.top + 0.5 * row.h - self.scroll_y)
    }

    /// Track-height zoom keeps the selection in place when it is on screen.
    fn track_zoom_anchor(&self, fallback: f32) -> f32 {
        self.selection_y().filter(|y| *y >= 0.0 && *y <= self.view_h).unwrap_or(fallback)
    }

    pub(crate) fn zoom_tracks(&mut self, factor: f32, anchor_px: f32) {
        let y = (self.scroll_y + anchor_px) / self.track_h;
        // No lower than a header's one line (the design's 24): under it the buttons do not fit.
        self.track_h = (self.track_h * factor).clamp(crate::app::MIN_TRACK_H, 260.0);
        self.scroll_y = (y * self.track_h - anchor_px).max(0.0);
    }

    /// One scroll step, already in points. Returns false when it was swallowed.
    /// The factor a `⌘`-wheel of `d` zooms by: up or away zooms out unless the setting for
    /// that axis (`vertical` for heights, else time) inverts it.
    pub(crate) fn wheel_zoom(&self, d: egui::Vec2, vertical: bool) -> f32 {
        let key = if vertical { "invert_zoom_vertical" } else { "invert_zoom_horizontal" };
        let sign = if self.settings.text(key) == "on" { 1.0 } else { -1.0 };
        (sign * (d.x + d.y) / 200.0).exp()
    }

    fn apply_wheel(&mut self, d: egui::Vec2, modifiers: egui::Modifiers, ax: f32, ay: f32) -> bool {
        // All but the tail of a zoom, which is swallowed below.
        if modifiers.command || !self.cmd_gesture {
            self.did(navigation::TIMELINE, Kind::Wheel);
        }
        if modifiers.command {
            self.cmd_gesture = true;
            let f = self.wheel_zoom(d, modifiers.alt);
            if modifiers.alt {
                self.zoom_tracks(f, self.track_zoom_anchor(ay));
            } else {
                self.zoom_time(f as f64, ax);
            }
        } else if self.cmd_gesture {
            // Tail of a zoom gesture after ⌘ was released: swallow it.
            return false;
        } else if modifiers.alt && modifiers.shift {
            self.wave_zoom = (self.wave_zoom * (1.0 + (d.x + d.y) * 0.004)).clamp(0.25, 8.0);
        } else {
            // A plain mouse wheel has no x axis: ⇧ turns it sideways.
            let d = if modifiers.shift && d.x == 0.0 { egui::vec2(d.y, 0.0) } else { d };
            self.scroll_t -= d.x as f64 / self.pps;
            self.scroll_y -= d.y;
        }
        true
    }

    /// Moves the view by the frame's pinches, wheels, middle-button drag and a drag at the
    /// lanes' edges, then keeps it on the content and, when it follows, on the playhead.
    /// What a press holds in points is then moved with the view, so that it stays on the
    /// same time and row.
    pub(super) fn camera(&mut self, ui: &egui::Ui, f: &Frame) {
        let content_end = self.session.project().end();
        let end = content_end.max(self.cursor()).max(MIN_EXTENT);
        let view_w = f.lanes.width() as f64;
        self.min_pps = (view_w * 0.7 / end).min(20_000.0);
        self.pps = self.pps.max(self.min_pps);
        let before = (self.scroll_t, self.scroll_y, self.pps);
        // A press holds the view still against paging, and for a moment after it is let go.
        let held = !matches!(self.press, Press::None) || self.lane_held().0;
        if self.drag_view.held && !held {
            self.drag_view.until = f.now + PAGE_AFTER_DRAG;
        }
        self.drag_view.held = held;
        let paused = held || f.now < self.drag_view.until;
        let mut user_moved = self.steer(ui, f);
        user_moved |= self.scroll_at_edges(ui, f);
        // Held, the playhead may be out of sight only because paging waits: a move that
        // leaves time alone does not turn following off for that.
        if paused && (self.scroll_t, self.pps) == (before.0, before.2) {
            user_moved = false;
        }
        self.keep_in_view(f, end, user_moved, paused);
        if held {
            self.remap_press(f.lanes, before);
        }
    }

    /// Which ways the press held scrolls the view at the lanes' edges once it is a drag:
    /// along time, and across the rows.
    fn edge_axes(&self) -> (bool, bool) {
        match &self.press {
            Press::Item { zone, moved: true, .. } => (*zone != Zone::Gain, *zone == Zone::Body),
            Press::Empty { moved: true, .. } => (true, true),
            Press::TakeMove { moved: true, .. } => (true, true),
            Press::Header { moved: true, .. } => (false, true),
            Press::Crossfade { moved: true, .. }
            | Press::Block { moved: true, .. }
            | Press::Cut { moved: true, .. }
            | Press::Range { moved: true, .. }
            | Press::Swipe { moved: true, .. }
            | Press::AutoPoints { moved: true, .. }
            | Press::AutoDraw { moved: true, .. }
            | Press::AutoRange { moved: true, .. }
            | Press::AutoLift { moved: true, .. }
            | Press::AutoShape { moved: true, .. }
            | Press::Warp { moved: true, .. } => (true, false),
            Press::None => (self.lane_held().1, false),
            _ => (false, false),
        }
    }

    /// A drag near or past the lanes' edges scrolls the view that way. Whether it did.
    fn scroll_at_edges(&mut self, ui: &egui::Ui, f: &Frame) -> bool {
        let (along, across) = self.edge_axes();
        // From the press on, which is where the drag is measured from; it is taken later
        // this frame.
        let pressing = f.pressed || self.drag_view.held;
        let pointer = f.hover.filter(|_| (f.down || f.pressed) && pressing && !self.mid_pan);
        // Headers go under the foot: a header's drag scrolls from above it, until the last
        // row is clear of it.
        let foot = self.foot_rect().filter(|_| matches!(self.press, Press::Header { .. }));
        let rect = foot.map_or(f.lanes, |foot| f.lanes.with_max_y(f.lanes.bottom().min(foot.top())));
        // Not before time zero, nor past the first or the last row.
        let rows_end = (self.rows_height() - rect.height()).max(0.0);
        let (t, y) = (self.scroll_t, self.scroll_y);
        let open = |v: Vec2| {
            let (x_open, y_open) = (v.x > 0.0 || t > 0.0, if v.y < 0.0 { y > 0.0 } else { y < rows_end });
            vec2(if x_open { v.x } else { 0.0 }, if y_open { v.y } else { 0.0 })
        };
        let Some((v, dt)) = self.drag_view.edge.step(rect, pointer, f.now, along, across, open) else { return false };
        // It goes on while the pointer rests in the margin, with no events to wake it.
        ui.ctx().request_repaint();
        self.scroll_t = (self.scroll_t + (v.x * dt) as f64 / self.pps).max(0.0);
        self.scroll_y = (self.scroll_y + v.y * dt).clamp(0.0, rows_end.max(self.scroll_y));
        true
    }

    /// Puts the points a press holds where the same time and row are now that the view has
    /// moved from `before` (scroll in time, down the rows, zoom): the drags measure the
    /// pointer from them, so the thing dragged stays under it.
    fn remap_press(&mut self, lanes: Rect, before: (f64, f32, f64)) {
        let (t0, y0, pps0) = before;
        let (t1, y1, pps1) = (self.scroll_t, self.scroll_y, self.pps);
        if (t0, y0, pps0) == (t1, y1, pps1) {
            return;
        }
        let x = |x: f32| lanes.left() + ((t0 - t1 + (x - lanes.left()) as f64 / pps0) * pps1) as f32;
        let y = |y: f32| y + y0 - y1;
        let both = |p: &mut Pos2| *p = pos2(x(p.x), y(p.y));
        match &mut self.press {
            Press::Item { at, .. }
            | Press::Block { at, .. }
            | Press::Crossfade { at, .. }
            | Press::Cut { at, .. }
            | Press::Empty { at, .. }
            | Press::TakeMove { at, .. }
            | Press::Swipe { at, .. }
            | Press::DrawMidi { at, .. }
            | Press::AutoPoints { at, .. }
            | Press::AutoDraw { at, .. }
            | Press::AutoRange { at, .. }
            | Press::AutoBend { at, .. }
            | Press::AutoLift { at, .. }
            | Press::AutoShape { at, .. }
            | Press::AutoEmpty { at, .. }
            | Press::Warp { at, .. } => both(at),
            // In the ruler, which does not scroll down.
            Press::Range { at, .. } => at.x = x(at.x),
            // Of the headers and the grips, which do not move with time.
            Press::None
            | Press::Header { .. }
            | Press::Pan { .. }
            | Press::Switch(_)
            | Press::Grip { .. }
            | Press::RowEdge { .. }
            | Press::AutoValue { .. }
            | Press::HeaderEdge { .. }
            | Press::PinLevel(_)
            | Press::PinGrip(_)
            | Press::TempoGrip { .. } => {}
        }
        self.remap_lane_drags(x);
    }

    /// The user's own moves of the view this frame; whether there were any.
    fn steer(&mut self, ui: &egui::Ui, f: &Frame) -> bool {
        // Raw wheel / pinch events, not egui's smoothed values: a ⌘-scroll zoom must stop
        // dead when ⌘ is released, instead of its momentum tail turning into something else.
        let (events, now) = (&f.turned, f.now);
        if now - self.last_wheel > 0.15 {
            self.cmd_gesture = false;
        }
        let mut user_moved = false;
        let (mid_down, pointer_delta) = (f.middle, f.delta);
        // The wheel on the pinned rows scrolls the tracks beneath them.
        if let Some(p) = f.over.or(f.below) {
            let ax = (p.x - f.lanes.left()).max(0.0);
            let ay = (p.y - f.lanes.top()).max(0.0);
            for ev in events {
                match ev {
                    egui::Event::Zoom(z) => {
                        self.did(navigation::TIMELINE, Kind::Pinch);
                        if f.mods.alt {
                            self.zoom_tracks(*z, self.track_zoom_anchor(ay));
                        } else {
                            self.zoom_time(*z as f64, ax);
                        }
                        user_moved = true;
                    }
                    egui::Event::MouseWheel { unit, delta, modifiers, phase, source } => {
                        if mid_down {
                            // Pressing the wheel tends to nudge it; a drag owns the view.
                            continue;
                        }
                        self.last_wheel = now;
                        // The swallow after a ⌘-zoom covers only the rest of that gesture
                        // (fingers still down, then momentum). Fingers touching down again,
                        // or a physical wheel, which has no tail, are new input.
                        let fresh_touch = *phase == egui::TouchPhase::Start && *source != egui::MouseWheelSource::Momentum;
                        if !modifiers.command && (fresh_touch || *source == egui::MouseWheelSource::Wheel) {
                            self.cmd_gesture = false;
                        }
                        let mut d = match unit {
                            egui::MouseWheelUnit::Point => *delta,
                            egui::MouseWheelUnit::Line => *delta * 40.0,
                            egui::MouseWheelUnit::Page => *delta * 400.0,
                        };
                        // A physical wheel often turns a notch while it is being pressed
                        // or released as the middle button. Hold back the first notch of a
                        // burst briefly; a middle press inside that window discards it.
                        let physical = *source == egui::MouseWheelSource::Wheel
                            || (*source == egui::MouseWheelSource::Unknown && *unit == egui::MouseWheelUnit::Line);
                        if physical {
                            if now - self.mid_released_at < WHEEL_GUARD {
                                continue;
                            }
                            let burst_start = now - self.last_phys_wheel > 0.15;
                            self.last_phys_wheel = now;
                            if let Some((_, held, _, _, _)) = self.wheel_pending.take() {
                                d += held; // second notch: it is a real scroll, release both
                            } else if burst_start {
                                self.wheel_pending = Some((now, d, *modifiers, ax, ay));
                                continue;
                            }
                        }
                        user_moved |= self.apply_wheel(d, *modifiers, ax, ay);
                    }
                    _ => {}
                }
            }
        }
        if mid_down {
            self.wheel_pending = None;
            self.mid_released_at = now;
        } else if let Some((t, d, m, ax, ay)) = self.wheel_pending {
            if now - t >= WHEEL_GUARD {
                self.wheel_pending = None;
                user_moved |= self.apply_wheel(d, m, ax, ay);
            } else {
                ui.ctx().request_repaint();
            }
        }
        // Middle-button drag grabs the view and moves it with the pointer.
        self.mid_pan = mid_down && (self.mid_pan || f.over.is_some());
        if self.mid_pan {
            self.scroll_t -= pointer_delta.x as f64 / self.pps;
            self.scroll_y -= pointer_delta.y;
            user_moved = true;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        user_moved
    }

    /// Keeps the view on the content, which ends at `end`, and pages to the playhead unless
    /// `paused` by a press.
    fn keep_in_view(&mut self, f: &Frame, end: f64, user_moved: bool, paused: bool) {
        let view_w = f.lanes.width() as f64;
        self.view_h = f.lanes.height();
        let total_h = self.rows_height();
        self.view_dur = view_w / self.pps;
        // Never more than 30% of the view empty past the content, in either axis.
        let max_t = (end - 0.7 * self.view_dur).max(0.0);
        self.scroll_t = self.scroll_t.clamp(0.0, max_t);
        self.scroll_y = self.scroll_y.clamp(0.0, (total_h - f.lanes.height() * 0.7).max(0.0));

        // Follow: page (never glide) when the playhead nears the right edge. A user
        // scroll or zoom that leaves the playhead off screen, or past the paging line,
        // switches following off (otherwise scrolling back to earlier material would be
        // yanked forward the moment the playhead crossed that line); one that keeps or
        // brings it inside keeps following.
        let playhead_x = (self.cursor() - self.scroll_t) * self.pps;
        if user_moved {
            self.follow = playhead_x >= 0.0 && playhead_x <= view_w * 0.95;
        }
        if self.reveal {
            self.follow = true;
        }
        // A press holds the view still: a page under a drag would move what is dragged, or
        // the place it is dragged to, away from the hand. A reveal is asked for, and goes.
        let paging = (self.playing && !paused) || self.reveal;
        if paging && self.follow && !self.mid_pan && (playhead_x > view_w * 0.95 || playhead_x < 0.0) {
            // Leaving to the right the playhead comes in near the left edge; leaving to the
            // left, near the right one, and never before time zero. Gone back by a stop, it
            // comes in near the left edge, where the next play would not page at once.
            let back = playhead_x < 0.0 && self.returned != Some(self.sought);
            self.scroll_t = match back {
                true => (self.cursor() - 0.95 * self.view_dur).max(0.0),
                false => (self.cursor() - 0.05 * self.view_dur).clamp(0.0, max_t.max(self.cursor() - 0.9 * self.view_dur)),
            };
        }
        self.reveal = false;
    }
}
