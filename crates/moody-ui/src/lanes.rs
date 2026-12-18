//! The Sections, Comments, Signature, Key and Tempo lanes between the ruler and the tracks (DESIGN §3, §9):
//! drawing, hit-testing and the gestures on them. Like every gesture, each ends up as an
//! action, and a drag is previewed through the session and is one undo step.

use crate::app::App;
use crate::context::Target;
use crate::field::{TextField, Typed};
use crate::gestures::{Kind as Gesture, ruler};
use crate::theme::tint;
use crate::timeline::RULER_H;
use eframe::egui::{self, Align2, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_model::{BPM_RANGE, Key, KeyChange, Scale, Section, SectionId, TempoMap};
use serde_json::json;

pub(crate) const LANE_H: f32 = 20.0;
/// The height the Tempo lane starts with: room for a step or a ramp to be seen, with a
/// label above the highest point.
pub(crate) const TEMPO_H: f32 = 44.0;
/// The tallest the Tempo lane is dragged to; the lowest is `LANE_H`.
pub(crate) const MAX_TEMPO_H: f32 = 240.0;
/// How far up from the foot of the Tempo lane's header its grip for the height reaches.
const GRIP: f32 = 4.0;
/// Room above the highest tempo point for its label, and below the lowest for its dot.
const SCALE_TOP: f32 = 14.0;
const SCALE_FOOT: f32 = 4.0;

/// How close to the end of a region a press resizes it, points.
const EDGE: f32 = 6.0;
/// Two presses this close in time, and nearly in place, are a double click. Seconds.
const DOUBLE_CLICK: f64 = 0.5;

/// The commands that show and hide the global lanes: one by its name, and all at once.
pub(crate) const TOGGLE_LANE: &str = "view.toggle_lane";
pub(crate) const TOGGLE_ALL: &str = "view.toggle_global_lanes";

/// One of the five global lanes above the tracks, which show and hide each on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalLane {
    Sections,
    /// The comments on a bar and on a stretch (`comments.rs`), under the sections they are in.
    Comments,
    Signature,
    Key,
    Tempo,
}

impl GlobalLane {
    /// Top to bottom.
    pub const ALL: [GlobalLane; 5] =
        [GlobalLane::Sections, GlobalLane::Comments, GlobalLane::Signature, GlobalLane::Key, GlobalLane::Tempo];

    /// As the view file and `view.toggle_lane` name it.
    pub fn name(self) -> &'static str {
        match self {
            GlobalLane::Sections => "sections",
            GlobalLane::Comments => "comments",
            GlobalLane::Signature => "signature",
            GlobalLane::Key => "key",
            GlobalLane::Tempo => "tempo",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            GlobalLane::Sections => "Sections",
            GlobalLane::Comments => "Comments",
            GlobalLane::Signature => "Signature",
            GlobalLane::Key => "Key",
            GlobalLane::Tempo => "Tempo",
        }
    }

    pub fn named(name: &str) -> Option<GlobalLane> {
        Self::ALL.into_iter().find(|lane| lane.name().eq_ignore_ascii_case(name.trim()))
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Which global lanes are shown: view state of the project, beside its hidden tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownLanes(u8);

impl Default for ShownLanes {
    /// Sections, Signature and Tempo; Key is hidden until it is wanted, and Comments until a
    /// comment is on a bar or a stretch.
    fn default() -> Self {
        ShownLanes(GlobalLane::Sections.bit() | GlobalLane::Signature.bit() | GlobalLane::Tempo.bit())
    }
}

impl ShownLanes {
    pub const NONE: ShownLanes = ShownLanes(0);

    pub fn has(self, lane: GlobalLane) -> bool {
        self.0 & lane.bit() != 0
    }

    pub(crate) fn toggle(&mut self, lane: GlobalLane) {
        self.0 ^= lane.bit();
    }

    /// The names of those shown, top to bottom, for the view file.
    pub(crate) fn names(self) -> Vec<&'static str> {
        GlobalLane::ALL.into_iter().filter(|lane| self.has(*lane)).map(GlobalLane::name).collect()
    }

    /// From the names of those shown; one that is not a lane is left out.
    pub(crate) fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> ShownLanes {
        ShownLanes(names.into_iter().filter_map(GlobalLane::named).fold(0, |bits, lane| bits | lane.bit()))
    }

    /// How many are hidden.
    pub fn hidden(self) -> usize {
        GlobalLane::ALL.len() - self.0.count_ones() as usize
    }
}

/// Whether `p` is in `lane`: never in one that is hidden, which has no height.
fn within(lane: Rect, p: Pos2) -> bool {
    lane.height() > 0.0 && lane.contains(p)
}

/// Something in the lanes that can be picked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    Section(SectionId),
    /// A tempo point, by its beat.
    Tempo(f64),
    /// A signature, by its bar.
    Signature(u32),
    /// A key change, by its bar.
    Key(u32),
}

/// The five lanes, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Sections,
    Comments,
    Signatures,
    Keys,
    Tempo,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    Body,
    Left,
    Right,
}

/// A section being dragged. `orig` is how it was when the press began.
struct Drag {
    zone: Zone,
    at: Pos2,
    orig: Section,
    moved: bool,
    /// ⌥ at the press: the body of a region drags a copy of its time.
    copy: bool,
    /// Where the time of a region dragged by its body lands when it is let go (D-6); None
    /// while that is its own place.
    to: Option<f64>,
}

impl Drag {
    /// Whether this drag moves the region's time with everything in it, rather than the
    /// section alone: the body of a region does, an edge or a marker does not.
    fn rearranges(&self) -> bool {
        self.zone == Zone::Body && !self.orig.is_marker()
    }
}

/// A signature being carried to another bar, or a copy of it with ⌥.
struct Carry {
    /// The bar it was at when the press began.
    bar: u32,
    copy: bool,
    at: Pos2,
    /// The tempo map of that moment, without the signature when it moves: the bars the
    /// pointer is over are counted in it, since those up to where the signature lands do
    /// not depend on it.
    rest: TempoMap,
    /// Where the signature began, in seconds.
    start: f64,
    moved: bool,
}

/// A key change being carried to another bar, or a copy of it with ⌥.
struct KeyCarry {
    change: KeyChange,
    copy: bool,
    at: Pos2,
    moved: bool,
}

/// A tempo point being dragged: sideways to another bar, up and down to another tempo.
struct TempoDrag {
    /// The bar it was at when the press began, and its tempo and ramp then.
    bar: u32,
    bpm: f64,
    /// The first point does not move in time.
    first: bool,
    at: Pos2,
    /// The tempo map of that moment without the point: the bars up to where the point
    /// lands do not depend on it, so the pointer is measured against these.
    rest: TempoMap,
    /// Where the point began, in seconds.
    start: f64,
    moved: bool,
}

/// How far a tempo point's value changes for a point of drag up or down, bpm.
const BPM_PER_POINT: f64 = 0.5;

/// A value being typed into its lane.
struct Edit {
    pick: Pick,
    text: TextField,
    /// Where the field stays while it is tapped on: a tempo's own place follows its
    /// value, and would move from under the finger.
    held: Option<Rect>,
}

/// The last press in a lane, to tell a double click.
struct Click {
    kind: Kind,
    pick: Option<Pick>,
    at: Pos2,
    time: f64,
    /// Where the playhead was before this press moved it.
    cursor: f64,
}

#[derive(Default)]
pub(crate) struct Lanes {
    /// Clicked last; Backspace and Delete remove it.
    picked: Option<Pick>,
    drag: Option<Drag>,
    carry: Option<Carry>,
    key_carry: Option<KeyCarry>,
    tempo_drag: Option<TempoDrag>,
    edit: Option<Edit>,
    last: Option<Click>,
    /// Where a press that is still a click, not yet a drag, puts the playhead on release.
    place: Option<f64>,
}

impl Lanes {
    pub(crate) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The beat of the tempo point a tap is for: the one whose value is being typed, or
    /// that is picked.
    pub(crate) fn tapped(&self) -> Option<f64> {
        match self.edit.as_ref().map(|e| e.pick).or(self.picked) {
            Some(Pick::Tempo(beat)) => Some(beat),
            _ => None,
        }
    }

    /// The field of a tempo that is being typed says what was tapped.
    pub(crate) fn show_tapped(&mut self, bpm: f64) {
        if let Some(edit) = self.edit.as_mut().filter(|e| matches!(e.pick, Pick::Tempo(_))) {
            edit.text = TextField::selected(bpm_text(bpm));
        }
    }

    /// Lets go of the click that would have placed the playhead on release.
    pub(crate) fn forget_click(&mut self) {
        self.place = None;
    }
}

/// Where a tempo point or a signature is drawn and picked.
struct Mark {
    pick: Pick,
    /// What a press picks it by.
    rect: Rect,
    /// Where its text is drawn, and where it is typed.
    label_rect: Rect,
    label: String,
    x: f32,
}

