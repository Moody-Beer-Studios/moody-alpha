//! The pointer in the Editor: the notes, the velocity lane, the keyboard, the ruler and the
//! view's zoom and scroll (DESIGN §5, design page `#tools`).
//!
//! A click selects a note (`⇧` or `⌘` adds it or takes it out), a drag from empty space
//! draws a rubber band, a drag on a note moves the selected notes in time and pitch (`⌥`
//! copies them, `⌘` suspends snap), a drag on a note's end resizes them, and with `⌥`
//! stretches them together (I-8); `⇧` double-click selects every note of that pitch from
//! there to the item's end (I-3). `⌥` is the pencil: on empty space a press adds a note a
//! grid step long and a drag sets its length (in the drum grid a press toggles a hit on the
//! grid, a drag paints or clears the row); an `⌥`-click on a note deletes it.

use super::{EditorLayout, Placed, pitch_name};
use crate::app::App;
use crate::gestures::CMD;
use crate::gestures::{Kind, editor as places};
use eframe::egui::{self, CursorIcon, Modifiers, Pos2, Rect};
use moody_model::{GainLine, Item, ItemId, Key, Note, PPQ, Scale};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// How long a strum grows for each point the pointer moves (#strum): 20 to 80 ms is a flick.
const STRUM_SECS_PER_POINT: f64 = 0.002;

/// Which part of a note a press took: what its drag changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edge {
    Body,
    Start,
    End,
}

/// What letting go of a press that never became a drag does to the selected notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Release {
    /// Selects the pressed note alone.
    Only,
    /// Leaves them as the press made them.
    Keep,
    /// Takes the pressed note out: `⌘` on a selected one, decided on release since `⌘`
    /// also suspends snap in a drag.
    Remove,
}

pub(super) enum EdPress {
    None,
    /// Notes moved, copied, resized or stretched: `which` are their places as at the press,
    /// `grabbed` the one pressed. With `stretch` the edge taken is the selection's: its
    /// other end stays and the notes scale between (I-8).
    Notes {
        at: Pos2,
        grabbed: Placed,
        which: Vec<usize>,
        edge: Edge,
        stretch: bool,
        /// `⇧` on an end: each chord of the selection strummed by that end (#strum).
        strum: bool,
        copy: bool,
        /// `⌥` alone, as pressed: let go where it was, the note is deleted (`#tools`).
        erase: bool,
        moved: bool,
        release: Release,
    },
    /// A rubber band from `at`; `base` is what was selected at the press, which it adds to
    /// with `add`.
    Band {
        at: Pos2,
        base: BTreeSet<usize>,
        add: bool,
        moved: bool,
    },
    /// A note being drawn from `start` (seconds) on `pitch`.
    Draw {
        pitch: u8,
        start: f64,
    },
    /// Hits painted along the row of `pitch` (beats from the item's start), or cleared.
    Paint {
        pitch: u8,
        erase: bool,
        beats: Vec<f64>,
        which: Vec<usize>,
    },
    /// A drum's name dragged up or down: its row moves in the map, where the line shows, on
    /// release (`to`: its place then).
    DrumRow {
        pitch: u8,
        at: Pos2,
        moved: bool,
        to: Option<usize>,
        /// The second press of a double click: the name is typed once it is let go.
        double: bool,
    },
    /// A velocity bar dragged: `grabbed`'s velocity follows the pointer, the others of
    /// `which` change by as much; with `tilt` they tilt about the middle of their time (I-9).
    Velocity {
        grabbed: usize,
        base: u8,
        which: Vec<usize>,
        tilt: bool,
    },
    /// Controller events dragged in the lane (`lane.rs`): `which` as at the press, `grabbed`
    /// the one pressed with its time and value; `only` selects it alone when let go unmoved.
    ControlMove {
        lane: usize,
        at: Pos2,
        grabbed: (usize, f64, u16),
        which: Vec<usize>,
        finer: crate::finer::Finer,
        moved: bool,
        only: bool,
    },
    /// A band dragged out over the lane from `at`, as over the notes.
    ControlBand {
        lane: usize,
        at: Pos2,
        base: BTreeSet<usize>,
        add: bool,
        moved: bool,
    },
    /// Events drawn: the value at each grid step passed (by its number), and the last step
    /// and value the pointer was at.
    ControlDraw {
        lane: usize,
        drawn: std::collections::BTreeMap<i64, u16>,
        last: Option<(i64, u16)>,
    },
    /// The events an `⌥`-drag has passed.
    ControlErase {
        lane: usize,
        which: Vec<usize>,
        last: Option<Pos2>,
    },
    /// The border over `lane` dragged from height `at`: the lane was `from` high as laid out
    /// and `was` as kept, and the grid's rows leave it `most`.
    LaneHeight {
        lane: usize,
        at: f32,
        from: f32,
        was: f32,
        most: f32,
        moved: bool,
    },
    /// The playhead dragged along the ruler.
    Ruler,
    /// An end of the item dragged (`right`: its end), from where its edges were: the
    /// timeline's trim. A press that never moves in the ruler places the playhead.
    ItemEnd {
        at: Pos2,
        right: bool,
        edges: (f64, f64),
        moved: bool,
    },
    /// Gain points of an audio item dragged up and down (16a): `which` with the level each
    /// was drawn at when pressed, or `new`, the source second of a point the drag makes on a
    /// line that had none; `line` as it was at the press; `finer` what `⇧` made of the drag;
    /// `then` the points selected (source seconds) if it is let go without moving.
    GainMove {
        at: Pos2,
        item: ItemId,
        line: GainLine,
        which: Vec<(usize, f64)>,
        new: Option<f64>,
        finer: crate::finer::Finer,
        moved: bool,
        then: Option<Vec<f64>>,
    },
    /// The gain line drawn with `⌥`: the line as at the press, and the points drawn
    /// so far as (source second, dB); `last` where the pointer was when one was last drawn.
    GainDraw {
        at: Pos2,
        item: ItemId,
        line: GainLine,
        drawn: Vec<(f64, f64)>,
        last: Pos2,
        moved: bool,
    },
    /// Gain points erased: the line as at the press, those taken out so far, and where the
    /// pointer was last, so that a quick drag takes every point on its way.
    GainErase {
        item: ItemId,
        line: GainLine,
        gone: Vec<usize>,
        last: Pos2,
    },
    /// Sung notes moved up and down in the Pitch view (16a): `which` by their place among
    /// the source's notes, `times` a time on the timeline inside each (what the actions
    /// name them by), `grabbed` the note pressed and the pitch it was heard at; `release`
    /// what letting go unmoved does to the notes selected.
    PitchMove {
        at: Pos2,
        item: ItemId,
        times: String,
        grabbed: (usize, f64),
        /// Where the note pressed starts on the timeline, which snaps.
        start: f64,
        release: Release,
        moved: bool,
    },
    /// A cut between two notes dragged in the Pitch view, from `cut` (timeline).
    PitchCut {
        at: Pos2,
        item: ItemId,
        cut: f64,
        moved: bool,
    },
    /// An end of note `note` dragged in time in the Pitch view: `right` its end,
    /// at `edge` (timeline) when pressed; `inside` a time inside it, to name it by.
    PitchStretch {
        at: Pos2,
        item: ItemId,
        note: usize,
        inside: f64,
        right: bool,
        edge: f64,
        moved: bool,
    },
    /// An ends' handle of a selected note dragged in the Pitch view: `end` of the notes
    /// `times` names, from `base`, the amount (percent) and length (ms) of the note pressed.
    PitchEnd {
        at: Pos2,
        item: ItemId,
        end: super::NoteEnd,
        times: String,
        base: (f64, f64),
        moved: bool,
    },
    /// A formant handle of a selected note dragged in the Pitch view: the formants of the
    /// notes `times` names, from `base`, the formant of the note pressed; `finer` what `⇧`
    /// made of the drag.
    PitchFormant {
        at: Pos2,
        item: ItemId,
        times: String,
        base: f64,
        finer: crate::finer::Finer,
        moved: bool,
    },
    /// A band dragged out from `at` in the Pitch view, over empty space: the notes it touches
    /// are selected, with `base` (those selected at the press) when `add`. Let go unmoved it
    /// is a click: the notes are let go of and the playhead placed.
    PitchBand {
        at: Pos2,
        item: ItemId,
        base: BTreeSet<usize>,
        add: bool,
        moved: bool,
    },
    /// A fade or the gain handle of the item dragged in the Waveform view: its fades and
    /// gain as at the press; `bent` once pulled far enough up or down to bend the fade.
    WaveHandle {
        at: Pos2,
        handle: super::WaveHandle,
        orig: (moody_model::Fade, moody_model::Fade, f64),
        bent: bool,
        moved: bool,
    },
    /// A warp marker taken hold of in the Waveform view, at `from` (seconds), or one to be
    /// added there when `marker` is false; `stretch` when pressed with `⌘⌥`, where a click
    /// on a marker removes it.
    Warp {
        at: Pos2,
        item: ItemId,
        from: f64,
        marker: bool,
        stretch: bool,
        moved: bool,
    },
    /// A stretch of time dragged out over the waveform from `from` (seconds): selected, with
    /// the gain points inside it added to `kept` (source seconds).
    Stretch {
        at: Pos2,
        from: f64,
        moved: bool,
        kept: Vec<f64>,
    },
}

