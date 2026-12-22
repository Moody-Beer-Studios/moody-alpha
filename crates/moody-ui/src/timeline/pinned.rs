//! The master and the monitor as two rows pinned under the tracks' headers, as their strips
//! stand at the end of the mixer: the tracks scroll beneath them. Each is a header in the
//! tracks' columns: its name, the level block (the master's meter and gain; the monitor's
//! level, which has no meter) and, on line 2, the master's fx and the monitor's Dim, Mono
//! and Swap; the monitor's Mute stands in the tracks' M column. They are not tracks: not
//! selected, moved or dropped on, and their lane side is ground alone. Each is hidden and
//! shown on its own (`track.toggle_hidden`), and has a height of its own once its upper
//! edge was dragged: they stand on the timeline's end, so it is that edge that moves.

use super::header::{HeaderLayout, LevelDrag};
use super::{Frame, GRIP, Press};
use crate::app::{App, MAX_TRACK_H, MIN_TRACK_H};
use crate::context::Target;
use crate::gestures::{Kind, Place, SHIFT, headers};
use crate::kit::icon::fx_rack;
use crate::kit::{self, Look, State, button, level};
use crate::pointer::Pointer;
use eframe::egui::{self, Pos2, Rect, pos2};
use moody_model::{AutoOwner, AutoTarget};
use serde_json::{Value, json};

/// A pinned row's height until it has one of its own: while the tracks are 48 high or
/// more, and while they are lower.
pub(crate) const PIN_H: f32 = 48.0;
pub(crate) const PIN_LOW: f32 = 24.0;
/// The least of the tracks' area the pinned rows leave: they are lower, and then gone, in
/// a timeline too short for them.
const LEAST_LANES: f32 = 72.0;
/// The monitor's switches, in the order the mixer's strip has them, and what each runs.
const SWITCHES: [(&str, &str); 4] = [
    ("Dim", "monitor.toggle_dim"),
    ("Mono", "monitor.toggle_mono"),
    ("Swap", "monitor.toggle_swap"),
    ("Mute", "monitor.toggle_mute"),
];
const MUTE: usize = 3;

/// One of the two pinned rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinnedRow {
    /// The row's header, under the tracks' headers.
    pub rect: Rect,
    /// Its lane side: ground alone.
    pub lane: Rect,
    pub name: Rect,
    /// The level block, in the tracks' column: the meter and the gain in one.
    pub level: Rect,
    pub rails: [Option<Rect>; 2],
    /// Where the level is written while it is pointed at or held, in a row of two lines.
    pub value: Option<Rect>,
    /// The master's fx, on line 2: opens the list of its chain.
    pub fx: Option<Rect>,
    /// The monitor's Mute, in the tracks' M column.
    pub mute: Option<Rect>,
    /// The monitor's Dim, Mono and Swap, on line 2.
    pub words: [Option<Rect>; 3],
}

/// Where the pinned rows are: the master's, and under it the monitor's, each while shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinnedLayout {
    /// Both rows across the timeline, with the line above them.
    pub rect: Rect,
    pub master: Option<PinnedRow>,
    pub monitor: Option<PinnedRow>,
}

impl PinnedLayout {
    /// The rows shown, top to bottom, and whether each is the monitor's.
    fn rows(&self) -> impl Iterator<Item = (&PinnedRow, bool)> {
        self.master.iter().map(|row| (row, false)).chain(self.monitor.iter().map(|row| (row, true)))
    }

    /// The row whose upper edge is under `p`, across its header: the monitor's (true) or
    /// the master's. The line over a row is its edge too.
    fn grip_at(&self, p: Pos2) -> Option<bool> {
        let on = |r: Rect| p.x >= r.left() && p.x <= r.right() && p.y >= r.top() - 1.0 && p.y < r.top() + GRIP;
        self.rows().find(|(row, _)| on(row.rect)).map(|(_, monitor)| monitor)
    }
}

/// A drag of a pinned row's upper edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PinGrip {
    pub monitor: bool,
    pub at: f32,
    /// How high the row was at the press, and the height of its own it had, which Escape
    /// puts back.
    pub base: f32,
    pub before: Option<f32>,
}