/// The lowest and highest tempo of the points, which the lane's height is drawn between.
fn tempo_extent(tempo: &TempoMap) -> (f64, f64) {
    tempo.points().iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.bpm), hi.max(p.bpm)))
}

fn flag_width(name: &str) -> f32 {
    8.0 + name.chars().count() as f32 * 5.6
}

fn mono_width(text: &str) -> f32 {
    text.chars().count() as f32 * 6.0
}

pub(crate) fn bpm_text(bpm: f64) -> String {
    if (bpm - bpm.round()).abs() < 0.05 { format!("{bpm:.0}") } else { format!("{bpm:.1}") }
}

fn hex(colour: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2])
}

impl App {
    /// The height of the lanes shown, together.
    pub(crate) fn global_h(&self) -> f32 {
        GlobalLane::ALL.into_iter().map(|lane| self.lane_h(lane)).sum()
    }

    /// How tall `lane` is: nothing while it is hidden.
    fn lane_h(&self, lane: GlobalLane) -> f32 {
        if !self.shown_lanes.has(lane) {
            return 0.0;
        }
        match lane {
            // A row, and one more for every level of regions that overlap.
            GlobalLane::Sections => moody_model::section_rows(&self.session.project().props.sections).1 as f32 * LANE_H,
            GlobalLane::Comments | GlobalLane::Signature | GlobalLane::Key => LANE_H,
            GlobalLane::Tempo => self.tempo_h,
        }
    }

    /// Where `lane` is, given where the track lanes are: under those above it that are
    /// shown. A hidden lane has no height, where the next one starts.
    pub(crate) fn lane_rect(&self, lanes: Rect, lane: GlobalLane) -> Rect {
        let above: f32 = GlobalLane::ALL.into_iter().take_while(|l| *l != lane).map(|l| self.lane_h(l)).sum();
        let top = lanes.top() - self.global_h() + above;
        Rect::from_min_max(pos2(lanes.left(), top), pos2(lanes.right(), top + self.lane_h(lane)))
    }

    /// Where the ruler is, above the lanes, given where the track lanes are.
    pub(crate) fn ruler_rect(&self, lanes: Rect) -> Rect {
        let top = lanes.top() - self.global_h();
        Rect::from_min_max(pos2(lanes.left(), top - RULER_H), pos2(lanes.right(), top))
    }

    pub(crate) fn sections_rect(&self, lanes: Rect) -> Rect {
        self.lane_rect(lanes, GlobalLane::Sections)
    }

    pub(crate) fn comments_rect(&self, lanes: Rect) -> Rect {
        self.lane_rect(lanes, GlobalLane::Comments)
    }

    pub(crate) fn signatures_rect(&self, lanes: Rect) -> Rect {
        self.lane_rect(lanes, GlobalLane::Signature)
    }

    pub(crate) fn keys_rect(&self, lanes: Rect) -> Rect {
        self.lane_rect(lanes, GlobalLane::Key)
    }

    pub(crate) fn tempo_rect(&self, lanes: Rect) -> Rect {
        self.lane_rect(lanes, GlobalLane::Tempo)
    }

    /// Which global lanes are shown.
    pub fn shown_lanes(&self) -> ShownLanes {
        self.shown_lanes
    }

    /// Shows or hides one lane. What was being typed into it is kept, and what was picked
    /// in it let go: a hidden lane takes no keys.
    pub(crate) fn toggle_lane(&mut self, lane: GlobalLane) {
        self.finish_lane_edit(true);
        self.lane.picked = None;
        self.shown_lanes.toggle(lane);
        self.lanes_before = None;
        let did = if self.shown_lanes.has(lane) { "Showed" } else { "Hid" };
        self.message = format!("{did} the {} lane", lane.title());
    }

    /// Picks a section, as a click on it does: the list of comments goes to one on it.
    pub(crate) fn pick_section(&mut self, id: SectionId) {
        self.lane.picked = Some(Pick::Section(id));
    }

    /// Shows `lane` when it is hidden: what is opened in it is then in sight.
    pub(crate) fn show_lane(&mut self, lane: GlobalLane) {
        if !self.shown_lanes.has(lane) {
            self.shown_lanes.toggle(lane);
            self.lanes_before = None;
        }
    }

    /// `⌃G`: hides every lane that is shown, or brings back those it hid (the default
    /// when it hid none).
    pub(crate) fn toggle_global_lanes(&mut self) {
        self.finish_lane_edit(true);
        self.lane.picked = None;
        if self.shown_lanes == ShownLanes::NONE {
            self.shown_lanes = self.lanes_before.take().unwrap_or_default();
            self.message = "Showed the global lanes".into();
        } else {
            self.lanes_before = Some(self.shown_lanes);
            self.shown_lanes = ShownLanes::NONE;
            self.message = "Hid the global lanes (⌃G brings them back)".into();
        }
    }

    /// `view.toggle_lane` with the lane by its name.
    pub(crate) fn toggle_lane_named(&mut self, name: &str) {
        match GlobalLane::named(name) {
            Some(lane) => self.toggle_lane(lane),
            None => self.message = format!("\"{name}\" is no lane: sections, comments, signature, key or tempo"),
        }
    }

    /// The heads of the lanes shown, left of them in the headers' column.
    pub(crate) fn lane_heads(&self, lanes: Rect) -> Vec<(GlobalLane, Rect)> {
        let head = |lane: Rect| {
            Rect::from_min_max(pos2(lanes.left() - self.header_w, lane.top()), pos2(lanes.left() - 1.0, lane.bottom()))
        };
        GlobalLane::ALL.into_iter().filter(|l| self.shown_lanes.has(*l)).map(|l| (l, head(self.lane_rect(lanes, l)))).collect()
    }

    /// The eye on the head of each lane shown, which hides it: drawn while the pointer is
    /// on that head. On a tall lane it is beside the name, at the top.
    pub(crate) fn lane_eyes(&self, lanes: Rect) -> Vec<(GlobalLane, Rect)> {
        let eye = |(lane, head): (GlobalLane, Rect)| {
            let y = if head.height() >= 2.0 * LANE_H { head.top() + LANE_H / 2.0 } else { head.center().y };
            (lane, Rect::from_center_size(pos2(head.right() - 14.0, y), vec2(20.0, 14.0)))
        };
        self.lane_heads(lanes).into_iter().map(eye).collect()
    }

    /// The corner above the headers, left of the ruler, while lanes are hidden: it says how
    /// many, and a click there lists them.
    pub(crate) fn hidden_lanes_rect(&self, lanes: Rect) -> Option<Rect> {
        let ruler = self.ruler_rect(lanes);
        let corner =
            Rect::from_min_max(pos2(lanes.left() - self.header_w, ruler.top()), pos2(lanes.left() - 1.0, ruler.bottom()));
        (self.shown_lanes.hidden() > 0).then_some(corner)
    }

    /// The Tempo lane's header at its lower edge, where its height is dragged from.
    /// Only the header: along the lane itself a press belongs to the points near the foot.
    pub(crate) fn tempo_grip_at(&self, lanes: Rect, p: Pos2) -> bool {
        let lane = self.tempo_rect(lanes);
        self.shown_lanes.has(GlobalLane::Tempo)
            && p.x < lanes.left()
            && p.x >= lanes.left() - self.header_w
            && p.y >= lane.bottom() - GRIP
            && p.y < lane.bottom()
    }

    /// A press on the Tempo lane's grip: a second one soon after puts the height back to
    /// the default; else it begins a drag.
    pub(crate) fn press_tempo_grip(&mut self, p: Pos2, now: f64) {
        self.press_on(ruler::TEMPO_GRIP);
        match self.tempo_grip_click.take() {
            Some(at) if now - at < DOUBLE_CLICK => {
                self.does(Gesture::Double);
                self.tempo_h = TEMPO_H
            }
            _ => {
                self.tempo_grip_click = Some(now);
                self.press = crate::timeline::Press::TempoGrip { at: p.y, base: self.tempo_h };
            }
        }
    }

    /// Follows a drag of the grip: the lane is as tall as the pointer has moved it.
    pub(crate) fn drag_tempo_grip(&mut self, p: Pos2) {
        let crate::timeline::Press::TempoGrip { at, base } = self.press else { return };
        if p.y == at {
            return;
        }
        self.does(Gesture::Drag);
        self.tempo_h = (base + p.y - at).clamp(LANE_H, MAX_TEMPO_H);
    }

    /// The name or value being typed into a lane, if any.
    pub fn lane_text(&self) -> Option<&str> {
        self.lane.edit.as_ref().map(|e| e.text.text())
    }

    /// The screen x of the time `t` in `lane`, as the timeline is scrolled and zoomed.
    pub(crate) fn x_of(&self, lane: Rect, t: f64) -> f32 {
        lane.left() + ((t - self.scroll_t) * self.pps) as f32
    }

    pub(crate) fn time_of(&self, lane: Rect, x: f32) -> f64 {
        self.scroll_t + (x - lane.left()) as f64 / self.pps
    }