impl EdPress {
    /// The lane under the notes a press in one is in.
    pub(super) fn lane(&self) -> Option<usize> {
        match self {
            EdPress::ControlMove { lane, .. }
            | EdPress::ControlBand { lane, .. }
            | EdPress::ControlDraw { lane, .. }
            | EdPress::ControlErase { lane, .. }
            | EdPress::LaneHeight { lane, .. } => Some(*lane),
            _ => None,
        }
    }
}

/// How near an end of the item's line a press takes it, points: in the ruler, and in the
/// notes, where it has to leave the notes beside it alone.
const END_REACH_RULER: f32 = 5.0;
const END_REACH_NOTES: f32 = 3.0;

/// Which part of a note drawn in `r` is at `p`: its ends are the 4 points inside each end
/// of a note of the piano roll at least 12 wide, the end first. A hit has none.
fn edge_at(layout: &EditorLayout, r: Rect, p: Pos2) -> Edge {
    if layout.drums || r.width() < 12.0 {
        Edge::Body
    } else if r.right() - p.x <= 4.0 {
        Edge::End
    } else if p.x - r.left() <= 4.0 {
        Edge::Start
    } else {
        Edge::Body
    }
}

fn csv(notes: &[usize]) -> String {
    notes.iter().map(usize::to_string).collect::<Vec<_>>().join(",")
}

fn beats_csv(beats: &[f64]) -> String {
    beats.iter().map(|b| format!("{b}")).collect::<Vec<_>>().join(",")
}

/// The velocity a height in the lane sets.
fn velocity_at(layout: &EditorLayout, y: f32) -> u8 {
    ((layout.velocity.bottom() - y) / layout.velocity.height() * 127.0).round().clamp(1.0, 127.0) as u8
}

/// Where note `n` is among the notes `which` of `item` by when they start: −1 the first,
/// 1 the last, as `note.tilt_velocity` leans them. None when they all start together.
fn lean_of(item: &Item, which: &[usize], n: usize) -> Option<f64> {
    let notes = &item.midi()?.clip.notes;
    let starts = || which.iter().filter_map(|n| notes.get(*n)).map(|n| n.at);
    let (first, last) = (starts().min()?, starts().max()?);
    let at = notes.get(n)?.at;
    (first != last).then(|| 2.0 * (at - first) as f64 / (last - first) as f64 - 1.0)
}

impl App {
    /// The item as it was before the drag being previewed began, else as it is: where a
    /// drag finds the notes it goes on to touch, by their places then.
    pub(super) fn editor_rest_item(&self, id: ItemId) -> Option<Item> {
        let project = self.rest.as_ref().filter(|_| self.session.previewing()).unwrap_or(self.session.project());
        project.item(id).map(|p| p.item.clone())
    }

    /// The heard note at `p`, of the item as before the drag; the latest drawn wins.
    /// A right press in the notes or a controller lane: a note or a hit is selected alone
    /// when it was not, as an item is, and its menu opens; empty space has its own.
    fn editor_right(&mut self, p: Pos2, layout: &EditorLayout) {
        use crate::context::Target;
        let Some(id) = layout.item.filter(|_| layout.audio.is_none()) else { return };
        let Some(item) = self.session.project().item(id).map(|p| p.item.clone()) else { return };
        if let Some(n) = layout.lanes.iter().position(|l| l.rect.contains(p)) {
            return self.right_on_control(p, layout, n, id);
        }
        if !layout.notes.contains(p) {
            return;
        }
        match self.editor_hit(layout, &item, p) {
            Some((n, r)) => {
                let place = match () {
                    _ if layout.drums => places::HIT,
                    _ if edge_at(layout, r, p) == Edge::Body => places::NOTE_BODY,
                    _ => places::NOTE_END,
                };
                self.did(place, Kind::Right);
                if !self.session.view().selection.notes.contains(&(id, n.index)) {
                    self.select_notes(id, [n.index]);
                }
                self.open_context_on(p, Target::Notes);
            }
            None => {
                let ghost = layout.ghosts.iter().any(|(_, r, _)| r.contains(p));
                self.did(
                    match (layout.drums, ghost) {
                        (false, false) => places::ROLL_EMPTY,
                        (false, true) => places::ROLL_GHOST,
                        (true, false) => places::DRUM_EMPTY,
                        (true, true) => places::DRUM_GHOST,
                    },
                    Kind::Right,
                );
                self.open_context_on(p, Target::NotesEmpty);
            }
        }
    }