/// What a press on a pinned row's level block drags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PinLevel {
    pub monitor: bool,
    pub at: Pos2,
    pub orig: f64,
    pub drag: LevelDrag,
}

impl App {
    /// The height a pinned row has until it has one of its own.
    fn pin_default(&self) -> f32 {
        if self.track_h >= PIN_H { PIN_H } else { PIN_LOW }
    }

    /// What the pinned rows may take together of a timeline `rect` whose foot is `foot`
    /// high: the tracks keep `LEAST_LANES`.
    fn pinned_room(&self, rect: Rect, foot: f32) -> f32 {
        rect.height() - super::RULER_H - self.global_h() - foot - LEAST_LANES - 1.0
    }

    /// How high the master's and the monitor's rows are in a timeline `rect`, whose foot is
    /// `foot` high; none for a hidden one. Too high for it, the higher gives way first, down
    /// to two lines; then they are low; then there are none.
    fn pinned_heights(&self, rect: Rect, foot: f32) -> [Option<f32>; 2] {
        let view = self.session.view();
        let own = |n: usize| self.pin_h[n].unwrap_or(self.pin_default());
        let mut rows = [(!view.master_hidden).then(|| own(0)), (!view.monitor_hidden).then(|| own(1))];
        let room = self.pinned_room(rect, foot);
        let total = |rows: &[Option<f32>; 2]| rows.iter().flatten().sum::<f32>();
        let order = if rows[0] >= rows[1] { [0, 1] } else { [1, 0] };
        for n in order {
            let over = total(&rows) - room;
            if let Some(h) = rows[n].as_mut().filter(|h| over > 0.0 && **h > PIN_H) {
                *h = (*h - over).max(PIN_H);
            }
        }
        if total(&rows) > room {
            rows = rows.map(|h| h.map(|_| PIN_LOW));
        }
        if total(&rows) > room { [None; 2] } else { rows }
    }

    /// How much of the timeline `rect` the pinned rows take, the line above them and the
    /// foot under them: where the tracks' lanes end, from its bottom.
    pub(super) fn pinned_height(&self, rect: Rect) -> f32 {
        let foot = self.foot_height();
        let rows = self.pinned_heights(rect, foot);
        foot + if rows == [None; 2] { 0.0 } else { rows.iter().flatten().sum::<f32>() + 1.0 }
    }

    /// Where the pinned rows are; none in a timeline too short for them, or with both hidden.
    pub fn pinned_layout(&self) -> Option<PinnedLayout> {
        let (window, foot) = (self.window, self.foot_height());
        let heights = self.pinned_heights(window, foot);
        if heights == [None; 2] {
            return None;
        }
        let bottom = window.bottom() - foot;
        let top = bottom - heights.iter().flatten().sum::<f32>();
        let (left, split, right) = (window.left(), self.lanes.left(), window.right());
        let width = split - left;
        let row = |y: f32, h: f32, monitor: bool| {
            // The tracks' columns, of a track that records nothing and has no buttons.
            let facts = super::header::Facts { stereo: true, ..Default::default() };
            let head: HeaderLayout = super::header::header_layout(moody_model::TrackId::new(), left, width, y, h, facts);
            // Line 2 begins where a track's does; its buttons end where line 1's controls do.
            let line = head.auto_rows.filter(|_| head.two_lines);
            let end = super::header::columns(left, width).0;
            let mut x = line.map_or(0.0, |r| r.left());
            let mut next = |w: f32| {
                let r = line.map(|l| Rect::from_min_size(pos2(x, l.top()), egui::vec2(w, button::HEAD_H)));
                x += w + button::HEAD_GAP;
                r.filter(|r| r.right() <= end)
            };
            let fx = if monitor { None } else { next(button::HEAD_W) };
            let words = match monitor {
                true => [0, 1, 2].map(|n| next(button::head_word_width(SWITCHES[n].0) + 4.0)),
                false => [None; 3],
            };
            let mute = monitor.then_some(head.buttons[0]);
            // The name has the room of the letters a pinned row lacks.
            let name_right = mute.map_or(head.level.left() - 6.0, |m| m.left() - 3.0);
            PinnedRow {
                rect: Rect::from_min_max(pos2(left, y), pos2(split - 1.0, y + h - 1.0)),
                lane: Rect::from_min_max(pos2(split, y), pos2(right, y + h - 1.0)),
                name: Rect::from_min_max(head.name.min, pos2(name_right.max(head.name.left()), head.name.bottom())),
                level: head.level,
                rails: if monitor { level::rails(head.level, level::Rails::One) } else { head.rails },
                value: head.value,
                fx,
                mute,
                words,
            }
        };
        Some(PinnedLayout {
            rect: Rect::from_min_max(pos2(left, top - 1.0), pos2(right, bottom)),
            master: heights[0].map(|h| row(top, h, false)),
            monitor: heights[1].map(|h| row(bottom - h, h, true)),
        })
    }

