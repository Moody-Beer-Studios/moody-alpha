//! The Editor on an audio item (16a): two views of it, Waveform and Pitch, the one last
//! chosen on its track kept with the view (`EditorPanel::pitch`).
//!
//! Waveform: a level scale where the piano keys are, the item's sound across the height (a
//! band a channel, its samples themselves once zoomed in far enough), the rest of its source
//! faint outside it, its transients and warp markers, and the gain line over it, 10 points a
//! dB so that a drag of 0.1 dB a point stays under the pointer. Select drags the line's
//! points up and down and selects a stretch of time off it, which `⌥↑` `⌥↓` and `⌫` then
//! change the line over; the stretch selects the points inside it too, and a click selects a
//! point, so that a drag on one moves them all (`#audio-gainsel`). `⌥` draws the line and
//! takes its points away; a drag on a warp marker moves it, and `⌘⌥` adds and removes them. Every change is one of the core's gain line
//! actions, previewed while dragged and one undo step when let go.
//!
//! Pitch: the notes found in the sound, on the piano roll's rows (`pitch.rs`).

use super::draw::text_in;
use super::press::EdPress;
use super::{EditorLayout, GAP, HEAD_H, KEYS_W, RULER_H};
use crate::app::App;
use crate::finer::Finer;
use crate::gestures::{Kind, SHIFT, editor as places};
use crate::kit::State;
use crate::panel::{self, Lower};
use eframe::egui::{Align2, Color32, CursorIcon, FontId, Mesh, Modifiers, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use moody_model::{AutoPoint, Content, FADER_FLOOR_DB, GAIN_LINE_RANGE, GAIN_POINT_GAP, GainLine, Item, ItemId};
use serde_json::{Value, json};

/// The view an audio item is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioView {
    Waveform,
    Pitch,
}

/// Where the Waveform view's own parts are; the rest is `EditorLayout`'s, with `keys` the
/// level scale and `notes` the waveform.
#[derive(Clone, Debug)]
pub struct WaveLayout {
    pub view: AudioView,
    /// The head's buttons: Waveform | Pitch, and Gain line ▾ in the Waveform view.
    pub waveform_button: Rect,
    pub pitch_button: Rect,
    pub gain_menu: Option<Rect>,
    /// The bands of the waveform, a channel each, top to bottom.
    pub bands: Vec<Rect>,
    /// The height of 0 dB on the gain line.
    pub zero_y: f32,
    /// How many times its level the waveform is drawn (D-14).
    pub zoom: f32,
    /// The source's frames a second.
    pub rate: f64,
    /// The gain line's points in sight, by their place in the line, where each is drawn.
    pub points: Vec<(usize, Pos2)>,
    /// The stretch of time selected, seconds on the timeline.
    pub stretch: Option<(f64, f64)>,
    /// The gain points selected, by their place in the line.
    pub selected: Vec<usize>,
    /// The item's fades and gain handle (`wave_handles.rs`).
    pub handles: super::Handles,
    /// The Pitch view's parts, when it is shown.
    pub pitch: Option<super::pitch::PitchLayout>,
}

/// Points a dB on the gain line: a drag of 0.1 dB a point stays under the pointer.
const PT_PER_DB: f32 = 10.0;
/// How far above the middle of the waveform 0 dB is, as a part of its half height: room for
/// a boost above it and the usual dips below.
const ZERO_UP: f32 = 0.58;
/// The line is drawn at least this far inside the waveform's edges; the foot, this high, is
/// silence.
const EDGE: f32 = 2.0;
const FOOT: f32 = 4.0;
/// How near a point a press takes it, and how near the line, points.
const POINT_REACH: f32 = 6.0;
const LINE_REACH: f32 = 5.0;
/// Drawing the line: a point every this many points across.
const DRAW_STEP: f32 = 4.0;
/// Zoomed in past this many points a sample the waveform is its samples joined by a line,
/// and past `DOTS_FROM` a dot on each; time zooms in to `MOST_PER_SAMPLE`.
const SAMPLES_FROM: f64 = 4.0;
const DOTS_FROM: f64 = 8.0;
const MOST_PER_SAMPLE: f64 = 16.0;
/// How far the waveform's height zooms: 1 to 64 times its level.
const WAVE_ZOOM: (f32, f32) = (1.0, 64.0);
/// Below this a band a channel is too low to read: one band then shows them all.
const MIN_BAND_H: f32 = 40.0;
/// The levels the scale names, when there is room between them.
const SCALE_DB: [f64; 9] = [0.0, -6.0, -12.0, -18.0, -24.0, -36.0, -48.0, -60.0, -72.0];
/// A selected gain point's radius, points: an unselected one's is 3.5.
const SELECTED_R: f32 = 4.5;
/// Transients closer than this on average are not drawn, as in the timeline.
const MIN_GAP: f32 = 6.0;

/// What a press in the waveform is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GainHit {
    /// A point of the gain line, by its place in it.
    Point(usize),
    /// The line between points: those either side in time, none at an end of it.
    Line {
        left: Option<usize>,
        right: Option<usize>,
    },
    Wave,
}

/// Where on the timeline `item` plays its source's second `s`, or would past its ends.
pub(super) fn time_of(item: &Item, s: f64) -> f64 {
    let offset = item.offset().unwrap_or(0.0);
    let x = item.warp.position(s);
    if item.reversed { item.end() - (x - offset) } else { item.start + x - offset }
}

/// The source second `item` plays at `t`, or would past its ends.
pub(super) fn source_of(item: &Item, t: f64) -> f64 {
    item.source_at(t).unwrap_or(0.0)
}