    fn editor_hit(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> Option<(Placed, Rect)> {
        let placed = self.placed_notes(item).into_iter().filter(|n| self.editable(item.id, n));
        let hits = placed.filter_map(|n| super::note_rect(layout, &n).map(|r| (n, r)));
        hits.filter(|(_, r)| r.contains(p) && layout.notes.contains(p)).collect::<Vec<_>>().pop()
    }

    /// Which end of the item a press at `p` takes (true: its end): in the ruler near its
    /// line, where there is no doubt, and on the line in the notes where no note is under
    /// the pointer, so a note that starts on the item's start keeps its own handles.
    pub(super) fn item_end_at(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> Option<bool> {
        let reach = if layout.ruler.contains(p) {
            END_REACH_RULER
        } else if layout.audio.is_some() {
            // The gain line and the handles win over the end they reach.
            if !layout.notes.contains(p) || self.on_gain_line(layout, item, p) || self.wave_handle_at(layout, p).is_some() {
                return None;
            }
            END_REACH_NOTES
        } else if layout.notes.contains(p) {
            if self.editor_hit(layout, item, p).is_some() {
                return None;
            }
            END_REACH_NOTES
        } else {
            return None;
        };
        let (start, end) = ((p.x - layout.x_of(item.start)).abs(), (p.x - layout.x_of(item.end())).abs());
        (start.min(end) <= reach).then_some(end <= start)
    }

    /// Where a dragged end of the item lands: on an edge of another item or the playhead
    /// when one is within reach, as in the timeline, else on the editor's grid; exactly with `⌘`.
    pub(super) fn editor_place_end(&self, layout: &EditorLayout, t: f64, snap: bool) -> f64 {
        let reach = self.settings.num("snap_distance");
        let points = self.snap_points(true, true);
        let near = points.into_iter().filter(|q| (q - t).abs() * layout.pps <= reach);
        match near.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|_| snap) {
            Some(point) => point,
            None => self.place_on(t, snap, self.editor_grid()),
        }
    }

    /// The time where a press or drag at `x` lands: on the editor's grid, or exactly with `⌘`.
    pub(super) fn editor_place(&self, layout: &EditorLayout, x: f32, snap: bool) -> f64 {
        self.place_on(layout.time_at(x), snap, self.editor_grid())
    }

    /// The start of the grid step `t` is in.
    pub(super) fn editor_cell(&self, t: f64, snap: bool) -> f64 {
        if !snap {
            return t.max(0.0);
        }
        let tempo = self.tempo();
        let (bar, within) = tempo.bar_at(tempo.beat_at(t.max(0.0)));
        let len = tempo.signature_at_bar(bar).bar_beats();
        let step = self.editor_grid().min(len);
        tempo.secs_at(tempo.beat_of_bar(bar) + ((within / step + 1e-9).floor() * step).min(len))
    }

    /// `editor_cell`, for a note of `item`: an item that begins inside a step has that
    /// step begin with it, so that its first note can be drawn.
    fn editor_cell_in(&self, item: &Item, t: f64, snap: bool) -> f64 {
        let cell = self.editor_cell(t, snap);
        if t >= item.start { cell.max(item.start) } else { cell }
    }

    /// The grid line nearest `t`, where a hit of the drum grid goes: a hit is drawn centred
    /// on its line, so the line under the pointer is the nearest one. An item that begins
    /// between lines has a line where it begins, so that its first hit can be painted.
    fn editor_line_in(&self, item: &Item, t: f64, snap: bool) -> f64 {
        let before = self.editor_cell(t, snap);
        if snap && t >= item.start && before < item.start {
            let tempo = self.tempo();
            let next = tempo.secs_at(tempo.beat_at(before) + self.editor_grid());
            return if t - item.start <= next - t { item.start } else { next };
        }
        self.place_on(t, snap, self.editor_grid())
    }

    /// Beats from `item`'s start to `secs`, as the note actions count.
    pub(super) fn beats_in(&self, item: &Item, secs: f64) -> f64 {
        let tempo = self.tempo();
        tempo.beat_at(secs) - tempo.beat_at(item.start)
    }

    /// `secs` as a drag's label says it: bar.beat.sixteenth.
    pub(super) fn editor_position(&self, secs: f64) -> String {
        let tempo = self.tempo();
        let (bar, within) = tempo.bar_at(tempo.beat_at(secs));
        let unit = tempo.signature_at_bar(bar).beat_unit as f64;
        let beats = within * unit / 4.0 + 1e-6;
        let sixteenth = (beats.fract() * 16.0 / unit).floor() as u64;
        format!("{}.{}.{}", bar + 1, beats.floor() as u64 + 1, sixteenth + 1)
    }

    /// What a row is called in a label: a key's name, or the drum the map names.
    fn row_name(&self, layout: &EditorLayout, pitch: u8) -> String {
        match layout.drums {
            true => layout.rows.iter().find(|r| r.pitch == pitch).map_or_else(|| pitch_name(pitch), |r| r.name.clone()),
            false => pitch_name(pitch),
        }
    }

    fn selected_notes(&self, item: ItemId) -> Vec<usize> {
        self.session.view().selection.notes.iter().filter(|(i, _)| *i == item).map(|(_, n)| *n).collect()
    }

    fn select_notes(&mut self, item: ItemId, notes: impl IntoIterator<Item = usize>) {
        let selection = &mut self.session.view_mut().selection;
        selection.notes = notes.into_iter().map(|n| (item, n)).collect();
        selection.controls.clear();
    }

    /// Runs `id` as the drag's state so far; a refusal ends the drag and says why.
    pub(super) fn editor_preview(&mut self, id: &str, args: Value) {
        let before = self.cursor();
        if !self.session.previewing() {
            self.rest = Some(self.session.project().clone());
        }
        let result = self.session.preview(id, args);
        if result.is_err() {
            self.session.cancel_preview();
            self.editor.press = EdPress::None;
            self.editor.label = None;
            self.editor.anchor = None;
        }
        self.settle(result, before);
    }

    /// Takes the pointer in the Editor; where it is, for what is drawn under it.
    pub(super) fn editor_pointer(&mut self, ui: &egui::Ui, zone: Rect) -> Option<Pos2> {
        let pointer = self.pointer_in(crate::pointer::Part::Lower, zone);
        let (mods, events) = (pointer.mods, self.turned(&pointer));
        // A press elsewhere gives the keys back to the timeline.
        if pointer.pressed && pointer.over.is_none() {
            self.editor.focused = false;
            self.finish_value_typing(true);
        }
        let layout = self.editor_layout_in(zone);
        if let Some(p) = pointer.press() {
            self.editor.focused = true;
            if !self.press_zone_grip(layout.grip, p, pointer.now)
                && !self.press_panel_close(crate::panel::Lower::Editor, layout.close, p)
            {
                self.editor_press(p, &layout, mods, pointer.now);
            }
        }
        // A right click on a drum's name is its row's menu; on a note, a hit, the notes'
        // empty space or a controller event, theirs.
        if let (true, Some(p)) = (pointer.secondary, pointer.over) {
            if layout.drums
                && layout.keys.contains(p)
                && let Some(pitch) = layout.row_at(p.y).map(|r| r.pitch)
            {
                self.did(places::DRUM_ROW, Kind::Right);
                self.open_context_on(p, crate::context::Target::DrumRow(pitch));
            } else {
                self.editor_right(p, &layout);
            }
        }
        self.follow_zone_grip(pointer);
        // From the press on: the press is taken above.
        let held = !matches!(self.editor.press, EdPress::None);
        self.editor_edge_scroll(ui, &layout, pointer.hover.filter(|_| pointer.down && held), pointer.now);
        let layout = self.editor_layout_in(zone);
        if let (true, Some(p)) = (pointer.down, pointer.hover) {
            let moved = pointer.delta != egui::Vec2::ZERO && pointer.press().is_none();
            self.editor_drag(p, &layout, mods, moved);
        }
        if pointer.released {
            self.editor_release(&layout, mods);
        }
        if let Some(p) = pointer.over {
            self.editor_wheel(&events, &layout, p, mods);
        }
        let icon = if self.zone.grip.held() || pointer.over.is_some_and(|p| layout.grip.contains(p)) {
            Some(CursorIcon::ResizeVertical)
        } else {
            match &self.editor.press {
                EdPress::Notes { edge: Edge::Start | Edge::End, .. } | EdPress::ItemEnd { .. } => {
                    Some(CursorIcon::ResizeHorizontal)
                }
                EdPress::ControlMove { moved: true, .. } => Some(CursorIcon::Grabbing),
                EdPress::ControlDraw { .. } => Some(CursorIcon::Crosshair),
                EdPress::Velocity { .. }
                | EdPress::GainMove { .. }
                | EdPress::PitchFormant { .. }
                | EdPress::LaneHeight { .. } => Some(CursorIcon::ResizeVertical),
                EdPress::WaveHandle { handle: super::WaveHandle::Gain, .. } => Some(CursorIcon::ResizeVertical),
                EdPress::WaveHandle { .. } => Some(CursorIcon::Crosshair),
                EdPress::Warp { moved: true, .. } => Some(CursorIcon::ResizeHorizontal),
                EdPress::PitchMove { moved: true, .. } => Some(CursorIcon::Grabbing),
                EdPress::PitchCut { moved: true, .. } | EdPress::PitchStretch { moved: true, .. } => {
                    Some(CursorIcon::ResizeHorizontal)
                }
                EdPress::Notes { moved: true, .. } => Some(CursorIcon::Grabbing),
                _ => pointer.over.and_then(|p| self.editor_hover_icon(&layout, p)),
            }
        };
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }
        if let Some(p) = pointer.over.filter(|_| !held)
            && let Some(does) = self.editor_pencil_at(&layout, p, mods)
        {
            self.pencil = Some((p, does));
        }
        pointer.hover
    }

    /// What a press with `⌥` alone would do at `p`, for the badge beside the pointer (`kit::pencil`): as the press handlers decide it.
    fn editor_pencil_at(&self, layout: &EditorLayout, p: Pos2, mods: Modifiers) -> Option<crate::kit::pencil::Does> {
        use crate::kit::pencil::Does;
        if !mods.alt || mods.ctrl || mods.shift {
            return None;
        }
        let item = self.session.project().item(layout.item?)?.item.clone();
        // `⌘⌥` in the Waveform view adds, moves or removes a warp marker, as on the item in the lanes.
        if mods.command {
            let wave = layout.audio.as_ref().is_some_and(|w| w.view == super::wave::AudioView::Waveform);
            return (wave && layout.notes.contains(p)).then_some(Does::Stretch);
        }
        if let Some(lane) = layout.lanes.iter().find(|l| l.rect.contains(p)) {
            let shows_control = matches!(lane.shows, super::LaneShows::Control(_)) && lane.control.kind.is_some();
            let on_event = lane.control.events.iter().any(|(_, at, _)| (*at - p).length() <= 6.0);
            return shows_control.then_some(if on_event { Does::Erase } else { Does::Draw });
        }
        if !layout.notes.contains(p) {
            return None;
        }
        if let Some(pitch) = layout.pitch() {
            return pitch.notes.iter().any(|(_, r)| r.contains(p)).then_some(Does::Cut);
        }
        if layout.audio.is_some() {
            return Some(match self.gain_hit(layout, &item, p) {
                super::wave::GainHit::Point(_) => Does::Erase,
                _ => Does::Draw,
            });
        }
        // A ghost is taken as a note of its item; a draw lands in the item or a neighbour.
        if self.editor_hit(layout, &item, p).is_some() || layout.ghosts.iter().any(|(_, r, _)| r.contains(p)) {
            return Some(Does::Erase);
        }
        let t = layout.time_at(p.x);
        let inside = t >= item.start - 1e-9 && t < item.end() - 1e-9;
        (inside || self.editor_neighbour_at(layout, &item, p).is_some()).then_some(Does::Draw)
    }