    /// The place of the table of gestures at `p` in the pinned rows.
    fn pinned_place(&self, layout: &PinnedLayout, p: Pos2) -> Place {
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(p));
        if p.x >= self.lanes.left() {
            return headers::PIN_LANES;
        }
        if layout.grip_at(p).is_some() {
            return headers::PIN_GRIP;
        }
        // The line under a row is that row's.
        let Some((row, monitor)) = layout.rows().find(|(row, _)| p.y <= row.rect.bottom() + 1.0) else {
            return headers::PIN_LANES;
        };
        match monitor {
            false if row.level.contains(p) => headers::PIN_MASTER_LEVEL,
            false if on(row.fx) => headers::PIN_MASTER_FX,
            false => headers::PIN_MASTER,
            true if row.level.contains(p) => headers::PIN_MONITOR_LEVEL,
            true if on(row.mute) || row.words.iter().any(|r| on(*r)) => headers::PIN_MONITOR_BUTTON,
            true => headers::PIN_MONITOR,
        }
    }

    /// A press under the tracks' area is the pinned rows': it never reaches a track
    /// scrolled beneath them.
    pub(super) fn press_pinned(&mut self, f: &Frame, p: Pos2) -> bool {
        if p.y < f.lanes.bottom() {
            return false;
        }
        let Some(layout) = self.pinned_layout() else {
            // Beside the foot, with no row over it.
            self.press_on(headers::PIN_LANES);
            return true;
        };
        let place = self.pinned_place(&layout, p);
        self.press_on(place);
        let level_of = |row: Option<&PinnedRow>| row.map_or(LevelDrag { span: level::LEAST_SPAN, up: false }, block);
        fn block(row: &PinnedRow) -> LevelDrag {
            match row.level.width() < 20.0 {
                true => LevelDrag { span: row.level.height().max(level::LEAST_RISE), up: true },
                false => LevelDrag { span: row.level.width().max(level::LEAST_SPAN), up: false },
            }
        }
        if let Some(monitor) = layout.grip_at(p).filter(|_| place == headers::PIN_GRIP) {
            let n = usize::from(monitor);
            if self.pin_grip_click.second(monitor, f.now) {
                self.does(Kind::Double);
                self.pin_h[n] = None;
            } else {
                let base = self.pinned_heights(f.rect, self.foot_height())[n].unwrap_or(PIN_H);
                self.press = Press::PinGrip(PinGrip { monitor, at: p.y, base, before: self.pin_h[n] });
            }
        } else if place == headers::PIN_MASTER_LEVEL {
            // As the mixer's fader: a second press soon after the first is 0 dB.
            if self.pin_click.second(false, f.now) {
                self.does(Kind::Double);
                if !self.automate_once(AutoOwner::Master, &AutoTarget::Gain, 0.0) {
                    self.act("master.set_gain", json!({ "db": 0.0 }));
                }
            } else {
                let orig = self.master_level();
                self.press = Press::PinLevel(PinLevel { monitor: false, at: p, orig, drag: level_of(layout.master.as_ref()) });
            }
        } else if place == headers::PIN_MONITOR_LEVEL {
            if self.pin_click.second(true, f.now) {
                self.does(Kind::Double);
                self.set_monitor(|m| m.level_db = 0.0, true);
            } else {
                let orig = self.monitor_section().level_db;
                self.press = Press::PinLevel(PinLevel { monitor: true, at: p, orig, drag: level_of(layout.monitor.as_ref()) });
            }
        } else if place == headers::PIN_MASTER_FX {
            self.does(Kind::Click);
            self.toggle_fx_list(None, layout.master.and_then(|row| row.fx).unwrap_or(Rect::NOTHING));
        } else if place == headers::PIN_MONITOR_BUTTON {
            let rects = layout.monitor.map_or([None; 4], |row| [row.words[0], row.words[1], row.words[2], row.mute]);
            if let Some(n) = rects.iter().position(|r| r.is_some_and(|r| r.contains(p))) {
                self.does(Kind::Click);
                self.audio_command(SWITCHES[n].1, &Value::Null);
            }
        }
        true
    }

    /// Whether the pinned level under `p` is the thin meter, dragged up and down; none
    /// where there is no level.
    pub(super) fn pinned_level_at(&self, p: Pos2) -> Option<bool> {
        let layout = self.pinned_layout()?;
        layout.rows().map(|(row, _)| row.level).find(|r| r.contains(p) && layout.grip_at(p).is_none()).map(|r| r.width() < 20.0)
    }

    /// Whether the upper edge of a pinned row is under `p`.
    pub(super) fn on_pinned_grip(&self, p: Pos2) -> bool {
        self.pinned_layout().is_some_and(|layout| layout.grip_at(p).is_some())
    }

    /// Follows a drag of a pinned row's upper edge: the row gets the height the pointer is
    /// at, up to what the tracks and the other row leave it.
    pub(super) fn drag_pinned_grip(&mut self, p: Pos2) {
        let Press::PinGrip(held) = self.press else { return };
        // It holds from the press: there is no distance to start it.
        self.does(Kind::Drag);
        if (p.y - held.at).abs() > 2.0 {
            self.pin_grip_click.forget();
        }
        let n = usize::from(held.monitor);
        let foot = self.foot_height();
        let other = self.pinned_heights(self.window, foot)[1 - n].unwrap_or(0.0);
        let most = (self.pinned_room(self.window, foot) - other).clamp(MIN_TRACK_H, MAX_TRACK_H);
        let h = (held.base + held.at - p.y).round().clamp(MIN_TRACK_H, most);
        // Near the height it has without one of its own it has none; near whole lines it
        // lands on them, as a track's.
        let own = match (h - self.pin_default()).abs() < 2.0 {
            true => None,
            false => Some(super::header::snapped(h).min(most)),
        };
        // Taken at the start of the next frame, as the headers' width is.
        self.pin_h_dragged = Some((n, own));
    }

    /// The master's level as its block shows it: its automation's while that plays.
    fn master_level(&self) -> f64 {
        let gain = self.session.project().props.master.gain_db;
        self.shown_value(AutoOwner::Master, &AutoTarget::Gain).unwrap_or(gain)
    }

    /// Follows a drag of a pinned row's level block: the master's gain as one undo step, or
    /// written to its lane; the monitor's level, which is this machine's.
    pub(super) fn drag_pinned(&mut self, p: Pos2, fine: bool) {
        let Press::PinLevel(held) = self.press else { return };
        let d = self.finer.moved(p, fine, crate::finer::FINE);
        if (p - held.at).length() > 2.0 {
            self.pin_click.forget();
        }
        // Back where it was pressed is no edit: a click leaves no undo step.
        if d == egui::Vec2::ZERO && !self.session.previewing() && !self.pin_moved {
            return;
        }
        self.does_live(Kind::Drag, SHIFT);
        self.pin_moved = true;
        let db = level::dragged(held.orig, if held.drag.up { -d.y } else { d.x }, held.drag.span);
        if held.monitor {
            self.set_monitor(|m| m.level_db = db, false);
        } else if !self.automate(AutoOwner::Master, &AutoTarget::Gain, db) {
            self.preview("master.set_gain", json!({ "db": db }));
        }
    }

    /// Lets go of a pinned level: the monitor's is kept for this machine.
    pub(super) fn release_pinned(&mut self, press: &Press) {
        if let Press::PinLevel(held) = press {
            if held.monitor && self.pin_moved {
                self.set_monitor(|_| {}, true);
            }
            self.pin_moved = false;
        }
    }

    /// Escape on a pinned level held: the monitor's level has no preview to take back.
    pub(crate) fn pinned_escape(&mut self) -> bool {
        if let Press::PinGrip(held) = self.press {
            self.pin_h[usize::from(held.monitor)] = held.before;
            (self.press, self.pin_h_dragged) = (Press::None, None);
            return true;
        }
        let Press::PinLevel(held) = self.press else { return false };
        if held.monitor {
            self.set_monitor(|m| m.level_db = held.orig, false);
        }
        self.session.cancel_preview();
        (self.press, self.pin_moved) = (Press::None, false);
        true
    }

    /// A right click on a pinned row opens its menu: the Master menu, as on its strip, or the
    /// monitor's.
    pub(super) fn right_on_pinned(&mut self, p: Pos2) {
        let Some(layout) = self.pinned_layout().filter(|_| p.x < self.lanes.left()) else { return };
        let Some((_, monitor)) = layout.rows().find(|(row, _)| p.y <= row.rect.bottom() + 1.0) else { return };
        self.did(self.pinned_place(&layout, p), Kind::Right);
        self.open_context_on(p, if monitor { Target::Monitor } else { Target::Master });
    }

    /// The two rows, over whatever of the tracks reaches under them.
    pub(super) fn draw_pinned(&self, painter: &egui::Painter, f: &Frame) {
        let t = &self.theme;
        let Some(layout) = self.pinned_layout() else {
            // With no row over it the foot has the lanes' end beside it to itself.
            let beside = Rect::from_min_max(pos2(self.lanes.left() - 1.0, f.rect.bottom() - self.foot_height()), f.rect.max);
            painter.rect_filled(beside, 0.0, t.bg);
            painter.rect_filled(Rect::from_min_size(beside.min, egui::vec2(beside.width(), 1.0)), 0.0, t.line);
            painter.rect_filled(Rect::from_min_size(beside.min, egui::vec2(1.0, beside.height())), 0.0, t.line);
            return;
        };
        let painter = painter.with_clip_rect(Rect::from_min_max(layout.rect.min, f.rect.max));
        // The lane side: ground alone, down to the timeline's end beside the foot.
        let lanes = Rect::from_min_max(pos2(self.lanes.left(), layout.rect.top()), f.rect.max);
        painter.rect_filled(lanes, 0.0, t.bg);
        let pointer = f.below.filter(|_| matches!(self.press, Press::None));
        let state = |r: Rect| State::at(r, pointer, f.down);
        let section = self.monitor_section();
        for (row, monitor) in layout.rows() {
            painter.rect_filled(row.rect, 0.0, t.header_folder);
            painter.rect_filled(row.lane, 0.0, t.lane.gamma_multiply(0.55));
            // The line under the row, as under a track's.
            let under = Rect::from_min_max(pos2(f.rect.left(), row.rect.bottom()), pos2(f.rect.right(), row.rect.bottom() + 1.0));
            painter.rect_filled(under, 0.0, t.line);
            let clip = painter.with_clip_rect(row.rect);
            let name = if monitor { "Monitor" } else { "Master" };
            let ink = if monitor && section.mute { t.dim } else { t.text };
            let mut job = egui::text::LayoutJob::simple_singleline(name.into(), kit::font::bold(12.0), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((row.name.width() - 6.0).max(0.0));
            let galley = clip.layout_job(job);
            clip.galley(pos2(row.name.left(), row.name.center().y - galley.size().y * 0.5), galley, ink);
            let held = matches!(self.press, Press::PinLevel(held) if held.monitor == monitor);
            let pointed = pointer.is_some_and(|p| row.level.contains(p));
            let level_state = match (held, pointed) {
                (true, _) => State::Press,
                (false, true) => State::Hover,
                _ => State::Rest,
            };
            // The monitor has no meter, as its strip: one empty rail under its level.
            let (volume, shown) = match monitor {
                true => {
                    let floor = [crate::meter::FLOOR; 2];
                    let shown = level::Level { now: floor, hold: floor, rails: level::Rails::One, clip: false, volume: 0.0 };
                    (section.level_db, shown)
                }
                false => {
                    let m = self.master_meter();
                    (
                        self.master_level(),
                        level::Level { now: m.db, hold: m.hold, rails: level::Rails::Two, clip: m.clip, volume: 0.0 },
                    )
                }
            };
            level::draw(&clip, t, row.level, &level::Level { volume, ..shown }, level_state);
            if let (Some(value), true) = (row.value, held || pointed) {
                level::value(&clip, t, value.right_top(), volume, held);
            }
            if let Some(r) = row.fx {
                let chain = &self.session.project().props.master.fx;
                let runs = chain.iter().filter(|slot| !slot.bypass).count();
                let group = t.head_group(false);
                button::head_ground(&clip, r, group);
                let open = self.fx_list_owner() == Some(None);
                let look = match (open, state(r)) {
                    (false, State::Rest | State::NotNow) => Look::new(egui::Color32::TRANSPARENT, group.ink),
                    (on, state) => t.head_button(state, on, true),
                };
                button::head_ground(&clip, r, look);
                let ink = if runs == 0 && !chain.is_empty() { t.faint.gamma_multiply(0.45) } else { look.ink };
                fx_rack(&clip, r.center(), ink, runs.min(3));
            }
            let on = [section.dim, section.mono, section.swap, section.mute];
            if let Some(r) = row.mute {
                button::letter(&clip, r, "M", t.letter_button(state(r), on[MUTE].then_some(t.mute_fill)));
            }
            for (n, r) in row.words.iter().enumerate() {
                let Some(r) = *r else { continue };
                // On a faint ground at rest, as a header's groups: they read as buttons.
                let look = match (on[n], state(r)) {
                    (true, state) => t.head_lit(state, if n == 0 { t.solo } else { t.accent }),
                    (false, State::Rest | State::NotNow) => t.head_group(false),
                    (false, state) => t.head_button(state, false, true),
                };
                button::head_ground(&clip, r, look);
                let font = egui::FontId::proportional(11.0);
                clip.text(r.center(), egui::Align2::CENTER_CENTER, SWITCHES[n].0, font, look.ink);
            }
        }
        // The line the tracks scroll under.
        let top = layout.rect.top();
        painter.rect_filled(Rect::from_min_max(layout.rect.min, pos2(layout.rect.right(), top + 1.0)), 0.0, t.line);
        // Between the headers and the lanes, as beside the tracks.
        let x = self.lanes.left() - 1.0;
        painter.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 1.0, f.rect.bottom())), 0.0, t.line);
        if matches!(self.press, Press::None) {
            self.pinned_tips(&f.pointer_below, &layout);
        }
    }

    /// What the rows' controls are, after a rest on them.
    fn pinned_tips(&self, pointer: &Pointer, layout: &PinnedLayout) {
        if let Some(r) = layout.master.and_then(|row| row.fx).filter(|_| self.fx_list_owner() != Some(None)) {
            let says = match self.session.project().props.master.fx.len() {
                0 => "No fx on the master: add one".to_string(),
                n => format!("{n} fx on the master: open the chain"),
            };
            self.tip(pointer, r, says, "");
        }
        if let Some(master) = &layout.master {
            self.tip(pointer, master.level, "The master's volume and its level", "master.set_gain");
        }
        let Some(monitor) = &layout.monitor else { return };
        for (r, (_, action)) in [monitor.words[0], monitor.words[1], monitor.words[2], monitor.mute].into_iter().zip(SWITCHES) {
            if let Some(r) = r {
                self.tip_of(pointer, r, action);
            }
        }
        let says = "The monitor's level: what you hear, never what is rendered";
        self.tip(pointer, monitor.level, says, "");
    }
}