/// A level as a label says it: "−3.5 dB", "−∞ dB".
fn db_label(db: f64, fine: bool) -> String {
    if db <= FADER_FLOOR_DB {
        return "−∞ dB".into();
    }
    let text = if fine { format!("{:.2}", db.abs()) } else { format!("{:.1}", db.abs()) };
    let sign = if db < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0') {
        "−"
    } else if db > 0.0 {
        "+"
    } else {
        ""
    };
    format!("{sign}{text} dB")
}

/// `line` as `item.set_gain_line` takes it.
fn points_text(line: &GainLine) -> String {
    line.points().iter().map(|p| format!("{}:{}:{}", p.t, p.v, p.bend)).collect::<Vec<_>>().join(",")
}

/// `line` with what was drawn in place of the points it was drawn over.
fn drawn_line(line: &GainLine, drawn: &[(f64, f64)]) -> GainLine {
    let lo = drawn.iter().map(|d| d.0).fold(f64::INFINITY, f64::min) - GAIN_POINT_GAP;
    let hi = drawn.iter().map(|d| d.0).fold(f64::NEG_INFINITY, f64::max) + GAIN_POINT_GAP;
    let mut points: Vec<AutoPoint> = line.points().iter().copied().filter(|p| p.t < lo || p.t > hi).collect();
    for &(s, db) in drawn {
        points.retain(|p| (p.t - s).abs() >= GAIN_POINT_GAP);
        points.push(AutoPoint::new(s, db));
    }
    points.sort_by(|a, b| a.t.total_cmp(&b.t));
    GainLine(points)
}

/// `line` without the points `gone`.
fn without(line: &GainLine, gone: &[usize]) -> GainLine {
    GainLine(line.points().iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, p)| *p).collect())
}

impl EditorLayout {
    /// Whether it is the Waveform view of an audio item: no rows, a waveform's height.
    pub fn waveform(&self) -> bool {
        self.audio.as_ref().is_some_and(|w| w.view == AudioView::Waveform)
    }

    /// The height the gain line is drawn at for `db`, held inside the waveform.
    pub fn gain_y(&self, db: f64) -> f32 {
        let zero = self.audio.as_ref().map_or(self.notes.center().y, |a| a.zero_y);
        (zero - db.max(-1000.0) as f32 * PT_PER_DB).clamp(self.notes.top() + EDGE, self.notes.bottom() - EDGE)
    }

    /// The level the gain line sets at height `y`: the foot is silence.
    pub fn gain_db_at(&self, y: f32) -> f64 {
        if y >= self.notes.bottom() - FOOT {
            return FADER_FLOOR_DB;
        }
        let zero = self.audio.as_ref().map_or(self.notes.center().y, |a| a.zero_y);
        let db = ((zero - y) / PT_PER_DB) as f64;
        ((db * 100.0).round() / 100.0).clamp(GAIN_LINE_RANGE.0, GAIN_LINE_RANGE.1)
    }

    /// The lowest level drawn above the foot: a drag starts from it for a point below it.
    fn lowest_drawn(&self) -> f64 {
        let zero = self.audio.as_ref().map_or(self.notes.center().y, |a| a.zero_y);
        ((zero - (self.notes.bottom() - FOOT)) / PT_PER_DB) as f64
    }

    /// The level a drag that moved `base` by `delta` dB sets: under what is drawn above
    /// the foot is silence.
    fn dragged(&self, base: f64, delta: f64) -> f64 {
        let v = ((base.max(self.lowest_drawn()) + delta) * 1000.0).round() / 1000.0;
        if v < self.lowest_drawn() - 0.05 { FADER_FLOOR_DB } else { v.min(GAIN_LINE_RANGE.1) }
    }
}