    /// The other MIDI item of the lane whose span holds the time at `p`, where `item` does
    /// not: where a draw goes over to (#editor-neighbours).
    pub(super) fn editor_neighbour_at(&self, layout: &EditorLayout, item: &Item, p: Pos2) -> Option<Item> {
        let t = layout.time_at(p.x);
        if t >= item.start - 1e-9 && t < item.end() - 1e-9 {
            return None;
        }
        self.editor_neighbours(item.id).into_iter().find(|o| t >= o.start - 1e-9 && t < o.end() - 1e-9)
    }

    /// A drag of notes near or past the sides of the roll scrolls it that way, as a drag
    /// does in the timeline; where it was pressed moves with the view, so the notes stay
    /// under the pointer.
    fn editor_edge_scroll(&mut self, ui: &egui::Ui, layout: &EditorLayout, p: Option<Pos2>, now: f64) {
        let along = matches!(self.editor.press, EdPress::Notes { moved: true, .. });
        let t = self.editor.scroll_t;
        let open = |v: egui::Vec2| egui::vec2(if v.x < 0.0 && t <= 0.0 { 0.0 } else { v.x }, 0.0);
        let Some((v, dt)) = self.editor.view.edge.step(layout.notes, p, now, along, false, open) else { return };
        ui.ctx().request_repaint();
        self.editor.scroll_t = (t + (v.x * dt) as f64 / self.editor.pps).max(0.0);
        let dx = ((self.editor.scroll_t - t) * self.editor.pps) as f32;
        if let EdPress::Notes { at, .. } = &mut self.editor.press {
            at.x -= dx;
        }
    }

    fn editor_hover_icon(&self, layout: &EditorLayout, p: Pos2) -> Option<CursorIcon> {
        let item = self.session.project().item(layout.item?)?.item.clone();
        if layout.lanes.iter().any(|l| l.border.contains(p)) {
            return Some(CursorIcon::ResizeVertical);
        }
        if self.item_end_at(layout, &item, p).is_some() {
            return Some(CursorIcon::ResizeHorizontal);
        }
        if layout.audio.is_some() {
            return self.wave_hover_icon(layout, &item, p);
        }
        let (_, r) = self.editor_hit(layout, &item, p)?;
        if !layout.drums && r.width() >= 12.0 && (p.x - r.left() <= 4.0 || r.right() - p.x <= 4.0) {
            Some(CursorIcon::ResizeHorizontal)
        } else {
            Some(CursorIcon::Grab)
        }
    }