    fn sections(&self) -> Vec<Section> {
        self.session.project().props.sections.clone()
    }

    /// The colour a section is drawn in: its own, or the next of the track palette.
    pub(crate) fn section_colour(&self, index: usize, section: &Section) -> [u8; 3] {
        self.theme.own_or_palette(section.colour, index)
    }

    /// Every section with the rectangle it is drawn in and picked by. A region is in its
    /// row (`section_rows`); a marker has its flag in the first row and its pole down all
    /// of them, so that it is seen and reached whatever lies under it.
    pub(crate) fn section_blocks(&self, lane: Rect) -> Vec<(Section, Rect)> {
        let sections = self.sections();
        let rows = moody_model::section_rows(&sections).0;
        let block = |(s, row): (Section, usize)| {
            let x0 = self.x_of(lane, s.start);
            let rect = if s.is_marker() {
                Rect::from_min_size(pos2(x0, lane.top() + 2.0), vec2(flag_width(&s.name), lane.height() - 4.0))
            } else {
                let top = lane.top() + row as f32 * LANE_H + 2.0;
                Rect::from_min_max(pos2(x0, top), pos2((self.x_of(lane, s.end()) - 1.0).max(x0 + 1.0), top + LANE_H - 4.0))
            };
            (s, rect)
        };
        sections.into_iter().zip(rows).map(block).collect()
    }

    /// The y at which a tempo of `bpm` is drawn in `lane`, between its lowest point at the
    /// foot and its highest at the top, or in the middle when the points are all alike.
    fn tempo_y(lane: Rect, bpm: f64, (lo, hi): (f64, f64)) -> f32 {
        let (top, foot) = (lane.top() + SCALE_TOP.min(lane.height() - SCALE_FOOT), lane.bottom() - SCALE_FOOT);
        match hi > lo {
            true => foot - ((bpm - lo) / (hi - lo)) as f32 * (foot - top),
            false => (top + foot) / 2.0,
        }
    }

    /// Where the Tempo lane draws a tempo of `bpm`, as it was drawn last frame.
    pub fn tempo_dot_y(&self, bpm: f64) -> f32 {
        Self::tempo_y(self.tempo_rect(self.lanes), bpm, tempo_extent(&self.tempo()))
    }

    fn tempo_marks(&self, lane: Rect) -> Vec<Mark> {
        let tempo = self.tempo();
        let extent = tempo_extent(&tempo);
        let point = |p: &moody_model::TempoPoint| {
            let (x, y) = (self.x_of(lane, tempo.secs_at(p.beat)), Self::tempo_y(lane, p.bpm, extent));
            let label = bpm_text(p.bpm);
            // The label sits above the line the point starts, to the right of its dot.
            let label_rect = Rect::from_min_size(pos2(x + 3.0, y - 13.0), vec2(mono_width(&label) + 6.0, 12.0));
            let rect = label_rect.union(Rect::from_center_size(pos2(x, y), vec2(10.0, 10.0)));
            Mark { pick: Pick::Tempo(p.beat), rect, label_rect, label, x }
        };
        tempo.points().iter().map(point).collect()
    }

    fn signature_marks(&self, lane: Rect) -> Vec<Mark> {
        let tempo = self.tempo();
        let mark = |s: &moody_model::Signature| {
            let x = self.x_of(lane, tempo.bar_start_secs(s.bar));
            let label = format!("{}/{}", s.beats_per_bar, s.beat_unit);
            let size = vec2(mono_width(&label) + 6.0, lane.height() - 2.0);
            let rect = Rect::from_min_size(pos2(x + 1.0, lane.top() + 1.0), size);
            Mark { pick: Pick::Signature(s.bar), rect, label_rect: rect, label, x }
        };
        tempo.signatures().iter().map(mark).collect()
    }

    /// The key changes, by bar.
    pub(crate) fn key_changes(&self) -> Vec<KeyChange> {
        self.session.project().props.keys.clone()
    }

    fn key_marks(&self, lane: Rect) -> Vec<Mark> {
        let tempo = self.tempo();
        let mark = |c: &KeyChange| {
            let x = self.x_of(lane, tempo.bar_start_secs(c.bar));
            let label = c.key.name();
            let size = vec2(flag_width(&label) + 4.0, lane.height() - 2.0);
            let rect = Rect::from_min_size(pos2(x + 1.0, lane.top() + 1.0), size);
            Mark { pick: Pick::Key(c.bar), rect, label_rect: rect, label, x }
        };
        self.key_changes().iter().map(mark).collect()
    }

    fn key_at(&self, lane: Rect, p: Pos2) -> Option<Pick> {
        self.key_marks(lane).iter().rev().find(|m| m.rect.contains(p)).map(|m| m.pick)
    }

    fn section_at(&self, lane: Rect, p: Pos2) -> Option<(Pick, Zone)> {
        let blocks = self.section_blocks(lane);
        // A marker is picked by its flag and its pole only, and before any section under
        // it: one inside a section can be reached, and the rest of the section still can.
        let marker = |(s, r): &&(Section, Rect)| {
            let flag = Rect::from_min_size(pos2(r.left(), r.top()), vec2(r.width(), 12.0));
            let pole = Rect::from_min_max(pos2(r.left() - 3.0, r.top()), pos2(r.left() + 4.0, r.bottom()));
            s.is_marker() && [flag, pole].iter().any(|hit| hit.expand2(vec2(0.0, 2.0)).contains(p))
        };
        if let Some((section, _)) = blocks.iter().rev().find(marker) {
            return Some((Pick::Section(section.id), Zone::Body));
        }
        let (section, rect) = blocks.iter().rev().find(|(s, r)| !s.is_marker() && r.expand2(vec2(0.0, 2.0)).contains(p))?;
        let zone = match () {
            _ if rect.width() < 14.0 => Zone::Body,
            _ if p.x - rect.left() < EDGE => Zone::Left,
            _ if rect.right() - p.x < EDGE => Zone::Right,
            _ => Zone::Body,
        };
        Some((Pick::Section(section.id), zone))
    }

    fn tempo_at(&self, lane: Rect, p: Pos2) -> Option<Pick> {
        self.tempo_marks(lane).iter().rev().find(|m| m.rect.contains(p)).map(|m| m.pick)
    }

    fn signature_at(&self, lane: Rect, p: Pos2) -> Option<Pick> {
        self.signature_marks(lane).iter().rev().find(|m| m.rect.contains(p)).map(|m| m.pick)
    }

    /// Where the value of `pick` is typed: its own place, made wide enough to type in.
    fn edit_rect(&self, lanes: Rect, pick: Pick) -> Option<Rect> {
        if let Some(held) = self.lane.edit.as_ref().filter(|e| e.pick == pick).and_then(|e| e.held) {
            return Some(held);
        }
        let (rect, least) = match pick {
            Pick::Section(id) => {
                (self.section_blocks(self.sections_rect(lanes)).into_iter().find(|(s, _)| s.id == id).map(|(_, r)| r)?, 110.0)
            }
            Pick::Signature(bar) => {
                let lane = self.signatures_rect(lanes);
                let rect = match self.signature_marks(lane).into_iter().find(|m| m.pick == pick) {
                    Some(mark) => mark.rect,
                    // Not there yet: the field opens where the signature would start.
                    None => {
                        let x = self.x_of(lane, self.tempo().bar_start_secs(bar));
                        Rect::from_min_size(pos2(x + 1.0, lane.top() + 1.0), vec2(0.0, lane.height() - 2.0))
                    }
                };
                (rect, 56.0)
            }
            Pick::Key(bar) => {
                let lane = self.keys_rect(lanes);
                let rect = match self.key_marks(lane).into_iter().find(|m| m.pick == pick) {
                    Some(mark) => mark.rect,
                    None => {
                        let x = self.x_of(lane, self.tempo().bar_start_secs(bar));
                        Rect::from_min_size(pos2(x + 1.0, lane.top() + 1.0), vec2(0.0, lane.height() - 2.0))
                    }
                };
                (rect, 130.0)
            }
            Pick::Tempo(_) => {
                let mark = self.tempo_marks(self.tempo_rect(lanes)).into_iter().find(|m| m.pick == pick)?;
                (mark.label_rect.expand2(vec2(0.0, 1.0)), 56.0)
            }
        };
        // A marker's rect is as tall as its pole; its name is typed in a row.
        let height = if matches!(pick, Pick::Section(_)) { rect.height().min(LANE_H - 4.0) } else { rect.height() };
        Some(Rect::from_min_size(rect.min, vec2(rect.width().max(least), height)))
    }