impl App {
    /// The Editor's parts for the audio item `item`.
    pub(super) fn wave_layout_in(&self, zone: Rect, item: &Item) -> EditorLayout {
        let grip = self.grip_of(Lower::Editor, zone);
        let inner = panel::inner(zone);
        let head = panel::line(zone);
        let body_top = panel::bar_bottom(head) + GAP;
        let left = inner.left() + KEYS_W;
        let ruler = Rect::from_min_max(pos2(left, body_top), pos2(inner.right(), body_top + RULER_H));
        let notes = Rect::from_min_max(pos2(left, ruler.bottom()), inner.max);
        let keys = Rect::from_min_max(pos2(inner.left(), notes.top()), pos2(left - 1.0, notes.bottom()));
        let project = self.session.project();
        let track = project.item(item.id).map(|p| p.track.id);
        let view = if track.is_some_and(|t| self.editor.pitch.contains(&t)) { AudioView::Pitch } else { AudioView::Waveform };
        // The head: the item's name, then Waveform | Pitch, then the view's own buttons.
        let (top, h) = (head.top() + 1.0, HEAD_H - 2.0);
        let waveform_button = Rect::from_min_size(pos2(head.left() + 200.0, top), vec2(76.0, h));
        let pitch_button = Rect::from_min_size(pos2(waveform_button.right() + 3.0, top), vec2(52.0, h));
        let gain_menu = Rect::from_min_size(pos2(pitch_button.right() + 10.0, top), vec2(84.0, h));
        let room = head.right() - panel::BUTTON_H - 8.0;
        let gain_menu = (view == AudioView::Waveform && gain_menu.right() <= room).then_some(gain_menu);
        let source = item.source().and_then(|id| project.source(id));
        let (rate, channels) = match item.source().and_then(|id| self.media.get(id)) {
            Some(audio) => (audio.rate as f64, audio.channels.len()),
            None => source.map_or((48_000.0, 1), |s| (s.rate as f64, s.channels as usize)),
        };
        let bands = if channels >= 2 && notes.height() / channels as f32 >= MIN_BAND_H { channels } else { 1 };
        let band_h = notes.height() / bands as f32;
        let bands = (0..bands)
            .map(|n| Rect::from_min_size(pos2(notes.left(), notes.top() + n as f32 * band_h), vec2(notes.width(), band_h)))
            .collect();
        let half = notes.height() * 0.5 - 6.0;
        let stretch = self.editor.stretch.filter(|(id, ..)| *id == item.id).map(|(_, a, b)| (a, b));
        let mut out = EditorLayout {
            zone,
            grip,
            window: panel::window_rect(head),
            close: panel::close_rect(head),
            item: Some(item.id),
            drums: false,
            follow_view: None,
            piano: None,
            grid: None,
            map_button: None,
            grid_choice: None,
            channel_button: None,
            channel: None,
            quantize: None,
            strengths: Vec::new(),
            step: None,
            trackpad_button: None,
            trackpad_play: None,
            trackpad_set: None,
            trackpad: None,
            key: None,
            key_changes: Vec::new(),
            key_button: None,
            key_menu: None,
            ruler,
            keys,
            notes,
            audio: Some(WaveLayout {
                view,
                waveform_button,
                pitch_button,
                gain_menu,
                bands,
                zero_y: notes.center().y - half * ZERO_UP,
                zoom: self.editor.wave_zoom,
                rate,
                points: Vec::new(),
                stretch,
                selected: Vec::new(),
                handles: super::Handles::default(),
                pitch: None,
            }),
            max_pps: (rate * MOST_PER_SAMPLE).max(super::MAX_PPS),
            lanes: Vec::new(),
            velocity: Rect::NOTHING,
            rows: Vec::new(),
            total_rows: 0,
            top: 0.0,
            row_h: super::PIANO_ROW,
            pps: self.editor.pps,
            scroll_t: self.editor.scroll_t,
            lead: 0.0,
            notes_at: Vec::new(),
            bars: Vec::new(),
            ghosts: Vec::new(),
            others: Vec::new(),
        };
        if view == AudioView::Pitch {
            self.pitch_layout(&mut out, item);
        } else {
            let points: Vec<(usize, Pos2)> = (item.gain_line.points().iter().enumerate())
                .filter_map(|(i, p)| {
                    let t = time_of(item, p.t);
                    let at = pos2(out.x_of(t), out.gain_y(p.v));
                    (t >= item.start - 1e-9 && t <= item.end() + 1e-9 && notes.x_range().contains(at.x)).then_some((i, at))
                })
                .collect();
            let handles = super::wave_handles::handles_of(notes, item, out.pps, |t| out.x_of(t));
            let selected = self.gain_selected(item);
            if let Some(audio) = &mut out.audio {
                audio.points = points;
                audio.selected = selected;
                audio.handles = handles;
            }
        }
        out
    }