    fn editor_press(&mut self, p: Pos2, layout: &EditorLayout, mods: Modifiers, now: f64) {
        // Every press in the Editor gives it the keys, which is all one beside its parts does.
        let Some(id) = layout.item else { return self.did(places::REST, Kind::Click) };
        let Some(item) = self.session.project().item(id).map(|p| p.item.clone()) else {
            return self.did(places::REST, Kind::Click);
        };
        let track = self.session.project().item(id).map(|p| p.track.id.to_string()).unwrap_or_default();
        if self.press_lane_rename(p, layout) || self.press_row_rename(p, layout) || self.press_value_typing(p, layout) {
            return;
        }
        if layout.audio.is_some() && self.wave_head_press(p, layout, &item) {
            return;
        }
        if self.trackpad_press(p, layout) {
            return;
        }
        // The key's chooser takes the press while it is open; one beside it closes it.
        if let Some(menu) = &layout.key_menu {
            self.editor.key_menu = false;
            let key = layout.key;
            let scale = key.map_or(Scale::Major, |k| k.scale).name();
            let root = Key::root_name(key.map_or(0, |k| k.root));
            // It changes the key in force at the playhead, from where that began; where
            // there is none, it sets one from bar 1. A change further on is the Key lane's.
            let tempo = self.tempo();
            let here = tempo.bar_at_secs(self.cursor()).max(0.0) as u32;
            let at_bar = moody_model::key_at_bar(&self.key_changes(), here).map_or(1, |c| c.bar + 1);
            if menu.none.contains(p) {
                self.did(places::KEY_NONE, Kind::Click);
                self.act("key.set", json!({ "root": "none", "at_bar": here + 1 }));
            } else if let Some((n, _)) = menu.roots.iter().find(|(_, r)| r.contains(p)) {
                self.did(places::KEY_ROOT, Kind::Click);
                self.act("key.set", json!({ "root": Key::root_name(*n), "scale": scale, "at_bar": at_bar }));
                self.editor.key_menu = true;
            } else if let Some((s, _)) = menu.scales.iter().find(|(_, r)| r.contains(p)) {
                self.did(places::KEY_SCALE, Kind::Click);
                self.act("key.set", json!({ "root": root, "scale": s.name(), "at_bar": at_bar }));
                self.editor.key_menu = true;
            } else if menu.frame.contains(p) {
                self.press_on(places::KEY_FRAME);
                self.editor.key_menu = true;
            } else {
                self.did(places::KEY_BESIDE, Kind::Click);
            }
            return;
        }
        if layout.key_button.is_some_and(|r| r.contains(p)) {
            self.did(places::KEY_BUTTON, Kind::Click);
            self.editor.key_menu = true;
            return;
        }
        if let Some(r) = layout.channel_button.filter(|r| r.contains(p)) {
            self.did(places::CHANNEL_BUTTON, Kind::Click);
            self.open_channel_menu(r);
            return;
        }
        if let Some(r) = layout.grid_choice.filter(|r| r.contains(p)) {
            self.did(places::GRID_CHOICE, Kind::Click);
            self.open_grid_menu(r);
            return;
        }
        let snap = self.snaps(mods.command);
        // The head.
        if layout.follow_view.is_some_and(|r| r.contains(p)) {
            self.did(places::FOLLOW_VIEW, Kind::Click);
            if let Some(track) = self.session.project().item(id).map(|p| p.track.id) {
                self.editor.grid_parts.remove(&track);
            }
            return;
        }
        if layout.piano.is_some_and(|r| r.contains(p)) {
            self.press_on(places::PIANO_BUTTON);
            // As the Drum grid's button: not when it is what is shown.
            if layout.drums {
                self.does(Kind::Click);
                self.act("track.set_drum_map", json!({ "track": track, "map": "" }));
            }
            return;
        }
        if layout.grid.is_some_and(|r| r.contains(p)) {
            self.press_on(places::GRID_BUTTON);
            if !layout.drums {
                self.does(Kind::Click);
                self.act("track.set_drum_map", json!({ "track": track, "map": crate::drummap::GENERAL_MIDI }));
                self.editor.top = 0.0;
            }
            return;
        }
        if let Some(r) = layout.map_button.filter(|r| r.contains(p)) {
            self.did(places::MAP_BUTTON, Kind::Click);
            return self.open_map_menu(r);
        }
        if layout.quantize.is_some_and(|r| r.contains(p)) {
            self.did(places::QUANTIZE, Kind::Click);
            return self.editor_command("editor.quantize", &Value::Null);
        }
        if layout.step.is_some_and(|r| r.contains(p)) {
            self.did(places::STEP, Kind::Click);
            return self.toggle_step();
        }
        if let Some((strength, _)) = layout.strengths.iter().find(|(_, r)| r.contains(p)) {
            self.did(places::STRENGTH, Kind::Click);
            self.editor.strength = *strength;
            return;
        }
        // `⌥` alone in the notes is the pencil: the item's line there is empty space.
        let pencil = mods.alt && !(mods.command || mods.shift || mods.ctrl) && layout.notes.contains(p);
        if !pencil && let Some(right) = self.item_end_at(layout, &item, p) {
            self.press_on(if layout.ruler.contains(p) { places::END_TAB } else { places::END_LINE });
            // As a press on an item's edge in the timeline: it is the one selected.
            if self.session.view().selection.items.iter().ne([&id]) {
                self.session.view_mut().selection.items = [id].into();
            }
            self.editor.press = EdPress::ItemEnd { at: p, right, edges: (item.start, item.end()), moved: false };
            return;
        }
        if layout.ruler.contains(p) {
            self.did(places::RULER, Kind::Click);
            self.act("cursor.set", json!({ "seconds": self.editor_place(layout, p.x, snap) }));
            self.editor.press = EdPress::Ruler;
            return;
        }
        if layout.audio.is_some() {
            return self.wave_press(p, layout, &item, mods, now);
        }
        // A key, or a drum's name: every note of its row.
        if layout.keys.contains(p) {
            let Some(pitch) = layout.row_at(p.y).map(|r| r.pitch) else { return self.did(places::REST, Kind::Click) };
            if layout.drums {
                // A drum's name is the map's row: a second press renames it, a drag moves it.
                self.press_on(places::DRUM_ROW);
                // The name is typed from the release: the press would end it at once.
                if self.editor.row_click.second(pitch, now) {
                    self.does(Kind::Double);
                    self.editor.press = EdPress::DrumRow { pitch, at: p, moved: false, to: None, double: true };
                    return;
                }
                self.editor.press = EdPress::DrumRow { pitch, at: p, moved: false, to: None, double: false };
            } else {
                self.did(places::PIANO_KEY, Kind::Click);
            }
            let row = self.placed_notes(&item).into_iter().filter(|n| self.editable(id, n) && n.note.pitch == pitch);
            let row: Vec<usize> = row.map(|n| n.index).collect();
            let mut notes: BTreeSet<usize> =
                if mods.shift || mods.command { self.selected_notes(id).into_iter().collect() } else { BTreeSet::new() };
            notes.extend(row);
            self.hear_note(id, pitch, 100, self.writing_channel(id) - 1, 0.3);
            return self.select_notes(id, notes);
        }
        // The lanes under the notes: a border drags a lane's height, a name is its menu.
        if let Some(n) = layout.lanes.iter().position(|l| l.border.contains(p)) {
            return self.press_lane_border(p, layout, n);
        }
        if let Some(n) = layout.lanes.iter().position(|l| l.label.contains(p)) {
            return self.press_lane_name(layout, n);
        }
        if let Some(n) = layout.lanes.iter().position(|l| l.rect.contains(p)) {
            return match layout.lanes[n].shows {
                super::LaneShows::Velocity => self.press_velocity(p, layout, &item, mods),
                super::LaneShows::Control(_) => self.press_control(p, layout, n, &item, mods, now),
            };
        }
        if !layout.notes.contains(p) {
            return self.did(places::REST, Kind::Click);
        }
        let hit = self.editor_hit(layout, &item, p);
        // A ghost is empty space; the second press of a double click on one
        // edits its item.
        let ghost = layout.ghosts.iter().rev().find(|(_, r, _)| r.contains(p)).filter(|_| hit.is_none());
        // ⌥ on a note of a channel not shown goes to its channel.
        let other = layout.others.iter().rev().find(|(_, r, _)| r.contains(p)).filter(|_| hit.is_none() && mods.alt);
        if let Some(&(_, _, ch)) = other {
            self.press_on(places::CHANNEL_NOTE);
            self.does(Kind::Click);
            return self.show_channel(id, Some(ch));
        }
        self.press_on(match (&hit, layout.drums, ghost.is_some()) {
            (Some(_), true, _) => places::HIT,
            (Some((_, r)), false, _) if edge_at(layout, *r, p) == Edge::Body => places::NOTE_BODY,
            (Some(_), false, _) => places::NOTE_END,
            (None, false, false) => places::ROLL_EMPTY,
            (None, false, true) => places::ROLL_GHOST,
            (None, true, false) => places::DRUM_EMPTY,
            (None, true, true) => places::DRUM_GHOST,
        });
        // `⌥` as pressed, not REAPER's `⌘` turned into it: the pencil, which takes a note away.
        let pressed_alt = mods.alt;
        // Named, a note may take REAPER's keys as Moody's (`gestures::reaper`).
        let mods = self.hand.mods();
        let erase = pressed_alt && mods.alt && !mods.shift && !mods.command;
        // A ghost goes over to its item, and the press is then one on that note of it
        // (#editor-neighbours): the view stays, so the note is where the ghost was.
        let (id, item, hit) = match ghost {
            Some(&(other, ..)) => {
                self.editor_switch_to(other);
                let Some(next) = self.session.project().item(other).map(|p| p.item.clone()) else { return };
                let hit = self.editor_hit(layout, &next, p);
                (other, next, hit)
            }
            None => (id, item, hit),
        };
        match hit {
            // `⌥` on empty space is the pencil: it draws, in a neighbour's span going over to
            // it first; on a note it takes it away on a click, copies it on a drag, or
            // stretches several by an end.
            None if mods.alt && ghost.is_none() => {
                let item = match self.editor_neighbour_at(layout, &item, p) {
                    Some(next) => {
                        self.editor_switch_to(next.id);
                        next
                    }
                    None => item,
                };
                match layout.drums {
                    true => self.press_paint(p, layout, &item, snap),
                    false => self.press_draw(p, layout, &item, snap),
                }
            }
            None if ghost.is_some() => {}
            Some((n, r)) => self.press_note(p, layout, id, (n, r), mods, erase, now),
            None => {
                let base = self.selected_notes(id).into_iter().collect();
                self.editor.press = EdPress::Band { at: p, base, add: mods.shift || mods.command, moved: false };
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn press_note(
        &mut self,
        p: Pos2,
        layout: &EditorLayout,
        id: ItemId,
        (n, r): (Placed, Rect),
        mods: Modifiers,
        erase: bool,
        now: f64,
    ) {
        // ⇧ double-click: every note of that pitch from this one to the item's end (I-3).
        if self.editor.note_click.second((id, n.index), now) && mods.shift {
            let item = self.session.project().item(id).map(|p| p.item.clone());
            let row = item.map(|item| self.placed_notes(&item)).unwrap_or_default();
            let from = row.into_iter().filter(|m| self.editable(id, m) && m.note.pitch == n.note.pitch && m.note.at >= n.note.at);
            let notes: Vec<usize> = from.map(|m| m.index).collect();
            self.does(Kind::Double);
            self.select_notes(id, notes);
            self.editor.press = EdPress::None;
            return;
        }
        let selected = self.session.view().selection.notes.contains(&(id, n.index));
        let release = match (selected, mods.shift || mods.command) {
            (true, true) if mods.command => Release::Remove,
            // `⇧` adds and never takes out: one that is selected stays so, with the others.
            (true, true) => Release::Keep,
            (true, false) => Release::Only,
            (false, true) => {
                self.session.view_mut().selection.notes.insert((id, n.index));
                Release::Keep
            }
            (false, false) => {
                self.select_notes(id, [n.index]);
                Release::Keep
            }
        };
        let edge = edge_at(layout, r, p);
        self.hear_placed(id, &n, n.note.pitch);
        self.editor.heard = Some(n.note.pitch);
        let which = self.selected_notes(id);
        // Several selected notes stretch together by an end (I-8) with ⌥, as an item's edge
        // does in the timeline; a plain drag resizes each as before.
        let several = which.len() > 1;
        let (edge, stretch) = match (layout.drums, edge) {
            // A hit has no ends to take: with `⌘⌥` the first hit is the start, any other the end.
            (true, _) if several && mods.alt && mods.command => {
                let notes = self.session.project().item(id).and_then(|p| p.item.midi().map(|m| m.clip.clone()));
                let first = notes.and_then(|c| which.iter().filter_map(|n| c.notes.get(*n)).map(|n| n.at).min());
                (if first == Some(n.note.at) { Edge::Start } else { Edge::End }, true)
            }
            (false, Edge::Start | Edge::End) => (edge, several && mods.alt),
            _ => (edge, false),
        };
        // ⇧ on an end strums the chords (#strum); ⇧ on the body still moves.
        let strum = !layout.drums && edge != Edge::Body && mods.shift && !mods.alt;
        self.editor.press =
            EdPress::Notes { at: p, grabbed: n, which, edge, stretch, strum, copy: mods.alt, erase, moved: false, release };
    }

    fn press_draw(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, snap: bool) {
        let Some(pitch) = layout.row_at(p.y).map(|r| r.pitch) else { return };
        let start = self.editor_cell_in(item, layout.time_at(p.x), snap);
        if start < item.start - 1e-9 || start >= item.end() - 1e-9 {
            self.message = "notes are drawn inside an item: trim one to make room".into();
            return;
        }
        self.does(Kind::Click);
        self.editor.press = EdPress::Draw { pitch, start };
        self.hear_note(item.id, pitch, 100, self.writing_channel(item.id) - 1, 0.3);
        self.drag_draw(p, layout, item, snap);
    }

    fn drag_draw(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, snap: bool) {
        let EdPress::Draw { pitch, start } = self.editor.press else { return };
        let grid = self.editor_grid();
        let end = self.editor_place(layout, p.x, snap);
        let beats = (self.beats_in(item, end) - self.beats_in(item, start)).max(grid);
        let beat = self.beats_in(item, start);
        self.editor.label = Some(format!("{} · {}", self.row_name(layout, pitch), self.editor_position(start)));
        self.editor_preview(
            "note.add",
            json!({
                "item": item.id.to_string(), "beat": beat, "pitch": pitch, "beats": beats, "velocity": 100,
                "channel": self.writing_channel(item.id),
            }),
        );
    }

    /// The drum grid's pencil: a press on a line with a hit on it clears hits along the row,
    /// on one without paints them.
    fn press_paint(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, snap: bool) {
        let Some(pitch) = layout.row_at(p.y).map(|r| r.pitch) else { return };
        let erase = !self.hits_at_line(layout, item, pitch, p.x, snap).is_empty();
        self.does(Kind::Click);
        self.editor.press = EdPress::Paint { pitch, erase, beats: Vec::new(), which: Vec::new() };
        if !erase {
            self.hear_note(item.id, pitch, 100, self.writing_channel(item.id) - 1, 0.0);
        }
        self.drag_paint(p, layout, snap);
    }

    /// The heard notes of `pitch` (as before the drag) that start nearer the grid line at `x`
    /// than any other line.
    fn hits_at_line(&self, layout: &EditorLayout, item: &Item, pitch: u8, x: f32, snap: bool) -> Vec<usize> {
        let line = self.editor_line_in(item, layout.time_at(x), snap);
        let (from, to) = if snap {
            let (tempo, half) = (self.tempo(), self.editor_grid() * 0.5);
            let beat = tempo.beat_at(line);
            (tempo.secs_at(beat - half), tempo.secs_at(beat + half))
        } else {
            (line - 4.0 / layout.pps, line + 4.0 / layout.pps)
        };
        let row = self.placed_notes(item).into_iter().filter(|n| self.editable(item.id, n) && n.note.pitch == pitch);
        row.filter(|n| n.on >= from - 1e-6 && n.on < to - 1e-6).map(|n| n.index).collect()
    }

    fn drag_paint(&mut self, p: Pos2, layout: &EditorLayout, snap: bool) {
        // The item edited now: the press may have gone over to a neighbour, after `layout`.
        let (Some(id), EdPress::Paint { pitch, erase, beats, which }) = (self.editor_item().or(layout.item), &self.editor.press)
        else {
            return;
        };
        let (pitch, erase, mut beats, mut which) = (*pitch, *erase, beats.clone(), which.clone());
        let Some(item) = self.editor_rest_item(id) else { return };
        let at = self.editor_line_in(&item, layout.time_at(p.x), snap);
        let inside = at >= item.start - 1e-9 && at < item.end() - 1e-9;
        let first = beats.is_empty() && which.is_empty();
        let hits = self.hits_at_line(layout, &item, pitch, p.x, snap);
        let changed = if erase {
            let new: Vec<usize> = hits.into_iter().filter(|n| !which.contains(n)).collect();
            which.extend(&new);
            !new.is_empty()
        } else {
            let beat = (self.beats_in(&item, at) * 1e6).round() / 1e6;
            let fresh = inside && hits.is_empty() && !beats.contains(&beat);
            if fresh {
                beats.push(beat);
            }
            fresh
        };
        self.editor.label = Some(format!("{} · {}", self.row_name(layout, pitch), self.editor_position(at)));
        self.editor.press = EdPress::Paint { pitch, erase, beats: beats.clone(), which: which.clone() };
        if !changed && !first {
            return;
        }
        let grid = self.editor_grid();
        match erase {
            true if !which.is_empty() => {
                self.editor_preview("note.delete", json!({ "item": id.to_string(), "notes": csv(&which) }));
            }
            false if !beats.is_empty() => self.editor_preview(
                "note.add_many",
                json!({
                    "item": id.to_string(), "beats": beats_csv(&beats), "pitch": pitch, "len": grid, "velocity": 100,
                    "channel": self.writing_channel(id),
                }),
            ),
            _ => {}
        }
    }

    fn press_velocity(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, mods: Modifiers) {
        let selected = self.selected_notes(item.id);
        // The bar nearest the pointer, a selected one first where two are as near.
        let near = layout.bars.iter().filter(|(_, r)| (r.center().x - p.x).abs() <= 4.0);
        let pick = near.min_by(|(a, ra), (b, rb)| {
            let key = |n: &usize, r: &Rect| (!selected.contains(n), (r.center().x - p.x).abs());
            key(a, ra).partial_cmp(&key(b, rb)).unwrap_or(std::cmp::Ordering::Equal)
        });
        let Some((n, _)) = pick.copied() else { return self.press_on(places::VELOCITY_LANE) };
        self.did(places::VELOCITY_BAR, Kind::Click);
        let which = if selected.contains(&n) && selected.len() > 1 {
            selected
        } else {
            self.select_notes(item.id, [n]);
            vec![n]
        };
        let base = item.midi().and_then(|m| m.clip.notes.get(n)).map_or(100, |note| note.vel);
        // ⌥ tilts several (I-9); notes that start together have nothing to tilt between.
        let tilt = mods.alt && lean_of(item, &which, n).is_some();
        self.editor.press = EdPress::Velocity { grabbed: n, base, which, tilt };
        self.drag_velocity(p, layout);
    }

    fn drag_velocity(&mut self, p: Pos2, layout: &EditorLayout) {
        let (Some(id), EdPress::Velocity { grabbed, base, which, tilt }) = (layout.item, &self.editor.press) else { return };
        let v = velocity_at(layout, p.y);
        let notes = csv(which);
        let lean = self.editor_rest_item(id).and_then(|item| lean_of(&item, which, *grabbed)).filter(|_| *tilt);
        if let Some(lean) = lean {
            // The bar taken follows the pointer; one near the middle, which a tilt hardly
            // moves, tilts as one a quarter of the way out would.
            let lean = if lean.abs() < 0.25 { 0.25f64.copysign(lean) } else { lean };
            let by = ((v as f64 - *base as f64) / lean).round().clamp(-126.0, 126.0);
            self.editor.label = Some(format!("Tilt {by:+}"));
            return self.editor_preview("note.tilt_velocity", json!({ "item": id.to_string(), "notes": notes, "by": by }));
        }
        let args = match which.len() {
            1 => json!({ "item": id.to_string(), "notes": grabbed.to_string(), "velocity": v }),
            _ => json!({ "item": id.to_string(), "notes": notes, "by": v as i64 - *base as i64 }),
        };
        self.editor.label = Some(format!("Velocity {v}"));
        self.editor_preview("note.set_velocity", args);
    }

    /// The press has become a drag: said once, with the keys down as it starts.
    pub(super) fn editor_drags(&mut self) {
        if !self.hand.claimed().iter().any(|(kind, _)| *kind == Kind::Drag) {
            self.does_live(Kind::Drag, CMD);
        }
    }

    /// `moved`: the pointer moved this frame, after the press.
    fn editor_drag(&mut self, p: Pos2, layout: &EditorLayout, mods: Modifiers, moved: bool) {
        let snap = self.snaps(mods.command);
        let Some(id) = layout.item else { return };
        if moved && matches!(self.editor.press, EdPress::Draw { .. } | EdPress::Paint { .. } | EdPress::Velocity { .. }) {
            self.editor_drags();
        }
        match &mut self.editor.press {
            EdPress::None => {}
            EdPress::Ruler => {
                let at = self.editor_place(layout, p.x, snap);
                if at != self.cursor() {
                    self.editor_drags();
                    self.act("cursor.set", json!({ "seconds": at }));
                }
            }
            EdPress::Band { at, base, add, moved } => {
                let started = !*moved && (p - *at).length() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let band = Rect::from_two_pos(*at, p);
                let mut notes: BTreeSet<usize> = if *add { base.clone() } else { BTreeSet::new() };
                notes.extend(layout.notes_at.iter().filter(|(_, r)| r.intersects(band)).map(|(n, _)| *n));
                if started {
                    self.does(Kind::Drag);
                }
                self.select_notes(id, notes);
            }
            EdPress::Notes { .. } => self.drag_notes(p, layout, id, snap),
            EdPress::Draw { .. } => {
                if let Some(item) = self.editor_rest_item(id) {
                    self.drag_draw(p, layout, &item, snap);
                }
            }
            EdPress::Paint { .. } => self.drag_paint(p, layout, snap),
            EdPress::Velocity { .. } => self.drag_velocity(p, layout),
            EdPress::DrumRow { .. } => self.drag_drum_row(p, layout),
            EdPress::ControlMove { .. }
            | EdPress::ControlBand { .. }
            | EdPress::ControlDraw { .. }
            | EdPress::ControlErase { .. } => self.drag_control(p, layout, mods),
            EdPress::LaneHeight { .. } => self.drag_lane_border(p, layout),
            EdPress::PitchMove { .. } => self.pitch_drag(p, layout, mods.command, mods.shift),
            EdPress::PitchBand { .. } => self.pitch_band(p, layout),
            EdPress::PitchEnd { .. } => self.pitch_end_drag(p, mods.shift),
            EdPress::PitchFormant { .. } => self.pitch_formant_drag(p, mods.shift),
            EdPress::PitchCut { .. } | EdPress::PitchStretch { .. } => self.pitch_cut_drag(p, layout, snap),
            EdPress::WaveHandle { .. } => self.wave_handle_drag(p, layout),
            EdPress::Warp { .. } => self.wave_warp_drag(p, layout, snap),
            EdPress::GainMove { .. } | EdPress::GainDraw { .. } | EdPress::GainErase { .. } | EdPress::Stretch { .. } => {
                self.wave_drag(p, layout, moved, mods.shift)
            }
            EdPress::ItemEnd { at, right, edges, moved } => {
                let started = !*moved && (p.x - at.x).abs() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let (right, (start, end), at) = (*right, *edges, *at);
                if started {
                    self.does_live(Kind::Drag, CMD);
                }
                let dt = layout.time_at(p.x) - layout.time_at(at.x);
                let to = self.editor_place_end(layout, if right { end } else { start } + dt, snap);
                // Within the item's own limits, so that the label says where the edge is.
                let least = moody_model::MIN_ITEM_LEN;
                let to = if right { to.max(start + least) } else { to.min(end - least) };
                self.editor.label = Some(format!("{} · {}", if right { "End" } else { "Start" }, self.editor_position(to)));
                let args = if right { json!({ "end": to - end }) } else { json!({ "start": to - start }) };
                self.editor_preview("item.trim_by", args);
            }
        }
    }

    fn drag_notes(&mut self, p: Pos2, layout: &EditorLayout, id: ItemId, snap: bool) {
        let EdPress::Notes { at, grabbed, which, edge, stretch, strum, copy, moved, .. } = &mut self.editor.press else {
            return;
        };
        let started = !*moved && (p - *at).length() > 3.0;
        *moved |= started;
        if !*moved {
            return;
        }
        let (at, grabbed, which, edge, stretch, strum, copy) = (*at, *grabbed, which.clone(), *edge, *stretch, *strum, *copy);
        if started {
            self.does_live(Kind::Drag, CMD);
        }
        let Some(item) = self.editor_rest_item(id) else { return };
        if stretch {
            return self.stretch_notes(p, layout, &item, (at, grabbed, edge), &which, snap);
        }
        if strum {
            return self.strum_notes(p, &item, (at, grabbed, edge), &which);
        }
        let dt = layout.time_at(p.x) - layout.time_at(at.x);
        let notes = csv(&which);
        let tempo = self.tempo();
        let beats = |a: f64, b: f64| tempo.beat_at(b) - tempo.beat_at(a);
        match edge {
            Edge::Body => {
                let on = self.place_on(grabbed.on + dt, snap, self.editor_grid());
                let up = self.pitch_moved(layout, &item, &which, grabbed.note.pitch, at, p);
                let pitch = (grabbed.note.pitch as i64 + up) as u8;
                if self.editor.heard != Some(pitch) {
                    self.editor.heard = Some(pitch);
                    self.hear_placed(id, &grabbed, pitch);
                }
                self.editor.label = Some(format!("{} · {}", self.row_name(layout, pitch), self.editor_position(on)));
                let action = if copy { "note.duplicate_to" } else { "note.move" };
                let args = json!({ "item": id.to_string(), "notes": notes, "beats": beats(grabbed.on, on), "pitch": up });
                self.editor_preview(action, args);
            }
            Edge::Start => {
                let on = self.place_on(grabbed.on + dt, snap, self.editor_grid()).min(grabbed.off);
                self.editor.label = Some(format!("{} · {}", pitch_name(grabbed.note.pitch), self.editor_position(on)));
                let args = json!({ "item": id.to_string(), "notes": notes, "start": beats(grabbed.on, on) });
                self.editor_preview("note.resize", args);
            }
            Edge::End => {
                let off = self.place_on(grabbed.off + dt, snap, self.editor_grid()).max(grabbed.on);
                self.editor.label = Some(format!("{} · {}", pitch_name(grabbed.note.pitch), self.editor_position(off)));
                let args = json!({ "item": id.to_string(), "notes": notes, "end": beats(grabbed.off, off) });
                self.editor_preview("note.resize", args);
            }
        }
    }

    /// Several notes stretched together (I-8): the end taken (`at`, of the note `grabbed`)
    /// follows the pointer on the grid, the other end of the selection stays where it is,
    /// and the notes' starts and lengths scale between.
    fn stretch_notes(
        &mut self,
        p: Pos2,
        layout: &EditorLayout,
        item: &Item,
        (at, grabbed, edge): (Pos2, Placed, Edge),
        which: &[usize],
        snap: bool,
    ) {
        let Some(midi) = item.midi() else { return };
        let tempo = self.tempo();
        let secs = |tick: i64| midi.secs_of(item.start, tick as f64, &tempo);
        let notes = || which.iter().filter_map(|n| midi.clip.notes.get(*n));
        // A hit's start stands for it: its length is not shown.
        let end = |n: &Note| if layout.drums { n.at } else { n.end() };
        let (anchor, taken) = match edge {
            Edge::Start => (notes().map(end).max(), grabbed.note.at),
            _ => (notes().map(|n| n.at).min(), end(&grabbed.note)),
        };
        let Some(anchor) = anchor.filter(|a| *a != taken) else { return };
        let (anchor, taken) = (secs(anchor), secs(taken));
        let to = self.place_on(taken + layout.time_at(p.x) - layout.time_at(at.x), snap, self.editor_grid());
        let beats = |a: f64, b: f64| tempo.beat_at(b) - tempo.beat_at(a);
        // Never through the anchor, nor to nothing.
        let factor = (beats(anchor, to) / beats(anchor, taken)).clamp(1.0 / 64.0, 64.0);
        self.editor.label = Some(format!("×{factor:.2} · {}", self.editor_position(to)));
        self.editor.anchor = Some(anchor);
        let anchor = self.beats_in(item, anchor);
        let args = json!({ "item": item.id.to_string(), "notes": csv(which), "factor": factor, "anchor": anchor });
        self.editor_preview("note.stretch", args);
    }

    /// The selection's chords strummed by the end taken (#strum): 2 ms a point at any zoom,
    /// right low to high, left high to low, added to the strum each chord had at the press.
    /// Not snapped: a strum is milliseconds.
    fn strum_notes(&mut self, p: Pos2, item: &Item, (at, grabbed, edge): (Pos2, Placed, Edge), which: &[usize]) {
        let Some(midi) = item.midi() else { return };
        let tempo = self.tempo();
        let ends = edge == Edge::End;
        let secs = (p.x - at.x) as f64 * STRUM_SECS_PER_POINT;
        let by = tempo.beat_at(grabbed.on + secs) - tempo.beat_at(grabbed.on);
        // The label: the strum of the pressed note's chord, as it will be.
        let clip = &midi.clip;
        let chord = clip.chords(which.iter().copied()).into_iter().find(|c| c.contains(&grabbed.index));
        if let Some(chord) = &chord {
            let (from, now) = clip.strum(chord, ends);
            let secs_at = |tick: i64| midi.secs_of(item.start, tick as f64, &tempo);
            let mut to = (secs_at(from + now.abs()) - secs_at(from)) * now.signum() as f64 + secs;
            if !ends {
                let end = chord.iter().map(|n| clip.notes[*n].end()).min().unwrap_or(0) - PPQ / 16;
                let room = (secs_at(end) - secs_at(from)).max(0.0);
                to = to.clamp(-room, room);
            }
            let ms = (to.abs() * 1000.0).round();
            self.editor.label = Some(match (ms, to > 0.0) {
                (0.0, _) => "Together".to_string(),
                (_, true) => format!("Strum low to high · {ms} ms"),
                (_, false) => format!("Strum high to low · {ms} ms"),
            });
        }
        let args = json!({ "item": item.id.to_string(), "notes": csv(which), "by": by, "ends": ends });
        self.editor_preview("note.strum", args);
    }

    /// How many semitones a drag from `at` to `p` moves notes whose grabbed one is on
    /// `pitch`: rows in the piano roll, from one drum's row to another's in the drum grid;
    /// never so far that one of `which` would pass the highest or lowest pitch.
    fn pitch_moved(&self, layout: &EditorLayout, item: &Item, which: &[usize], pitch: u8, at: Pos2, p: Pos2) -> i64 {
        let up = if layout.drums {
            layout.row_at(p.y).map_or(0, |r| r.pitch as i64 - pitch as i64)
        } else {
            ((at.y - p.y) / layout.row_h).round() as i64
        };
        let pitches: Vec<i64> =
            which.iter().filter_map(|n| item.midi().and_then(|m| m.clip.notes.get(*n)).map(|note| note.pitch as i64)).collect();
        let (lo, hi) = (pitches.iter().min().copied().unwrap_or(0), pitches.iter().max().copied().unwrap_or(127));
        up.clamp(-lo, 127 - hi)
    }

    fn editor_release(&mut self, layout: &EditorLayout, mods: Modifiers) {
        let press = std::mem::replace(&mut self.editor.press, EdPress::None);
        self.editor.label = None;
        self.editor.anchor = None;
        let Some(id) = layout.item else { return };
        self.wave_release(&press, layout, mods);
        self.release_control(&press, id);
        // Let go where it was pressed: a click of the place.
        match press {
            EdPress::Notes { moved: false, .. }
            | EdPress::Band { moved: false, .. }
            | EdPress::ItemEnd { moved: false, .. }
            | EdPress::DrumRow { moved: false, double: false, .. } => self.does(Kind::Click),
            EdPress::DrumRow { pitch, double: true, .. } => self.drum_row_double(pitch),
            EdPress::DrumRow { pitch, to: Some(to), .. } => {
                let from = self.drum_map_of(id).and_then(|m| m.notes.iter().position(|(p, _)| *p == pitch));
                if from.is_some_and(|from| from != to) {
                    self.editor_command(super::MOVE_ROW, &json!({ "row": pitch.to_string(), "to": to }));
                }
            }
            _ => {}
        }
        match press {
            // `⌥`-click: the note goes.
            EdPress::Notes { moved: false, erase: true, grabbed, .. } => {
                self.act("note.delete", json!({ "item": id.to_string(), "notes": grabbed.index.to_string() }));
            }
            EdPress::Notes { moved: false, release, grabbed, .. } => match release {
                Release::Only => self.select_notes(id, [grabbed.index]),
                Release::Remove => _ = self.session.view_mut().selection.notes.remove(&(id, grabbed.index)),
                Release::Keep => {}
            },
            // A click on empty space lets go of the notes and places the playhead there.
            EdPress::Band { moved: false, at, .. } => {
                self.session.view_mut().selection.notes.retain(|(i, _)| *i != id);
                self.act("cursor.set", json!({ "seconds": self.editor_place(layout, at.x, self.snaps(mods.command)) }));
            }
            // A click on an end in the ruler is still a click on the ruler.
            EdPress::ItemEnd { moved: false, at, .. } if layout.ruler.contains(at) => {
                self.act("cursor.set", json!({ "seconds": self.editor_place(layout, at.x, self.snaps(mods.command)) }));
            }
            _ => {}
        }
        if self.session.previewing() {
            self.session.commit_preview();
        }
    }

    /// The wheel and pinch over the editor, as over the timeline (DESIGN §4): scroll in
    /// both axes (rows a whole row at a time), `⇧` turns a wheel sideways, `⌘` zooms time
    /// at the pointer, `⌥⌘` (or `⌥` pinch) zooms the rows' height.
    fn editor_wheel(&mut self, events: &[egui::Event], layout: &EditorLayout, p: Pos2, mods: Modifiers) {
        let mut changed = false;
        for event in events {
            match event {
                egui::Event::Zoom(z) => {
                    self.did(places::ANYWHERE, Kind::Pinch);
                    changed |= match mods.alt {
                        true if layout.waveform() => self.zoom_wave(*z),
                        true => self.zoom_rows(layout, *z, p.y),
                        false => self.zoom_editor_time(layout, *z as f64, p.x),
                    };
                }
                egui::Event::MouseWheel { unit, delta, modifiers, .. } => {
                    self.did(places::ANYWHERE, Kind::Wheel);
                    let d = match unit {
                        egui::MouseWheelUnit::Point => *delta,
                        egui::MouseWheelUnit::Line => *delta * 40.0,
                        egui::MouseWheelUnit::Page => *delta * 400.0,
                    };
                    if modifiers.command {
                        let f = self.wheel_zoom(d, modifiers.alt);
                        changed |= match modifiers.alt {
                            true if layout.waveform() => self.zoom_wave(f),
                            true => self.zoom_rows(layout, f, p.y),
                            false => self.zoom_editor_time(layout, f as f64, p.x),
                        };
                    } else {
                        // The Waveform view has no rows: up and down is time there, as with ⇧.
                        let sideways = modifiers.shift || layout.waveform();
                        let d = if sideways && d.x == 0.0 { egui::vec2(d.y, 0.0) } else { d };
                        self.editor.scroll_t = (self.editor.scroll_t - d.x as f64 / self.editor.pps).max(0.0);
                        self.editor.top -= d.y / layout.row_h;
                        self.editor.scrolled |= d.x != 0.0;
                        changed = true;
                    }
                }
                _ => {}
            }
        }
        if changed {
            self.editor.top = self.editor.top.clamp(0.0, layout.most_top());
        }
    }

    fn zoom_editor_time(&mut self, layout: &EditorLayout, factor: f64, x: f32) -> bool {
        let anchor = (x - layout.notes.left() - layout.lead) as f64;
        let t = self.editor.scroll_t + anchor / self.editor.pps;
        self.editor.pps = (self.editor.pps * factor).clamp(super::MIN_PPS, layout.max_pps);
        self.editor.scroll_t = (t - anchor / self.editor.pps).max(0.0);
        self.editor.scrolled = true;
        true
    }

    /// Zooms the rows' height, keeping the row under `y` where it is.
    pub(super) fn zoom_rows(&mut self, layout: &EditorLayout, factor: f32, y: f32) -> bool {
        let down = (y - layout.notes.top()).max(0.0);
        let row = layout.top + down / layout.row_h;
        let h = (layout.row_h * factor).clamp(super::MIN_ROW, super::MAX_ROW);
        if layout.drums {
            self.editor.drum_row = h;
        } else {
            self.editor.piano_row = h;
        }
        self.editor.top = (row - down / h).max(0.0);
        true
    }

    /// A drag of a drum's name: once past 3 points, the place in the map it would go to.
    fn drag_drum_row(&mut self, p: Pos2, layout: &EditorLayout) {
        let EdPress::DrumRow { pitch, at, moved, double: false, .. } = self.editor.press else { return };
        let started = !moved && (p.y - at.y).abs() > 3.0;
        if !moved && !started {
            return;
        }
        let Some(id) = layout.item else { return };
        let rows = self.drum_map_of(id).map_or(0, |m| m.notes.len());
        let mapped = self.drum_map_of(id).is_some_and(|m| m.name_of(pitch).is_some());
        if started {
            self.does(Kind::Drag);
            if !mapped {
                self.message = "a pitch the map leaves out has no row to move: double-click its name to add it".into();
            }
        }
        let place = ((p.y - layout.notes.top()) / layout.row_h + layout.top).floor().max(0.0) as usize;
        let to = (mapped && rows > 0).then(|| place.min(rows - 1));
        self.editor.press = EdPress::DrumRow { pitch, at, moved: true, to, double: false };
        self.editor.label = to.map(|to| format!("{} · row {}", self.row_name(layout, pitch), to + 1));
    }

    /// A double click on a drum's name: renames its row in place, or adds a pitch the map
    /// leaves out to it and asks for its name.
    fn drum_row_double(&mut self, pitch: u8) {
        self.editor.press = EdPress::None;
        let Some(id) = self.editor_item() else { return };
        match self.drum_map_of(id).is_some_and(|m| m.name_of(pitch).is_some()) {
            true => self.start_row_rename(pitch),
            false => self.editor_command(super::ADD_ROW, &json!({ "pitch": pitch.to_string(), "name": "" })),
        }
    }
}