    /// The text a pick starts out with when it is edited.
    fn edit_text(&self, pick: Pick) -> Option<String> {
        let tempo = self.tempo();
        match pick {
            Pick::Section(id) => self.sections().into_iter().find(|s| s.id == id).map(|s| s.name),
            Pick::Tempo(beat) => tempo.points().iter().find(|p| p.beat == beat).map(|p| bpm_text(p.bpm)),
            // The signature in force, which is the bar's own when it has one.
            Pick::Signature(bar) => {
                let s = tempo.signature_at_bar(bar);
                Some(format!("{}/{}", s.beats_per_bar, s.beat_unit))
            }
            // The key in force; where there is none yet, one to start from.
            Pick::Key(bar) => {
                Some(moody_model::key_at_bar(&self.key_changes(), bar).map_or("C Major".to_string(), |c| c.key.name()))
            }
        }
    }

    /// Presses, drags and releases in the three lanes. `over` is the pointer when it is in
    /// the timeline.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lanes_pointer(
        &mut self,
        ctx: &egui::Context,
        lanes: Rect,
        over: Option<Pos2>,
        pressed: bool,
        down: bool,
        released: bool,
        snap: bool,
        alt: bool,
        now: f64,
    ) {
        let (sections, signatures, tempo) = (self.sections_rect(lanes), self.signatures_rect(lanes), self.tempo_rect(lanes));
        let (keys, comments) = (self.keys_rect(lanes), self.comments_rect(lanes));
        let inside =
            |p: Pos2| within(sections, p) || within(comments, p) || within(signatures, p) || within(keys, p) || within(tempo, p);
        let kind_at = |p: Pos2| match () {
            _ if within(sections, p) => Kind::Sections,
            _ if within(comments, p) => Kind::Comments,
            _ if within(signatures, p) => Kind::Signatures,
            _ if within(keys, p) => Kind::Keys,
            _ => Kind::Tempo,
        };
        if pressed {
            let typing = self.lane.edit.as_ref().and_then(|e| self.edit_rect(lanes, e.pick));
            match (over, typing) {
                // A press in the text belongs to the text; in a tempo's it is a tap, and the
                // text follows the taps' pace.
                (Some(p), Some(field)) if field.contains(p) => {
                    let tempo = self.lane.edit.as_ref().is_some_and(|e| matches!(e.pick, Pick::Tempo(_)));
                    self.press_on(if tempo { ruler::TEMPO_FIELD } else { ruler::LANE_FIELD });
                    if let Some(edit) = self.lane.edit.as_mut().filter(|_| tempo) {
                        edit.held = Some(field);
                        self.does(Gesture::Click);
                        self.tap_tempo(now);
                    }
                }
                _ => {
                    self.finish_lane_edit(true);
                    match over.filter(|p| inside(*p)) {
                        Some(p) => self.press_lane(lanes, p, kind_at(p), snap, alt, now),
                        None => {
                            self.lane.picked = None;
                            // The labels left of the ruler and the lanes: no zone of the timeline's takes a press there.
                            // Nor on their right edge, which sets the headers' width.
                            let grip = |p: Pos2| self.tempo_grip_at(lanes, p) || self.edge_at(lanes, p);
                            let labels = |p: &Pos2| p.x < lanes.left() && p.y < lanes.top() && !grip(*p);
                            if let Some(p) = over.filter(labels) {
                                self.press_labels(lanes, p);
                            }
                        }
                    }
                }
            }
        }
        if let (true, Some(p)) = (down, over) {
            self.drag_section(lanes, p, snap);
            self.carry_signature(p);
            self.carry_key(lanes, p);
            self.drag_tempo(p);
        }
        if released {
            // A single click places the playhead; a drag of a section does not.
            let dragged = self.lane.drag.as_ref().is_some_and(|d| d.moved)
                || self.lane.carry.as_ref().is_some_and(|c| c.moved)
                || self.lane.key_carry.as_ref().is_some_and(|c| c.moved)
                || self.lane.tempo_drag.as_ref().is_some_and(|d| d.moved);
            // A press let go that was no drag is a click: it picked at the press, and on a
            // section that is all it did.
            let (held, _) = self.lane_held();
            let place = self.lane.place.take().filter(|_| !dragged);
            if !dragged && (held || place.is_some()) {
                self.does(Gesture::Click);
            }
            if let Some(at) = place {
                self.act("cursor.set", json!({ "seconds": at }));
            }
            // A region dragged by its body goes, with its time, where the indicator says.
            if let Some(drag) = self.lane.drag.take().filter(|d| d.moved && d.rearranges())
                && let Some(to) = drag.to
            {
                self.act("section.move_to", json!({ "id": drag.orig.id.to_string(), "to": to, "copy": drag.copy }));
                self.lane.picked = Some(Pick::Section(drag.orig.id));
            }
            self.lane.drag = None;
            self.lane.carry = None;
            self.lane.key_carry = None;
            self.lane.tempo_drag = None;
        }
        let icon = match (&self.lane.drag, over) {
            _ if self.lane.carry.is_some() || self.lane.key_carry.is_some() || self.lane.tempo_drag.is_some() => Some(Zone::Body),
            (Some(drag), _) => Some(drag.zone),
            (None, Some(p)) if within(sections, p) => self.section_at(sections, p).map(|(_, zone)| zone),
            _ => None,
        };
        ctx.set_cursor_icon(match icon {
            Some(Zone::Left | Zone::Right) => CursorIcon::ResizeHorizontal,
            Some(Zone::Body) => CursorIcon::Grab,
            None => return,
        });
    }

    /// What a right click at `p` in the Sections, Signature or Tempo lane is on: a click
    /// would pick it, so it is picked and Delete works on it. On nothing, the playhead goes
    /// there.
    pub(crate) fn lane_target(&mut self, lanes: Rect, p: Pos2, snap: bool) -> Option<Target> {
        let (sections, signatures, tempo) = (self.sections_rect(lanes), self.signatures_rect(lanes), self.tempo_rect(lanes));
        let (keys, comments) = (self.keys_rect(lanes), self.comments_rect(lanes));
        let found = match () {
            _ if within(sections, p) => self.section_at(sections, p).map(|(pick, _)| pick),
            _ if within(comments, p) => None,
            _ if within(signatures, p) => self.signature_at(signatures, p),
            _ if within(keys, p) => self.key_at(keys, p),
            _ if within(tempo, p) => self.tempo_at(tempo, p),
            _ => return None,
        };
        self.lane.picked = found;
        let map = self.tempo();
        Some(match found {
            Some(Pick::Section(id)) if self.sections().iter().any(|s| s.id == id && s.is_marker()) => Target::Marker(id),
            Some(Pick::Section(id)) => Target::Section(id),
            Some(Pick::Tempo(beat)) => Target::Tempo(map.bar_at(beat).0 + 1),
            Some(Pick::Signature(bar)) => Target::Signature(bar + 1),
            Some(Pick::Key(bar)) => Target::Key(bar + 1),
            None => {
                let at = self.place_near(self.time_of(lanes, p.x), snap, &self.snap_points(false, false));
                self.act("cursor.set", json!({ "seconds": at }));
                match () {
                    _ if within(sections, p) => Target::SectionsLane,
                    _ if within(comments, p) => Target::CommentsLane,
                    _ if within(signatures, p) => Target::SignatureLane,
                    _ if within(keys, p) => Target::KeyLane,
                    _ => Target::TempoLane,
                }
            }
        })
    }

    /// A press on the labels left of the ruler and the lanes: the eye of a lane's head
    /// hides it, the corner that says how many are hidden lists them; the rest only reads.
    fn press_labels(&mut self, lanes: Rect, p: Pos2) {
        if let Some((lane, _)) = self.lane_eyes(lanes).into_iter().find(|(_, eye)| eye.contains(p)) {
            self.did(ruler::LANE_EYE, Gesture::Click);
            self.toggle_lane(lane);
        } else if let Some(corner) = self.hidden_lanes_rect(lanes).filter(|r| r.contains(p)) {
            self.did(ruler::HIDDEN_LANES, Gesture::Click);
            self.open_context_on(pos2(corner.left() + 4.0, corner.bottom() + 2.0), Target::GlobalLanes);
        } else {
            self.press_on(ruler::LABELS);
        }
    }

    fn press_lane(&mut self, lanes: Rect, p: Pos2, kind: Kind, snap: bool, alt: bool, now: f64) {
        // A comment's pin, in the Comments lane or at a section's end, opens its conversation.
        if self.press_lane_pin(lanes, p) {
            (self.lane.place, self.lane.last, self.lane.picked) = (None, None, None);
            return;
        }
        let found = match kind {
            Kind::Sections => self.section_at(self.sections_rect(lanes), p),
            Kind::Comments => None,
            Kind::Signatures => self.signature_at(self.signatures_rect(lanes), p).map(|pick| (pick, Zone::Body)),
            Kind::Keys => self.key_at(self.keys_rect(lanes), p).map(|pick| (pick, Zone::Body)),
            Kind::Tempo => self.tempo_at(self.tempo_rect(lanes), p).map(|pick| (pick, Zone::Body)),
        };
        let marker = |id: SectionId| self.sections().iter().any(|s| s.id == id && s.is_marker());
        self.press_on(match (kind, found) {
            (_, Some((Pick::Section(id), _))) if marker(id) => ruler::MARKER,
            (_, Some((Pick::Section(_), Zone::Body))) => ruler::SECTION,
            (_, Some((Pick::Section(_), _))) => ruler::SECTION_EDGE,
            (_, Some((Pick::Signature(_), _))) => ruler::SIGNATURE,
            (_, Some((Pick::Key(_), _))) => ruler::KEY,
            (_, Some((Pick::Tempo(_), _))) => ruler::TEMPO_POINT,
            (Kind::Sections, None) => ruler::SECTIONS_EMPTY,
            (Kind::Comments, None) => ruler::COMMENTS_EMPTY,
            (Kind::Signatures, None) => ruler::SIGNATURES_EMPTY,
            (Kind::Keys, None) => ruler::KEYS_EMPTY,
            (Kind::Tempo, None) => ruler::TEMPO_EMPTY,
        });
        // ⌥-click on a tempo point takes it round: step, ramp per second, ramp per beat.
        if let (true, Kind::Tempo) = (alt, kind) {
            let tempo = self.tempo();
            if let Some((Pick::Tempo(beat), _)) = found
                && let Some(point) = tempo.points().iter().find(|point| point.beat == beat)
            {
                let (ramp, per_second) = match (point.ramp, point.per_second) {
                    (false, _) => (true, true),
                    (true, true) => (true, false),
                    (true, false) => (false, false),
                };
                let at_bar = tempo.bar_at(beat).0 + 1;
                let args = json!({ "bpm": point.bpm, "at_bar": at_bar, "ramp": ramp, "per_second": per_second });
                self.does(Gesture::Click);
                self.act("tempo.set", args);
                self.lane.picked = Some(Pick::Tempo(beat));
                self.lane.place = None;
                self.lane.last = None;
                return;
            }
        }
        // `⌥`, the pencil: a click on empty tempo space adds a point there, at the tempo the
        // pointer is at, and moves nothing else.
        if alt && kind == Kind::Tempo && found.is_none() {
            self.does(Gesture::Click);
            self.draw_tempo(lanes, p);
            self.lane.place = None;
            self.lane.last = None;
            return;
        }
        let pick = found.map(|(pick, _)| pick);
        let region = matches!(pick, Some(Pick::Section(id)) if self.sections().iter().any(|s| s.id == id && !s.is_marker()));
        let double = self.lane.last.as_ref().is_some_and(|last| {
            last.kind == kind && last.pick == pick && (last.at - p).length() < 6.0 && now - last.time < DOUBLE_CLICK
        });
        // A double click is not a click on the ruler of its own: the playhead goes back to
        // where the first press of the pair found it.
        let before = self.lane.last.as_ref().filter(|_| double).map(|last| last.cursor);
        self.lane.last = (!double).then_some(Click { kind, pick, at: p, time: now, cursor: self.cursor() });
        self.lane.place = None;
        match before {
            Some(cursor) => self.act("cursor.set", json!({ "seconds": cursor })),
            // A click on a region picks it and leaves the playhead where it is.
            None if region => {}
            None => {
                let at = self.place_near(self.time_of(lanes, p.x), snap, &self.snap_points(false, false));
                self.lane.place = Some(at);
            }
        }
        self.lane.picked = pick;
        // The second press of two does something everywhere but on the first of a pair.
        if double {
            self.does(Gesture::Double);
        }
        match (found, double) {
            // A double click on a region sets the range to it; with ⌥ it names it.
            (Some((Pick::Section(id), _)), true) if region && !alt => {
                self.act("range.from_section", json!({ "id": id.to_string() }));
            }
            (Some((pick, _)), true) => {
                if let Some(text) = self.edit_text(pick) {
                    self.lane.edit = Some(Edit { pick, text: TextField::selected(text), held: None });
                }
            }
            (Some((Pick::Section(id), zone)), false) => {
                let orig = self.sections().into_iter().find(|s| s.id == id);
                self.lane.drag = orig.map(|orig| Drag { zone, at: p, orig, moved: false, copy: alt, to: None });
            }
            // A signature is carried along the bars, and with ⌥ a copy of it is. The first
            // one stays, so it can only be copied.
            (Some((Pick::Signature(bar), _)), false) => {
                let (tempo, mut rest) = (self.tempo(), self.tempo());
                if alt || rest.remove_signature(bar).is_ok() {
                    let start = tempo.bar_start_secs(bar);
                    self.lane.carry = Some(Carry { bar, copy: alt, at: p, rest, start, moved: false });
                }
            }
            // A key change is carried along the bars, and with ⌥ a copy of it is.
            (Some((Pick::Key(bar), _)), false) => {
                let change = self.key_changes().into_iter().find(|c| c.bar == bar);
                self.lane.key_carry = change.map(|change| KeyCarry { change, copy: alt, at: p, moved: false });
            }
            // A tempo point is carried to another bar, and its value changed by moving up or down.
            (Some((Pick::Tempo(beat), _)), false) => {
                let tempo = self.tempo();
                if let Some(point) = tempo.points().iter().find(|point| point.beat == beat) {
                    let mut rest = tempo.clone();
                    let first = beat == 0.0;
                    if first || rest.remove_point(beat).is_ok() {
                        let (bar, start) = (tempo.bar_at(beat).0, tempo.secs_at(beat));
                        self.lane.tempo_drag = Some(TempoDrag { bar, bpm: point.bpm, first, at: p, rest, start, moved: false });
                    }
                }
            }
            // A double click on nothing adds one: its value is typed in a field there.
            (None, true) if kind == Kind::Signatures || kind == Kind::Keys => {
                let tempo = self.tempo();
                let bar = tempo.bar_at(tempo.beat_at(self.time_of(lanes, p.x).max(0.0))).0;
                let pick = if kind == Kind::Keys { Pick::Key(bar) } else { Pick::Signature(bar) };
                self.lane.edit = self.edit_text(pick).map(|text| Edit { pick, text: TextField::selected(text), held: None });
            }
            (None, true) if kind == Kind::Comments => {
                // On the range when the place is in it, else on that place, snapped.
                let at = self.place_near(self.time_of(lanes, p.x), snap, &self.snap_points(false, false));
                self.new_comment(&json!({ "on": "here", "seconds": at }));
            }
            (None, true) => self.add_at(lanes, p, kind),
            (None, false) => {}
        }
    }

    /// A new section or tempo point at the bar under `p`.
    fn add_at(&mut self, lanes: Rect, p: Pos2, kind: Kind) {
        let tempo = self.tempo();
        let at = self.time_of(lanes, p.x).max(0.0);
        let bar = tempo.bar_at(tempo.beat_at(at)).0;
        if kind == Kind::Sections {
            let before: Vec<SectionId> = self.sections().iter().map(|s| s.id).collect();
            let regions = self.sections().iter().filter(|s| !s.is_marker()).count();
            let colour = hex(self.theme.palette(regions));
            self.act("section.add", json!({ "at_bar": bar + 1, "colour": colour }));
            let added = self.sections().into_iter().find(|s| !before.contains(&s.id));
            self.lane.picked = added.map(|s| Pick::Section(s.id));
        } else {
            let beat = tempo.beat_of_bar(bar);
            let bpm = (tempo.bpm_at(beat) * 10.0).round() / 10.0;
            self.act("tempo.set", json!({ "bpm": bpm, "at_bar": bar + 1 }));
            self.lane.picked = Some(Pick::Tempo(beat));
        }
    }

    /// Turns the drag so far into the action it stands for, and previews that. The body of
    /// a region is not previewed: where its time will land is shown (`draw_section_drop`)
    /// and it goes there when it is let go.
    fn drag_section(&mut self, lanes: Rect, p: Pos2, snap: bool) {
        let Some(drag) = &mut self.lane.drag else { return };
        // A drag the user cancelled has taken its preview back; it does not start again.
        if drag.moved && !drag.rearranges() && !self.session.previewing() {
            self.lane.drag = None;
            return;
        }
        if !drag.moved && (p - drag.at).length() < 3.0 {
            return;
        }
        drag.moved = true;
        self.does(Gesture::Drag);
        let Some(drag) = &mut self.lane.drag else { return };
        if drag.rearranges() {
            let orig = drag.orig.clone();
            let to = self.section_drop_at(lanes, &orig, p, snap);
            if let Some(drag) = &mut self.lane.drag {
                drag.to = to;
            }
            return;
        }
        let (zone, orig, dt) = (drag.zone, drag.orig.clone(), (p.x - drag.at.x) as f64 / self.pps);
        let id = orig.id.to_string();
        // What the edges are drawn to: those of items and of the other sections.
        let mut points = self.snap_points(false, true);
        for s in self.sections().iter().filter(|s| s.id != orig.id) {
            points.extend([s.start, s.end()]);
        }
        match zone {
            Zone::Body => {
                let raw = orig.start + dt;
                let pulls = [raw, raw + orig.len].map(|edge| self.magnet(edge, &points).map(|point| point - edge));
                let pull = pulls.into_iter().flatten().min_by(|a, b| a.abs().total_cmp(&b.abs())).filter(|_| snap);
                let start = pull.map_or_else(|| self.place(raw, snap), |pull| (raw + pull).max(0.0));
                self.preview("section.move", json!({ "id": id, "start": start }));
            }
            Zone::Left => {
                let start = self.place_near(orig.start + dt, snap, &points);
                self.preview("section.resize", json!({ "id": id, "start": start, "len": orig.end() - start }));
            }
            Zone::Right => {
                let end = self.place_near(orig.end() + dt, snap, &points);
                self.preview("section.resize", json!({ "id": id, "start": orig.start, "len": end - orig.start }));
            }
        }
    }

    /// Where the time of `orig`, dragged by its body to `p`, would go: the edge of a region
    /// nearest the pointer when it is over another region or close to an edge, else the
    /// time under it, snapped. None in its own stretch, where it stays.
    fn section_drop_at(&self, lanes: Rect, orig: &Section, p: Pos2, snap: bool) -> Option<f64> {
        let regions: Vec<Section> = self.sections().into_iter().filter(|s| !s.is_marker()).collect();
        let t = self.time_of(lanes, p.x).max(0.0);
        let edges = regions.iter().flat_map(|s| [s.start, s.end()]);
        let nearest = edges.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
        // A region that holds this one is not another to land beside: inside it the time
        // goes where the pointer is.
        let holds = |s: &Section| s.start <= orig.start + 1e-9 && s.end() >= orig.end() - 1e-9;
        let over_other = regions.iter().any(|s| s.id != orig.id && !holds(s) && t > s.start && t < s.end());
        let to = match nearest {
            Some(edge) if over_other || (self.x_of(lanes, edge) - p.x).abs() <= 16.0 => edge,
            _ => self.place(t, snap),
        };
        (to < orig.start - 1e-9 || to > orig.end() + 1e-9).then_some(to)
    }

    /// Where a region being dragged by its body will land, seconds, while the drag shows it.
    pub fn section_drop(&self) -> Option<f64> {
        self.lane.drag.as_ref().filter(|d| d.moved && d.rearranges()).and_then(|d| d.to)
    }

    /// Whether a section, signature, key change or tempo point is held, and whether it has
    /// been dragged.
    pub(crate) fn lane_held(&self) -> (bool, bool) {
        let l = &self.lane;
        let held = [
            l.drag.as_ref().map(|d| d.moved),
            l.carry.as_ref().map(|c| c.moved),
            l.key_carry.as_ref().map(|c| c.moved),
            l.tempo_drag.as_ref().map(|d| d.moved),
        ];
        (held.iter().any(Option::is_some), held.contains(&Some(true)))
    }

    /// Puts where a lane drag was pressed at `x` of where it was: the view moved under it.
    pub(crate) fn remap_lane_drags(&mut self, x: impl Fn(f32) -> f32) {
        let l = &mut self.lane;
        let ats = [
            l.drag.as_mut().map(|d| &mut d.at),
            l.carry.as_mut().map(|c| &mut c.at),
            l.key_carry.as_mut().map(|c| &mut c.at),
            l.tempo_drag.as_mut().map(|d| &mut d.at),
        ];
        for at in ats.into_iter().flatten() {
            at.x = x(at.x);
        }
    }

    /// Escape: a region being dragged by its body stays where it is. Whether one was.
    pub(crate) fn cancel_section_drag(&mut self) -> bool {
        let dragging = self.lane.drag.as_ref().is_some_and(|d| d.moved && d.rearranges());
        if dragging {
            self.lane.drag = None;
            self.lane.place = None;
        }
        dragging
    }

    /// The line where a region dragged by its body will land, down through the Sections
    /// lane and the tracks, with its name beside it in the Sections lane (and a + for a copy).
    fn draw_section_drop(&self, painter: &Painter, lanes: Rect) {
        let Some(drag) = self.lane.drag.as_ref().filter(|d| d.moved && d.rearranges()) else { return };
        let Some(to) = drag.to else { return };
        let (theme, sections) = (&self.theme, self.sections_rect(lanes));
        // At the very start of the song the line stays inside the lanes, to be seen.
        let x = self.x_of(lanes, to).round().max(lanes.left() + 1.0);
        let clip = painter.with_clip_rect(Rect::from_min_max(sections.min, lanes.max));
        clip.line_segment([pos2(x, sections.top()), pos2(x, lanes.bottom())], Stroke::new(2.0, theme.accent));
        let name = if drag.copy { format!("+ {}", drag.orig.name) } else { drag.orig.name.clone() };
        // Left of the line where there is room, so that the name of the section it lands
        // before stays in sight.
        let size = vec2(flag_width(&name) + 6.0, LANE_H - 6.0);
        let left = x - 3.0 - size.x;
        let tag = Rect::from_min_size(pos2(if left >= lanes.left() { left } else { x + 3.0 }, sections.top() + 3.0), size);
        let tags = painter.with_clip_rect(sections);
        tags.rect_filled(tag, 3.0, theme.accent);
        tags.text(pos2(tag.left() + 5.0, tag.center().y), Align2::LEFT_CENTER, name, FontId::proportional(10.0), theme.bg);
    }

    /// Previews the carried signature at the bar line nearest the pointer that has no
    /// signature of its own.
    fn carry_signature(&mut self, p: Pos2) {
        let Some(carry) = &mut self.lane.carry else { return };
        // A carry the user cancelled has taken its preview back; it does not start again.
        if carry.moved && !self.session.previewing() {
            self.lane.carry = None;
            return;
        }
        if !carry.moved && (p - carry.at).length() < 3.0 {
            return;
        }
        carry.moved = true;
        self.does(Gesture::Drag);
        let Some(carry) = &mut self.lane.carry else { return };
        let wanted = carry.rest.bar_at_secs((carry.start + (p.x - carry.at.x) as f64 / self.pps).max(0.0));
        let taken: Vec<u32> = carry.rest.signatures().iter().map(|s| s.bar).collect();
        // No further away than there are signatures to step over.
        let (near, reach) = (wanted.round() as u32, taken.len() as u32 + 1);
        let free = (near.saturating_sub(reach)..=near.saturating_add(reach)).filter(|bar| !taken.contains(bar));
        let Some(to) = free.min_by(|a, b| (*a as f64 - wanted).abs().total_cmp(&(*b as f64 - wanted).abs())) else { return };
        let (from, copied) = (carry.bar, carry.copy.then(|| carry.rest.signature_at_bar(carry.bar)));
        match copied {
            Some(s) => self.preview(
                "tempo.set_signature",
                json!({ "beats_per_bar": s.beats_per_bar, "beat_unit": s.beat_unit, "at_bar": to + 1 }),
            ),
            None => self.preview("tempo.move_signature", json!({ "from_bar": from + 1, "to_bar": to + 1 })),
        }
        self.lane.picked = Some(Pick::Signature(to));
    }

    /// Previews the carried key change at the bar line nearest the pointer that has no
    /// change of its own.
    fn carry_key(&mut self, lanes: Rect, p: Pos2) {
        let Some(carry) = &mut self.lane.key_carry else { return };
        // A carry the user cancelled has taken its preview back; it does not start again.
        if carry.moved && !self.session.previewing() {
            self.lane.key_carry = None;
            return;
        }
        if !carry.moved && (p - carry.at).length() < 3.0 {
            return;
        }
        carry.moved = true;
        let (change, copy, at) = (carry.change, carry.copy, carry.at);
        self.does(Gesture::Drag);
        let tempo = self.tempo();
        let start = tempo.bar_start_secs(change.bar);
        let wanted = tempo.bar_at_secs((start + (p.x - at.x) as f64 / self.pps).max(0.0));
        let _ = lanes;
        // As they were at the press: a preview is undone before the next is made.
        let rest = self.rest.as_ref().filter(|_| self.session.previewing()).unwrap_or(self.session.project());
        let taken: Vec<u32> = rest.props.keys.iter().map(|k| k.bar).filter(|b| copy || *b != change.bar).collect();
        let (near, reach) = (wanted.round() as u32, taken.len() as u32 + 1);
        let free = (near.saturating_sub(reach)..=near.saturating_add(reach)).filter(|bar| !taken.contains(bar));
        let Some(to) = free.min_by(|a, b| (*a as f64 - wanted).abs().total_cmp(&(*b as f64 - wanted).abs())) else { return };
        match copy {
            true => self.preview(
                "key.set",
                json!({ "root": Key::root_name(change.key.root), "scale": change.key.scale.name(), "at_bar": to + 1 }),
            ),
            false => self.preview("key.move", json!({ "from_bar": change.bar + 1, "to_bar": to + 1 })),
        }
        self.lane.picked = Some(Pick::Key(to));
    }

    /// The tempo the lane's vertical scale gives at height `y`: its lowest point at the
    /// foot to its highest at the top, or the tempo in force when all points are alike.
    fn bpm_at_height(&self, lane: Rect, y: f32, secs: f64) -> f64 {
        let tempo = self.tempo();
        let (lo, hi) = tempo_extent(&tempo);
        let bpm = match hi > lo {
            true => {
                let (top, foot) = (Self::tempo_y(lane, hi, (lo, hi)), Self::tempo_y(lane, lo, (lo, hi)));
                lo + ((foot - y) / (foot - top).max(1.0)) as f64 * (hi - lo)
            }
            false => tempo.bpm_at(tempo.beat_at(secs)),
        };
        (bpm.clamp(*BPM_RANGE.start(), *BPM_RANGE.end()) * 10.0).round() / 10.0
    }

    /// A new tempo point at the bar nearest the pointer, with `⌥`.
    fn draw_tempo(&mut self, lanes: Rect, p: Pos2) {
        let (lane, tempo) = (self.tempo_rect(lanes), self.tempo());
        let secs = self.time_of(lanes, p.x).max(0.0);
        let bar = tempo.bar_at_secs(secs).round().max(0.0) as u32;
        let beat = tempo.beat_of_bar(bar);
        self.lane.picked = Some(Pick::Tempo(beat));
        // A point is already there: it is picked, and nothing changes.
        if tempo.points().iter().any(|point| point.beat == beat) {
            return;
        }
        let bpm = self.bpm_at_height(lane, p.y, secs);
        self.act("tempo.set", json!({ "bpm": bpm, "at_bar": bar + 1 }));
    }

    /// Previews the dragged tempo point at the bar nearest the pointer that has no point
    /// of its own, with the tempo that the height of the drag gives.
    fn drag_tempo(&mut self, p: Pos2) {
        let Some(drag) = &mut self.lane.tempo_drag else { return };
        // A drag the user cancelled has taken its preview back; it does not start again.
        if drag.moved && !self.session.previewing() {
            self.lane.tempo_drag = None;
            return;
        }
        if !drag.moved && (p - drag.at).length() < 3.0 {
            return;
        }
        drag.moved = true;
        self.does(Gesture::Drag);
        let Some(drag) = &mut self.lane.tempo_drag else { return };
        let bpm = (drag.bpm - (p.y - drag.at.y) as f64 * BPM_PER_POINT).clamp(*BPM_RANGE.start(), *BPM_RANGE.end());
        let bpm = (bpm * 10.0).round() / 10.0;
        let to = match drag.first {
            true => 0,
            false => drag.rest.bar_at_secs((drag.start + (p.x - drag.at.x) as f64 / self.pps).max(0.0)).round().max(0.0) as u32,
        };
        let beat = drag.rest.beat_of_bar(to);
        // A bar that has a point is not moved onto; the point stays where it last was.
        if !drag.first && drag.rest.points().iter().any(|point| point.beat == beat) {
            return;
        }
        let from = drag.bar;
        self.preview("tempo.move_point", json!({ "from_bar": from + 1, "to_bar": to + 1, "bpm": bpm }));
        self.lane.picked = Some(Pick::Tempo(beat));
    }

    /// Removes the section, tempo point or signature that was clicked last. Returns
    /// whether there was one, so that the key goes to the items otherwise.
    pub(crate) fn delete_picked(&mut self) -> bool {
        let Some(pick) = self.lane.picked.take() else { return false };
        let tempo = self.tempo();
        match pick {
            Pick::Section(id) => {
                if !self.sections().iter().any(|s| s.id == id) {
                    return false;
                }
                self.act("section.remove", json!({ "id": id.to_string() }));
            }
            Pick::Tempo(beat) => {
                if !tempo.points().iter().any(|p| p.beat == beat) {
                    return false;
                }
                self.act("tempo.remove_point", json!({ "at_bar": tempo.bar_at(beat).0 + 1 }));
            }
            Pick::Signature(bar) => {
                if !tempo.signatures().iter().any(|s| s.bar == bar) {
                    return false;
                }
                self.act("tempo.remove_signature", json!({ "at_bar": bar + 1 }));
            }
            Pick::Key(bar) => {
                if !self.key_changes().iter().any(|c| c.bar == bar) {
                    return false;
                }
                self.act("key.remove", json!({ "at_bar": bar + 1 }));
            }
        }
        true
    }

    /// While a value is being typed, all typing goes to it and no key binding runs.
    pub(crate) fn lane_edit_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some(edit) = &mut self.lane.edit else { return };
            match edit.text.feed(event) {
                Typed::Enter => self.finish_lane_edit(true),
                Typed::Escape => self.finish_lane_edit(false),
                Typed::Edited | Typed::Nothing => {}
            }
        }
    }

    /// Ends the typing of a value, and changes it when the text says something new.
    pub(crate) fn finish_lane_edit(&mut self, keep: bool) {
        let Some(edit) = self.lane.edit.take() else { return };
        let text = edit.text.text().trim();
        if !keep || text.is_empty() || self.edit_text(edit.pick).is_none_or(|was| was == text) {
            return;
        }
        let tempo = self.tempo();
        match edit.pick {
            Pick::Section(id) => self.act("section.rename", json!({ "id": id.to_string(), "name": text })),
            Pick::Tempo(beat) => {
                let was = tempo.points().iter().find(|p| p.beat == beat);
                let (ramp, per_second) = was.map_or((false, false), |p| (p.ramp, p.per_second));
                let at_bar = tempo.bar_at(beat).0 + 1;
                match text.replace(',', ".").parse::<f64>() {
                    Ok(bpm) => {
                        self.act("tempo.set", json!({ "bpm": bpm, "at_bar": at_bar, "ramp": ramp, "per_second": per_second }))
                    }
                    Err(_) => self.message = format!("\"{text}\" is not a tempo"),
                }
            }
            Pick::Signature(bar) => {
                let number = |t: &str| t.trim().parse::<u32>().ok();
                // Written 6/8 or 6 8.
                let parts = text.split_once('/').or_else(|| text.split_once(char::is_whitespace));
                match parts.and_then(|(upper, lower)| Some((number(upper)?, number(lower)?))) {
                    // What is already in force at the bar is not set again.
                    Some((beats_per_bar, beat_unit))
                        if tempo.signature_at_bar(bar).beats_per_bar == beats_per_bar
                            && tempo.signature_at_bar(bar).beat_unit == beat_unit => {}
                    Some((beats_per_bar, beat_unit)) => self.act(
                        "tempo.set_signature",
                        json!({ "beats_per_bar": beats_per_bar, "beat_unit": beat_unit, "at_bar": bar + 1 }),
                    ),
                    None => self.message = format!("\"{text}\" is not a signature: write it as 6/8"),
                }
            }
            Pick::Key(bar) => {
                let scale = moody_model::key_at_bar(&self.key_changes(), bar).map_or(Scale::Major, |c| c.key.scale);
                match Key::parse(text, scale) {
                    Some(key) => self.act(
                        "key.set",
                        json!({ "root": Key::root_name(key.root), "scale": key.scale.name(), "at_bar": bar + 1 }),
                    ),
                    None => self.message = format!("\"{text}\" is not a key: write a root and a scale, as A minor or F# lydian"),
                }
            }
        }
    }

    /// Draws the four lanes and their labels in the header column.
    pub(crate) fn draw_lanes(&self, painter: &Painter, rect: Rect, lanes: Rect, over: Option<Pos2>) {
        let theme = &self.theme;
        let (sections, signatures, tempo_lane) = (self.sections_rect(lanes), self.signatures_rect(lanes), self.tempo_rect(lanes));
        let keys = self.keys_rect(lanes);
        let both = Rect::from_min_max(sections.min, tempo_lane.max);
        let clip = painter.with_clip_rect(both);
        let head = painter.with_clip_rect(Rect::from_min_max(pos2(rect.left(), both.top()), pos2(lanes.left(), both.bottom())));
        let eyes = self.lane_eyes(lanes);
        for ((which, header), (_, eye)) in self.lane_heads(lanes).into_iter().zip(eyes) {
            let lane = self.lane_rect(lanes, which);
            head.rect_filled(header, 0.0, theme.panel);
            // A tall lane has its name at the top, where the eye starts; the others in the middle.
            let y = if lane.height() >= 2.0 * LANE_H { lane.top() + LANE_H / 2.0 } else { lane.center().y };
            head.text(pos2(rect.left() + 8.0, y), Align2::LEFT_CENTER, which.title(), FontId::proportional(10.0), theme.dim);
            // The eye that hides it, while the pointer is on its head.
            if over.is_some_and(|p| header.contains(p)) {
                crate::kit::button::eye(&head, theme, eye, 12.0, true, crate::kit::State::hovered(eye, over));
            }
            clip.rect_filled(lane, 0.0, theme.lane);
            clip.line_segment(
                [pos2(rect.left(), lane.bottom()), pos2(rect.right(), lane.bottom())],
                Stroke::new(1.0, theme.line),
            );
        }
        painter.line_segment([pos2(rect.left(), both.top()), pos2(rect.right(), both.top())], Stroke::new(1.0, theme.line));
        // The corner above the headers says how many lanes are hidden.
        if let Some(corner) = self.hidden_lanes_rect(lanes) {
            let n = self.shown_lanes.hidden();
            let says = format!("{n} global lane{} hidden ▾", if n == 1 { "" } else { "s" });
            let lit = over.is_some_and(|p| corner.contains(p));
            let at = pos2(corner.left() + 8.0, corner.center().y);
            let ink = if lit { theme.text } else { theme.dim };
            painter.with_clip_rect(corner).text(at, Align2::LEFT_CENTER, says, FontId::proportional(10.0), ink);
        }

        // Bar lines, as far apart as they are in the tracks below.
        let tempo = self.tempo();
        let right = self.time_of(lanes, lanes.right());
        let first = tempo.bar_at_secs(self.scroll_t.max(0.0)) as u32;
        let bar = tempo.bar_start_secs(first + 1) - tempo.bar_start_secs(first);
        let mut step = 1;
        while step as f64 * bar * self.pps < 24.0 {
            step *= 2;
        }
        let mut n = first / step * step;
        while tempo.bar_start_secs(n) < right {
            let x = self.x_of(lanes, tempo.bar_start_secs(n)).round();
            clip.line_segment([pos2(x, both.top()), pos2(x, both.bottom())], Stroke::new(1.0, theme.bar_line));
            n += step;
        }

        let picked = self.lane.picked;
        let editing = self.lane.edit.as_ref();
        let field = |painter: &Painter, rect: Rect, text: &TextField, font: FontId| {
            crate::kit::value::typing(painter, theme, rect, text, pos2(rect.left() + 4.0, rect.center().y), font);
        };

        let clip = painter.with_clip_rect(sections);
        // Markers last, so that one inside a section is not painted over by it.
        let mut blocks: Vec<_> = self.section_blocks(sections).into_iter().enumerate().collect();
        blocks.sort_by_key(|(_, (s, _))| s.is_marker());
        for (index, (section, r)) in &blocks {
            let index = *index;
            if r.right() < sections.left() || r.left() > sections.right() {
                continue;
            }
            let selected = picked == Some(Pick::Section(section.id));
            let colour = self.section_colour(index, section);
            let editing_this = editing.filter(|e| e.pick == Pick::Section(section.id));
            if section.is_marker() {
                let pole = Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.left() + 1.0, r.bottom()));
                clip.rect_filled(pole, 0.0, tint(colour, 1.0, theme.lane));
                let flag = Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.right(), r.top() + 12.0));
                clip.rect_filled(flag, 2.0, tint(colour, if selected { 0.7 } else { 0.45 }, theme.lane));
                if selected {
                    clip.rect_stroke(flag, 2.0, Stroke::new(1.0, theme.accent), StrokeKind::Inside);
                }
                clip.text(
                    pos2(r.left() + 4.0, flag.center().y),
                    Align2::LEFT_CENTER,
                    &section.name,
                    FontId::proportional(10.0),
                    theme.text,
                );
            } else {
                // With an arrangement chosen a section says where it plays in it ("2·3"),
                // and one it leaves out is pale.
                let places = self.entry_places(section.id);
                let out = places.as_ref().is_some_and(|p| p.is_empty());
                let fill = if selected { 0.5 } else { 0.3 } * if out { 0.4 } else { 1.0 };
                clip.rect_filled(*r, 3.0, tint(colour, fill, theme.lane));
                clip.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 1.0, tint(colour, 1.0, theme.lane));
                if selected {
                    clip.rect_stroke(*r, 3.0, Stroke::new(1.0, theme.accent), StrokeKind::Inside);
                }
                let at = pos2(r.left().max(sections.left()) + 6.0, r.center().y);
                let ink = if out { theme.dim } else { theme.text };
                let name = clip.with_clip_rect(*r).text(at, Align2::LEFT_CENTER, &section.name, FontId::proportional(11.0), ink);
                if let Some(places) = places.filter(|p| !p.is_empty()) {
                    // After the name, where there is room for it.
                    let at = pos2(name.right() + 8.0, r.center().y);
                    if at.x + mono_width(&places) + 4.0 <= r.right() {
                        clip.with_clip_rect(*r).text(at, Align2::LEFT_CENTER, &places, FontId::monospace(10.0), theme.dim);
                    }
                }
            }
            if let (Some(e), Some(field_rect)) = (editing_this, self.edit_rect(lanes, Pick::Section(section.id))) {
                field(&clip, field_rect, &e.text, FontId::proportional(11.0));
            }
        }
        self.draw_section_drop(painter, lanes);

        let clip = painter.with_clip_rect(tempo_lane);
        let extent = tempo_extent(&tempo);
        let height = |bpm: f64| Self::tempo_y(tempo_lane, bpm, extent);
        // A ramp is the slope it is, from its tempo to that of the next point; a step holds
        // its tempo to the next point and then jumps. The last holds to the end.
        let points = tempo.points();
        for (n, point) in points.iter().enumerate() {
            let (x0, y0) = (self.x_of(lanes, tempo.secs_at(point.beat)), height(point.bpm));
            match points.get(n + 1) {
                Some(next) => {
                    let (x1, y1) = (self.x_of(lanes, tempo.secs_at(next.beat)), height(next.bpm));
                    if point.ramp {
                        // Per second it is a straight line here; per beat it bows, so it is
                        // drawn through the tempo at each step of the way.
                        let steps = if point.per_second { 1 } else { (((x1 - x0) / 4.0).ceil() as usize).clamp(1, 256) };
                        let (s0, s1) = (tempo.secs_at(point.beat), tempo.secs_at(next.beat));
                        let line: Vec<_> = (0..=steps)
                            .map(|k| {
                                let secs = s0 + (s1 - s0) * k as f64 / steps as f64;
                                pos2(self.x_of(lanes, secs), height(tempo.bpm_at(tempo.beat_at(secs))))
                            })
                            .collect();
                        clip.add(eframe::egui::Shape::line(line, Stroke::new(1.5, theme.faint)));
                    } else {
                        clip.line_segment([pos2(x0, y0), pos2(x1, y0)], Stroke::new(1.0, theme.faint));
                        clip.line_segment([pos2(x1, y0), pos2(x1, y1)], Stroke::new(1.0, theme.faint));
                    }
                }
                None => _ = clip.line_segment([pos2(x0, y0), pos2(tempo_lane.right(), y0)], Stroke::new(1.0, theme.faint)),
            }
            let selected = picked == Some(Pick::Tempo(point.beat));
            clip.circle_filled(pos2(x0, y0), 2.5, if selected { theme.accent } else { theme.dim });
        }
        for mark in self.tempo_marks(tempo_lane) {
            let selected = picked == Some(mark.pick);
            match editing.filter(|e| e.pick == mark.pick) {
                Some(e) => {
                    let wide = self.edit_rect(lanes, mark.pick).unwrap_or(mark.label_rect);
                    field(&clip, wide, &e.text, FontId::monospace(10.0));
                }
                None => {
                    let at = pos2(mark.label_rect.left() + 3.0, mark.label_rect.center().y);
                    let colour = if selected { theme.accent } else { theme.text };
                    clip.text(at, Align2::LEFT_CENTER, &mark.label, FontId::monospace(10.0), colour);
                }
            }
        }

        for (lane, marks, font) in [
            (signatures, self.signature_marks(signatures), FontId::monospace(10.0)),
            (keys, self.key_marks(keys), FontId::proportional(10.0)),
        ] {
            let clip = painter.with_clip_rect(lane);
            // One being added has no mark yet; its field is all there is.
            let of_lane = |pick: Pick| match pick {
                Pick::Signature(_) => lane == signatures,
                Pick::Key(_) => lane == keys,
                _ => false,
            };
            if let Some(e) = editing.filter(|e| of_lane(e.pick))
                && !marks.iter().any(|m| m.pick == e.pick)
                && let Some(wide) = self.edit_rect(lanes, e.pick)
            {
                field(&clip, wide, &e.text, font.clone());
            }
            for mark in marks {
                let selected = picked == Some(mark.pick);
                let tick = Rect::from_min_max(pos2(mark.x, lane.top() + 2.0), pos2(mark.x + 1.0, lane.bottom() - 2.0));
                clip.rect_filled(tick, 0.0, if selected { theme.accent } else { theme.dim });
                match editing.filter(|e| e.pick == mark.pick) {
                    Some(e) => {
                        let wide = self.edit_rect(lanes, mark.pick).unwrap_or(mark.rect);
                        field(&clip, wide, &e.text, font.clone());
                    }
                    None => {
                        let at = pos2(mark.rect.left() + 3.0, mark.rect.center().y);
                        let ink = if selected { theme.accent } else { theme.dim };
                        clip.text(at, Align2::LEFT_CENTER, &mark.label, font.clone(), ink);
                    }
                }
            }
        }
    }
}