    /// What of the gain line a press at `p` takes, in the Waveform view.
    pub(super) fn gain_hit(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> GainHit {
        let Some(w) = layout.audio.as_ref().filter(|w| w.view == AudioView::Waveform) else { return GainHit::Wave };
        if !layout.notes.contains(p) {
            return GainHit::Wave;
        }
        let near = w.points.iter().map(|(i, q)| (*i, q.distance(p))).filter(|(_, d)| *d <= POINT_REACH);
        if let Some((i, _)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return GainHit::Point(i);
        }
        let t = layout.time_at(p.x);
        if t < item.start || t > item.end() {
            return GainHit::Wave;
        }
        if (layout.gain_y(item.gain_line.db_at(source_of(item, t))) - p.y).abs() > LINE_REACH {
            return GainHit::Wave;
        }
        let at: Vec<(usize, f64)> = item.gain_line.points().iter().enumerate().map(|(i, q)| (i, time_of(item, q.t))).collect();
        let left = at.iter().filter(|(_, x)| *x <= t).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| *i);
        let right = at.iter().filter(|(_, x)| *x > t).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| *i);
        GainHit::Line { left, right }
    }

    /// Whether `p` is on the gain line of the Waveform view, where it wins over an end.
    pub(super) fn on_gain_line(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> bool {
        self.gain_hit(layout, item, p) != GainHit::Wave
    }

    pub(super) fn wave_hover_icon(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> Option<CursorIcon> {
        if layout.pitch().is_some() {
            return self.pitch_hover_icon(layout, p);
        }
        if layout.audio.as_ref().is_none_or(|w| w.view != AudioView::Waveform) || !layout.notes.contains(p) {
            return None;
        }
        if let Some(icon) = self.wave_handle_icon(layout, p) {
            return Some(icon);
        }
        if !matches!(self.gain_hit(layout, item, p), GainHit::Point(_)) && self.wave_marker_at(layout, item, p.x).is_some() {
            return Some(CursorIcon::ResizeHorizontal);
        }
        match self.gain_hit(layout, item, p) {
            GainHit::Wave => None,
            _ => Some(CursorIcon::ResizeVertical),
        }
    }

    /// A press on the head's own buttons; whether it was one.
    pub(super) fn wave_head_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item) -> bool {
        let Some(w) = &layout.audio else { return false };
        let Some(track) = self.session.project().item(item.id).map(|f| f.track.id) else { return false };
        if w.waveform_button.contains(p) || w.pitch_button.contains(p) {
            self.did(places::VIEW_BUTTON, Kind::Click);
            if w.pitch_button.contains(p) {
                self.editor.pitch.insert(track);
            } else {
                self.editor.pitch.remove(&track);
            }
            self.editor_lets_go();
            self.editor.gain_sel = None;
            return true;
        }
        if self.pitch_head_press(p, layout, item) {
            return true;
        }
        if let Some(r) = w.gain_menu.filter(|r| r.contains(p)) {
            self.did(places::GAIN_MENU, Kind::Click);
            // Its lines act on the selection: the item shown is made it.
            let view = self.session.view_mut();
            view.selection.items = [item.id].into();
            self.open_context_on(r.left_bottom() + eframe::egui::vec2(0.0, 2.0), crate::context::Target::GainLine);
            return true;
        }
        false
    }

    /// A press in the Waveform view's body, after the head, the ends and the ruler.
    pub(super) fn wave_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, mods: Modifiers, now: f64) {
        if layout.audio.as_ref().is_some_and(|w| w.view == AudioView::Pitch) {
            return self.pitch_press(p, layout, item, mods, now);
        }
        if !layout.notes.contains(p) {
            return self.did(places::REST, Kind::Click);
        }
        if self.wave_handle_press(p, layout, item, now) {
            return;
        }
        // `⌘⌥` is the stretch's press, as on an item in the lanes: a warp marker added,
        // dragged or (on one) removed (`#tools`).
        if mods.alt && mods.command && !mods.shift {
            return self.wave_warp_press(p, layout, item);
        }
        let hit = self.gain_hit(layout, item, p);
        // A warp marker is taken hold of anywhere down its line, without keys or with `⌘`
        // (not snapped), as the timeline takes it by its foot: the Editor is the close view.
        // A gain point under it wins.
        if !mods.alt
            && !mods.shift
            && !mods.ctrl
            && !matches!(hit, GainHit::Point(_))
            && let Some(t) = self.wave_marker_at(layout, item, p.x)
        {
            return self.wave_marker_grab(p, item, t);
        }
        self.press_on(match hit {
            GainHit::Point(_) => places::GAIN_POINT,
            GainHit::Line { .. } => places::GAIN_LINE,
            GainHit::Wave => places::WAVEFORM,
        });
        let (id, t) = (item.id, layout.time_at(p.x));
        let inside = t >= item.start && t <= item.end();
        let line = item.gain_line.clone();
        // `⌥` alone is the pencil: it takes a gain point away, and draws the line elsewhere.
        let pencil = mods.alt && !mods.shift && !mods.command;
        match hit {
            _ if pencil && !matches!(hit, GainHit::Point(_)) && !inside => {
                self.message = "the gain line is drawn inside the item: trim it to reach further".into()
            }
            GainHit::Point(i) if pencil => {
                self.does(Kind::Click);
                self.preview_line(id, without(&line, &[i]));
                self.editor.press = EdPress::GainErase { item: id, line, gone: vec![i], last: p };
            }
            _ if pencil => {
                self.does(Kind::Click);
                let drawn = vec![(source_of(item, t), layout.gain_db_at(p.y))];
                self.editor.label = Some(db_label(drawn[0].1, false));
                let next = drawn_line(&line, &drawn);
                self.editor.press = EdPress::GainDraw { at: p, item: id, line, drawn, last: p, moved: false };
                self.preview_line(id, next);
            }
            _ => {
                let base = |i: usize| line.points()[i].v;
                let selected = self.gain_selected(item);
                let secs = |list: &[usize]| list.iter().map(|&i| line.points()[i].t).collect::<Vec<f64>>();
                let all = |list: &[usize]| list.iter().map(|&i| (i, base(i))).collect::<Vec<_>>();
                let mut then = None;
                let (which, new) = match hit {
                    GainHit::Point(i) if mods.shift => {
                        // ⇧ toggles the point at once, as on an automation point; no drag follows.
                        self.does(Kind::Click);
                        let mut now = selected.clone();
                        match now.iter().position(|&j| j == i) {
                            Some(k) => _ = now.remove(k),
                            None => now.push(i),
                        }
                        self.editor.gain_sel = Some((id, secs(&now)));
                        return;
                    }
                    GainHit::Point(i) => {
                        let was = selected.contains(&i);
                        let now = match (was, mods.command) {
                            (true, _) => selected.clone(),
                            (false, true) => selected.iter().copied().chain([i]).collect(),
                            (false, false) => vec![i],
                        };
                        // Let go of without moving: ⌘ takes a selected point out, a plain click
                        // on one of several selects it alone.
                        then = match (was, mods.command) {
                            (true, true) => Some(secs(&now.iter().copied().filter(|&j| j != i).collect::<Vec<_>>())),
                            (true, false) if now.len() > 1 => Some(secs(&[i])),
                            _ => None,
                        };
                        self.editor.gain_sel = Some((id, secs(&now)));
                        (all(&now), None)
                    }
                    GainHit::Line { left: None, right: None } => (Vec::new(), Some(source_of(item, t))),
                    GainHit::Line { left: Some(l), right: Some(r) } if selected.contains(&l) && selected.contains(&r) => {
                        (all(&selected), None)
                    }
                    GainHit::Line { left, right } => (left.into_iter().chain(right).map(|i| (i, base(i))).collect(), None),
                    GainHit::Wave => {
                        let from = t.clamp(item.start, item.end());
                        // ⇧ or ⌘ at the press: the band adds to the points selected.
                        let kept = if mods.shift || mods.command { secs(&selected) } else { Vec::new() };
                        self.editor.press = EdPress::Stretch { at: p, from, moved: false, kept };
                        return;
                    }
                };
                let finer = Finer::new(p.round(), mods.shift);
                self.editor.press = EdPress::GainMove { at: p, item: id, line, which, new, finer, moved: false, then };
            }
        }
    }

    /// The gain points of `item` selected, by their place in its line.
    pub(super) fn gain_selected(&self, item: &Item) -> Vec<usize> {
        let Some((_, secs)) = self.editor.gain_sel.as_ref().filter(|(id, _)| *id == item.id) else { return Vec::new() };
        (item.gain_line.points().iter().enumerate()).filter(|(_, p)| secs.contains(&p.t)).map(|(i, _)| i).collect()
    }

    /// `⌥↑` `⌥↓` and `⌫` with gain points selected and no stretch: raise or lower them by
    /// 1 dB (`⇧` 0.1), or remove them, as one step. None when none is selected.
    fn gain_selected_key(&mut self, id: ItemId, key: &str, args: &Value) -> Option<(String, Value)> {
        let item = self.session.project().item(id)?.item.clone();
        let selected = self.gain_selected(&item);
        if selected.is_empty() {
            return None;
        }
        let line = match key {
            "note.adjust_velocity" => {
                let by = args.get("by").and_then(Value::as_f64).unwrap_or(0.0);
                let db = by.signum() * if by.abs() >= 10.0 { 0.1 } else { 1.0 };
                let mut out = item.gain_line.clone();
                for &i in &selected {
                    // Silence stays silence: a raise from −∞ has nothing to start from.
                    if out.0[i].v > FADER_FLOOR_DB {
                        let v = ((out.0[i].v + db) * 100.0).round() / 100.0;
                        out.0[i].v = v.clamp(GAIN_LINE_RANGE.0, GAIN_LINE_RANGE.1);
                    }
                }
                out
            }
            _ => {
                self.editor.gain_sel = None;
                without(&item.gain_line, &selected)
            }
        };
        Some(("item.set_gain_line".into(), json!({ "item": id.to_string(), "points": points_text(&line) })))
    }

    /// Previews `line` as the gain line of `item`.
    fn preview_line(&mut self, item: ItemId, line: GainLine) {
        self.editor_preview("item.set_gain_line", json!({ "item": item.to_string(), "points": points_text(&line) }));
    }

    /// The pointer held down at `p` in the Waveform view.
    /// `fine`: `⇧` now, which makes a drag of the gain line finer.
    pub(super) fn wave_drag(&mut self, p: Pos2, layout: &EditorLayout, moved_now: bool, fine: bool) {
        let Some(item) = layout.item.and_then(|id| self.session.project().item(id)).map(|f| f.item.clone()) else { return };
        match &mut self.editor.press {
            EdPress::GainMove { at, item: id, line, which, new, finer, moved, .. } => {
                let dy = at.y - p.y;
                if !*moved && dy.abs() <= 2.0 {
                    return;
                }
                let first = !*moved;
                *moved = true;
                // Whole points, so that a plain drag goes by tenths of a dB and a fine one by hundredths.
                let up = -finer.moved(p.round(), fine, 0.1).y as f64;
                let delta = (up * 10.0).round() / 100.0;
                let mut out = line.clone();
                let mut lead = None;
                for (i, base) in which.iter() {
                    out.0[*i].v = layout.dragged(*base, delta);
                    lead = lead.or(Some(out.0[*i].v));
                }
                if let Some(s) = *new {
                    let v = layout.dragged(0.0, delta);
                    out = out.with_point(s, v).unwrap_or(out);
                    lead = Some(v);
                }
                let id = *id;
                let many = if which.len() > 1 { format!(" · {} points", which.len()) } else { String::new() };
                if first {
                    self.does_live(Kind::Drag, SHIFT);
                }
                self.editor.label = lead.map(|db| db_label(db, fine) + &many);
                self.preview_line(id, out);
            }
            EdPress::GainDraw { at, item: id, line, drawn, last, moved } => {
                if !*moved && (p - *at).length() <= 2.0 {
                    return;
                }
                let first = !*moved;
                *moved = true;
                // A point every few points across from the last one drawn, on the way the
                // pointer went; moved up or down where it was, that point follows.
                let steps = ((p.x - last.x).abs() / DRAW_STEP).floor() as usize;
                let side = (p.x - last.x).signum();
                let from = *last;
                for k in 1..=steps {
                    let x = from.x + side * DRAW_STEP * k as f32;
                    let y = from.y + (p.y - from.y) * (x - from.x) / (p.x - from.x);
                    let t = layout.time_at(x).clamp(item.start, item.end());
                    drawn.push((source_of(&item, t), layout.gain_db_at(y)));
                    *last = pos2(x, y);
                }
                if steps == 0
                    && let Some(d) = drawn.last_mut()
                {
                    d.1 = layout.gain_db_at(p.y);
                    last.y = p.y;
                }
                let (id, next) = (*id, drawn_line(line, drawn));
                if first {
                    self.editor_drags();
                }
                self.editor.label = Some(db_label(layout.gain_db_at(p.y), false));
                self.preview_line(id, next);
            }
            EdPress::GainErase { item: id, line, gone, last } => {
                if !moved_now {
                    return;
                }
                // Near the way the pointer went since the last frame, not only where it is.
                let (from, way) = (*last, p - *last);
                *last = p;
                let near = line.points().iter().enumerate().filter(|(i, q)| {
                    let at = pos2(layout.x_of(time_of(&item, q.t)), layout.gain_y(q.v));
                    let along =
                        if way.length_sq() > 0.0 { ((at - from).dot(way) / way.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
                    !gone.contains(i) && at.distance(from + way * along) <= POINT_REACH
                });
                let more: Vec<usize> = near.map(|(i, _)| i).collect();
                if more.is_empty() {
                    return;
                }
                gone.extend(more);
                let (id, next) = (*id, without(line, gone));
                self.editor_drags();
                self.preview_line(id, next);
            }
            EdPress::Stretch { at, from, moved, kept } => {
                if !*moved && (p.x - at.x).abs() <= 3.0 {
                    return;
                }
                let first = !*moved;
                *moved = true;
                let to = layout.time_at(p.x).clamp(item.start, item.end());
                let (a, b) = (from.min(to), from.max(to));
                let (mut chosen, kept) = (kept.clone(), kept.clone());
                if first {
                    // Selecting reads ⇧ and ⌘ at the press.
                    self.does(Kind::Drag);
                }
                self.editor.stretch = Some((item.id, a, b));
                let label = format!("{:.3} s", b - a);
                let inside: Vec<f64> =
                    item.gain_line.points().iter().map(|q| q.t).filter(|&s| (a..=b).contains(&time_of(&item, s))).collect();
                let n = inside.len();
                chosen.extend(inside.into_iter().filter(|s| !kept.contains(s)));
                self.editor.gain_sel = Some((item.id, chosen));
                self.editor.label = Some(match n {
                    0 => format!("{label} · no points"),
                    1 => format!("{label} · 1 point"),
                    n => format!("{label} · {n} points"),
                });
            }
            _ => {}
        }
    }

    /// Letting go of a press of the Waveform view: a click of the place. What a drag
    /// previewed is committed after.
    pub(super) fn wave_release(&mut self, press: &EdPress, layout: &EditorLayout, mods: Modifiers) {
        self.wave_handle_release(press);
        if let EdPress::GainMove { moved: false, item, then: Some(then), .. } = press {
            self.editor.gain_sel = Some((*item, then.clone()));
        }
        match *press {
            EdPress::GainMove { moved: false, .. } => self.does(Kind::Click),
            EdPress::PitchMove { .. } => self.pitch_release(press),
            EdPress::PitchEnd { moved: false, .. } | EdPress::PitchFormant { moved: false, .. } => self.does(Kind::Click),
            EdPress::PitchCut { .. } | EdPress::PitchStretch { .. } => self.pitch_cut_release(press),
            EdPress::PitchBand { moved: false, at, .. } => {
                self.does(Kind::Click);
                self.editor.pitch_sel = None;
                self.act("cursor.set", json!({ "seconds": self.editor_place(layout, at.x, self.snaps(mods.command)) }));
            }
            EdPress::Stretch { moved: false, at, .. } => {
                self.does(Kind::Click);
                self.editor.stretch = None;
                self.editor.gain_sel = None;
                self.act("cursor.set", json!({ "seconds": self.editor_place(layout, at.x, self.snaps(mods.command)) }));
            }
            _ => {}
        }
    }

    /// `⌥⌘`-wheel and `⌥`-pinch in the Waveform view: the waveform's height.
    pub(super) fn zoom_wave(&mut self, factor: f32) -> bool {
        self.editor.wave_zoom = (self.editor.wave_zoom * factor).clamp(WAVE_ZOOM.0, WAVE_ZOOM.1);
        true
    }

    /// A key of the Editor in the Waveform view: `⌥↑` `⌥↓` (the velocity's keys in the
    /// piano roll) raise and lower the gain line over the selected stretch by 1 dB, with `⇧`
    /// by 0.1; `⌫` puts it back to 0 dB. What it runs, or None when it said why not.
    /// Every other key runs as it is.
    pub(super) fn wave_key(&mut self, id: &str, args: &Value) -> Option<(String, Value)> {
        let item = self.editor_audio()?;
        if !matches!(id, "note.adjust_velocity" | "note.delete") {
            return Some((id.to_string(), args.clone()));
        }
        let Some((_, from, to)) = self.editor.stretch.filter(|(i, ..)| *i == item) else {
            if let Some(next) = self.gain_selected_key(item, id, args) {
                return Some(next);
            }
            self.message =
                "select a stretch of the waveform first: ⌥↑ and ⌥↓ raise and lower the gain line over it, ⌫ puts it back to 0 dB"
                    .into();
            return None;
        };
        let mut over = json!({ "item": item.to_string(), "from": from, "to": to });
        match id {
            "note.adjust_velocity" => {
                let by = args.get("by").and_then(Value::as_f64).unwrap_or(0.0);
                over["db"] = json!(by.signum() * if by.abs() >= 10.0 { 0.1 } else { 1.0 });
                Some(("item.raise_gain_over".into(), over))
            }
            "note.delete" => Some(("item.reset_gain_over".into(), over)),
            _ => None,
        }
    }

    /// The Editor showing an audio item.
    pub(super) fn draw_wave_editor(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        let (Some(w), Some(id)) = (&layout.audio, layout.item) else { return };
        let Some(placed) = self.session.project().item(id) else { return };
        let item = placed.item.clone();
        let inner = panel::inner(layout.zone);
        let head_y = panel::line(layout.zone).center().y;
        // What it is: the item's name, or its track's.
        let mut what = item.name.clone().unwrap_or_else(|| placed.track.props.name.clone());
        if item.mute {
            what = format!("{what} · muted: M unmutes");
        }
        let ink = if item.mute { t.text } else { t.dim };
        let room = w.waveform_button.left().min(layout.window.left()) - 8.0 - inner.left();
        if room > 20.0 {
            let galley = crate::scroll::fitted(painter, what, FontId::proportional(11.0), ink, room);
            painter.galley(pos2(inner.left(), head_y - galley.size().y * 0.5), galley, ink);
        }
        let grouped =
            |r: Rect, text: &str, on: bool| crate::kit::button::grouped(painter, t, r, text, State::hovered(r, hover), on);
        crate::kit::button::group(painter, t, w.waveform_button, w.pitch_button);
        grouped(w.waveform_button, "Waveform", w.view == AudioView::Waveform);
        grouped(w.pitch_button, "Pitch", w.view == AudioView::Pitch);
        if let Some(r) = w.gain_menu {
            crate::kit::button::text(painter, t, r, "Gain line ▾", State::hovered(r, hover), false);
        }
        self.draw_pitch_head(painter, layout, hover);
        self.draw_editor_ruler(painter, layout);
        self.draw_item_ends(painter, layout, &item, hover);
        let notes = layout.notes;
        if w.view == AudioView::Pitch {
            self.draw_pitch_view(painter, layout, w, &item, hover);
        } else {
            painter.rect_filled(layout.keys, 0.0, t.panel);
            painter.rect_filled(layout.notes, 0.0, t.lane);
            let clip = painter.with_clip_rect(notes);
            self.draw_wave_scale(painter, &clip, layout, w);
            if let Some((a, b)) = w.stretch {
                let lit = Rect::from_x_y_ranges(layout.x_of(a)..=layout.x_of(b), notes.y_range());
                clip.rect_filled(lit, 0.0, t.accent.gamma_multiply(0.14));
            }
            let flat = self.session.project().tracks_flat();
            let colour = self.track_colour(&flat, placed.track);
            let wave = t.wave(crate::theme::tint(colour, 0.85, t.lane));
            self.draw_wave_body(&clip, layout, w, &item, wave);
            self.draw_wave_marks(&clip, layout, &item);
            // The item's ends across the waveform: outside them is what a trim brings back.
            for at in [item.start, item.end()] {
                let x = layout.x_of(at).round();
                clip.line_segment([pos2(x, notes.top()), pos2(x, notes.bottom())], Stroke::new(1.0, t.dim));
            }
            self.draw_gain_line_big(&clip, layout, w, &item);
            self.draw_wave_handles(&clip, layout, w, &item, hover);
        }
        // The playhead, through the ruler and the waveform.
        let x = layout.x_of(self.cursor()).round();
        if x >= notes.left() && x <= notes.right() {
            painter.line_segment([pos2(x, layout.ruler.top()), pos2(x, notes.bottom())], Stroke::new(1.0, t.accent));
        }
        self.draw_drag_label(painter, layout, hover);
    }

    /// The level scale beside each band, mirrored about its middle, and its lines across:
    /// what the waveform's height means at its zoom.
    fn draw_wave_scale(&self, painter: &Painter, clip: &Painter, layout: &EditorLayout, w: &WaveLayout) {
        let t = &self.theme;
        let font = FontId::monospace(9.0);
        let x = layout.keys.right() - 5.0;
        for band in &w.bands {
            let (cy, half) = (band.center().y, band.height() * 0.5 - 1.0);
            clip.line_segment([pos2(band.left(), cy), pos2(band.right(), cy)], Stroke::new(1.0, t.line));
            text_in(painter, layout.keys, pos2(x, cy), Align2::RIGHT_CENTER, "−∞", font.clone(), t.dim);
            let mut last = f32::INFINITY;
            for db in SCALE_DB {
                let off = 10f32.powf(db as f32 / 20.0) * w.zoom * half;
                // Off the band, or too near the last one named or the middle.
                if off > half + 0.5 || last - off < 11.0 || off < 9.0 {
                    continue;
                }
                last = off;
                let name = if db == 0.0 { "0".to_string() } else { format!("−{}", -db) };
                for y in [cy - off, cy + off] {
                    clip.line_segment(
                        [pos2(band.left(), y.round()), pos2(band.right(), y.round())],
                        Stroke::new(1.0, t.bar_line),
                    );
                    let at = pos2(x, y.clamp(band.top() + 5.0, band.bottom() - 5.0));
                    text_in(painter, layout.keys, at, Align2::RIGHT_CENTER, &name, font.clone(), t.dim);
                }
            }
        }
    }

    /// The waveform: a column a point of its peaks, or zoomed in far enough its samples
    /// joined by a line (a dot on each further in). Through the gain line, the fades and the
    /// item's gain inside the item; outside it the rest of the source faint, at its gain.
    pub(super) fn draw_wave_body(&self, painter: &Painter, layout: &EditorLayout, w: &WaveLayout, item: &Item, ink: Color32) {
        let Content::Audio { source, .. } = &item.content else { return };
        let (Some(audio), Some(peaks)) = (self.media.get(*source), self.peaks.get(source)) else { return };
        let rate = audio.rate as f64;
        let frames = audio.frames();
        let length = frames as f64 / rate;
        let item_gain = moody_dsp::db_to_gain(item.gain_db);
        let faint = ink.gamma_multiply(0.3);
        // The factor the sound at `t`, source second `s`, is drawn at.
        let level = |t: f64, s: f64| -> f32 {
            if t < item.start || t > item.end() {
                return item_gain;
            }
            let local = t - item.start;
            let mut g = item_gain * item.gain_line.gain_at(s);
            if local < item.fade_in.len {
                g *= crate::timeline::fades::curve(&item.fade_in, local / item.fade_in.len);
            }
            if item.len - local < item.fade_out.len {
                g *= crate::timeline::fades::curve(&item.fade_out, (item.len - local) / item.fade_out.len);
            }
            g
        };
        let inside = |t: f64| t >= item.start && t <= item.end();
        let notes = layout.notes;
        let merged = w.bands.len() == 1;
        let mut mesh = Mesh::default();
        for (band, r) in w.bands.iter().enumerate() {
            let (cy, half) = (r.center().y, r.height() * 0.5);
            let amp = (half - 1.0) * w.zoom;
            if layout.pps / rate < SAMPLES_FROM {
                let mut x = notes.left();
                while x < notes.right() {
                    let (t0, t1) = (layout.time_at(x), layout.time_at(x + 1.0));
                    let (a, b) = (source_of(item, t0), source_of(item, t1));
                    let (s0, s1) = (a.min(b), a.max(b));
                    if s1 > 0.0 && s0 < length {
                        let (lo, hi) = match merged {
                            true => peaks.range(audio.rate, &audio.channels, s0, s1),
                            false => peaks.range_channel(band, audio.rate, &audio.channels, s0, s1),
                        };
                        let g = level(t0, a) * amp;
                        let (top, bottom) = ((hi * g).clamp(0.5, half), (-lo * g).clamp(0.5, half));
                        let col = Rect::from_min_max(pos2(x, cy - top), pos2(x + 1.0, cy + bottom));
                        mesh.add_colored_rect(col, if inside(t0) { ink } else { faint });
                    }
                    x += 1.0;
                }
                continue;
            }
            // The samples in sight, joined.
            let (a, b) = (source_of(item, layout.time_at(notes.left())), source_of(item, layout.time_at(notes.right())));
            let first = ((a.min(b) * rate).floor() as i64 - 1).max(0) as usize;
            let last = (((a.max(b) * rate).ceil() as i64 + 1).max(0) as usize).min(frames.saturating_sub(1));
            let value = |n: usize| match merged {
                true => audio.channels.iter().map(|c| c[n]).sum::<f32>() / audio.channels.len() as f32,
                false => audio.channels[band][n],
            };
            let dots = layout.pps / rate >= DOTS_FROM;
            let mut prev: Option<(Pos2, bool)> = None;
            for n in first..=last.max(first) {
                if n >= frames {
                    break;
                }
                let s = n as f64 / rate;
                let t = time_of(item, s);
                let y = (cy - value(n) * amp * level(t, s)).clamp(r.top(), r.bottom());
                let here = pos2(layout.x_of(t), y);
                let colour = if inside(t) { ink } else { faint };
                if let Some((there, _)) = prev {
                    segment(&mut mesh, there, here, 0.6, colour);
                }
                if dots {
                    mesh.add_colored_rect(Rect::from_center_size(here, vec2(3.0, 3.0)), colour);
                }
                prev = Some((here, inside(t)));
            }
        }
        painter.add(Shape::mesh(mesh));
    }

    /// The item's transients (always shown here) and its warp markers, as in the timeline.
    fn draw_wave_marks(&self, painter: &Painter, layout: &EditorLayout, item: &Item) {
        let t = &self.theme;
        let notes = layout.notes;
        if let Some(times) = self.session.transients(item) {
            let xs: Vec<f32> = times.iter().map(|at| layout.x_of(*at)).filter(|x| notes.x_range().contains(*x)).collect();
            if !xs.is_empty() && notes.width() >= xs.len() as f32 * MIN_GAP {
                let ink = t.text.gamma_multiply(0.4);
                for x in xs {
                    let x = x.round() + 0.5;
                    painter.line_segment([pos2(x, notes.top()), pos2(x, notes.bottom())], Stroke::new(1.0, ink));
                    let notch = vec![pos2(x - 3.0, notes.top()), pos2(x + 3.0, notes.top()), pos2(x, notes.top() + 5.0)];
                    painter.add(Shape::convex_polygon(notch, ink, Stroke::NONE));
                }
            }
        }
        for at in Self::warp_markers(item) {
            let x = layout.x_of(at).round();
            if notes.x_range().contains(x) {
                painter.line_segment([pos2(x, notes.top()), pos2(x, notes.bottom())], Stroke::new(1.5, t.accent));
                painter.rect_filled(Rect::from_center_size(pos2(x, notes.bottom() - 4.0), vec2(7.0, 7.0)), 0.0, t.accent);
            }
        }
    }

    /// The gain line over the item, 10 points a dB, in the fader cap's colour, with its points.
    fn draw_gain_line_big(&self, painter: &Painter, layout: &EditorLayout, w: &WaveLayout, item: &Item) {
        let t = &self.theme;
        let notes = layout.notes;
        let (x0, x1) = (layout.x_of(item.start).max(notes.left()), layout.x_of(item.end()).min(notes.right()));
        if x1 <= x0 {
            return;
        }
        let y = |x: f32| layout.gain_y(item.gain_line.db_at(source_of(item, layout.time_at(x))));
        let mut mesh = Mesh::default();
        let (mut x, mut last) = (x0, pos2(x0, y(x0)));
        while x < x1 {
            x = (x + 2.0).min(x1);
            let next = pos2(x, y(x));
            segment(&mut mesh, last, next, 0.75, t.cap);
            last = next;
        }
        painter.add(Shape::mesh(mesh));
        // A selected point is larger and in the accent, as an automation point lit is,
        // ringed in the lane's colour so that it reads over the waveform.
        for (i, at) in &w.points {
            match w.selected.contains(i) {
                true => painter.circle(*at, SELECTED_R, t.accent, Stroke::new(1.5, t.lane)),
                false => painter.circle(*at, 3.5, t.cap, Stroke::new(1.0, t.lane)),
            };
        }
        if item.gain_line.is_empty() {
            let at = pos2(x0 + 6.0, layout.gain_y(0.0) - 3.0);
            text_in(painter, notes, at, Align2::LEFT_BOTTOM, "gain line · 0 dB", FontId::monospace(9.0), t.cap);
        }
    }
}

/// A line from `a` to `b`, `half` points either side, as a quad in `mesh`.
fn segment(mesh: &mut Mesh, a: Pos2, b: Pos2, half: f32, ink: Color32) {
    let along = (b - a).normalized();
    let across = vec2(-along.y, along.x) * half;
    let base = mesh.vertices.len() as u32;
    for p in [a - across, a + across, b + across, b - across] {
        mesh.colored_vertex(p, ink);
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}
