//! The Editor (I-1, I-2, I-3), in the lower zone (`⌘2`, DESIGN §3, §10): the notes of one
//! MIDI item, as a piano roll or, for a track that names a drum map, as a drum grid; or an
//! audio item's sound and gain line, in the Waveform view (16a, `wave.rs`).
//!
//! It edits the selected MIDI item; with several selected, the one it was opened on or
//! clicked last, else the earliest. Time runs as in the timeline (seconds on screen, the
//! project's bars, beats and snap grid, `⌘` suspending snap) with a zoom and scroll of its
//! own; pitches (or drums) are rows, scrolled by points. Every gesture is one
//! of the core's note actions, previewed while it is dragged so that it is seen and heard,
//! and one undo step when let go.
//!
//! `mod.rs` is what the editor shows and where (`EditorLayout`), `press.rs` the pointer,
//! `draw.rs` the drawing; `wave.rs` all three for an audio item.

mod channel;
mod draw;
mod follow;
mod grid;
mod lane;
mod maps;
mod pitch;
mod pitch_cuts;
mod pitch_ends;
mod pitch_formant;
mod pitch_head;
mod press;
mod step;
mod trackpad;
mod wave;
mod wave_handles;

pub(crate) use channel::{CHANNEL, FAINT, NEXT as NEXT_CHANNEL, PREVIOUS as PREVIOUS_CHANNEL};
pub(crate) use draw::pointer_label;
pub(crate) use follow::kit_pairs;
pub use follow::{Dot, FollowLayout};
pub(crate) use grid::{DIVISION, GRID, Grid, TUPLET};
pub(crate) use lane::{ADD_LANE, LANE, REMOVE_LANE, RENAME_LANE, lanes_for_view, lanes_from_view};
pub use lane::{ControlLane, EditorLane, Lane, LaneShows};
pub(crate) use maps::{
    ADD_ROW, COPY as MAP_COPY, DELETE as MAP_DELETE, FROM_NOTES as MAP_FROM_NOTES, MOVE_ROW, REMOVE_ROW, RENAME as MAP_RENAME,
    RENAME_ROW, SET_PITCH,
};
pub use pitch::{Found, PitchLayout, note_label};
pub use pitch_cuts::PitchCut;
pub use pitch_ends::NoteEnd;
pub use pitch_formant::FormantHandle;
pub use pitch_head::PitchButton;
pub(crate) use step::TOGGLE as TOGGLE_STEP;
pub use trackpad::TrackpadLayout;
pub(crate) use trackpad::{
    HELD as TRACKPAD_HELD, LAYOUT as TRACKPAD_LAYOUT, MOVES as TRACKPAD_MOVES, OCTAVE as TRACKPAD_OCTAVE, PLAY as TRACKPAD_PLAY,
    SET_PAD as TRACKPAD_SET_PAD, SET_PADS as TRACKPAD_SET_PADS, VIEW as TRACKPAD_VIEW,
};
pub use wave::{AudioView, WaveLayout};
pub use wave_handles::{Handles, WaveHandle};

use crate::app::App;
use crate::drummap::{DrumMap, DrumMaps, GENERAL_MIDI};
use crate::panel::{self, DoubleClick, Lower};
use eframe::egui::{self, Painter, Pos2, Rect, pos2, vec2};
use moody_model::{Item, ItemId, Key, Midi, Note, Scale, SourceId, TrackId};
use press::EdPress;
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const HEAD_H: f32 = panel::LINE_H;
const RULER_H: f32 = 16.0;
const GAP: f32 = 4.0;
/// The keyboard's width, and the drum names'.
const KEYS_W: f32 = 46.0;
const NAMES_W: f32 = 108.0;
/// How tall a row is until zoomed, and at least and at most.
const PIANO_ROW: f32 = 10.0;
const DRUM_ROW: f32 = 18.0;
const MIN_ROW: f32 = 6.0;
const MAX_ROW: f32 = 36.0;
/// How far time zooms in and out, points per second.
const MIN_PPS: f64 = 4.0;
const MAX_PPS: f64 = 4000.0;
/// The note actions whose keys are the timeline's while no note is selected.
/// The Editor's commands of the item it shows (REAPER's MIDI editor's keys).
pub(crate) const INSERT_NOTE: &str = "editor.insert_note";
pub(crate) const INVERT: &str = "editor.invert_selection";
pub(crate) const TO_ITEM: &str = "editor.to_item";
pub(crate) const ZOOM_PITCH: &str = "editor.zoom_pitch";
pub(crate) const NEXT_ITEM: &str = "editor.next_item";
pub(crate) const PREVIOUS_ITEM: &str = "editor.previous_item";
/// Those whose keys stay the timeline's while the Editor has no MIDI item.
const OF_THE_ITEM: [&str; 6] = [INSERT_NOTE, INVERT, TO_ITEM, ZOOM_PITCH, NEXT_ITEM, PREVIOUS_ITEM];

const ON_NOTES: [&str; 6] = ["note.cut", "note.copy", "note.duplicate", "note.split", "note.glue", "note.toggle_mute"];
/// What splitting says in the drum grid.
pub(crate) const NO_HIT_SPLIT: &str = "hits have no length to split: the drum grid shows where they start";
/// The quantize strengths the head offers, percent; any other is the palette's.
const STRENGTHS: [u32; 3] = [100, 75, 50];

/// The editor's own state: what it edits, its view and the gesture in progress.
pub(crate) struct EditorPanel {
    /// The item it edits, kept while that item (or one of its notes) is selected.
    item: Option<ItemId>,
    /// The item the view was last fitted to: another one is fitted when it comes.
    fitted: Option<ItemId>,
    /// Whether the rows were last fitted as a drum grid.
    fitted_drums: bool,
    pps: f64,
    scroll_t: f64,
    /// Row heights of the piano roll and of the drum grid, each zoomed on its own.
    piano_row: f32,
    drum_row: f32,
    /// How many rows are scrolled above the top of the notes, a fraction for one cut by it.
    top: f32,
    /// The last press was in the editor: keys go to it (`Context::MidiEditor`).
    pub focused: bool,
    press: EdPress,
    /// The note last pressed, for `⇧` double-click (I-3).
    note_click: DoubleClick<(ItemId, usize)>,
    /// The last press on a controller event, and on a lane off its events, for a double click.
    control_click: DoubleClick<(ItemId, usize)>,
    lane_click: DoubleClick<(ItemId, usize)>,
    /// A controller event's value being typed beside its dot (`lane.rs`).
    pub(crate) typing: Option<lane::ValueTyping>,
    /// The item last clicked in the timeline, for a double click that opens it here.
    pub item_click: DoubleClick<ItemId>,
    /// How strongly the head's Quantize moves notes, percent.
    strength: u32,
    /// The grid chosen by hand, or following the zoom (`grid.rs`). Kept with the view.
    pub grid: Grid,
    /// The playhead's time, whether it played and `App::sought` last frame: what tells a
    /// playhead the user moved from one that plays on.
    last: Option<(f64, bool, u64)>,
    /// Whether the view pages to the playhead; off once it is scrolled out of sight.
    follow: bool,
    /// The user scrolled or zoomed along the time this frame.
    pub(super) scrolled: bool,
    /// The view under a press: held against paging, scrolled at the sides by a drag of notes.
    view: crate::timeline::DragView,
    /// A page that a press held back: made once the press is let go.
    owed: bool,
    /// What a drag says while it is held: the pitch and where, or a velocity.
    label: Option<String>,
    /// While several notes are stretched: the time that stays in place, drawn as a line.
    anchor: Option<f64>,
    /// The key's chooser is open under its button.
    key_menu: bool,
    /// The pitch a drag of notes last sounded: another one is heard when it gets there.
    heard: Option<u8>,
    /// The pitches sounded of late, the latest last: what `hear_note` gave the engine.
    sounded: Vec<u8>,
    pub maps: DrumMaps,
    /// The changes to drum maps' files in the history, by the number the session gave each.
    pub(crate) map_steps: HashMap<u64, maps::MapStep>,
    /// The last press on a drum's name, for a double click.
    row_click: DoubleClick<u8>,
    /// The channel shown of each item that shows one, counted from 0 (`channel.rs`); the
    /// others show all. Kept with the view.
    pub channels: HashMap<ItemId, u8>,
    /// The notes of the other channels are drawn faintly behind. Kept with the view.
    pub channel_ghosts: bool,
    /// The lanes under the notes, per track: velocity alone until chosen (`lane.rs`).
    /// Kept with the view.
    pub lanes: HashMap<TrackId, Vec<Lane>>,
    /// The tracks whose audio items open in the Pitch view (16a); the others in Waveform.
    /// Kept with the view.
    pub pitch: BTreeSet<TrackId>,
    /// How many times its level the waveform is drawn (D-14's display scale): how it is
    /// drawn, never what is heard.
    wave_zoom: f32,
    /// The stretch of time selected in the Waveform view, on the item it was selected on.
    stretch: Option<(ItemId, f64, f64)>,
    /// The gain points selected in the Waveform view, on the item they were selected on, by
    /// their source second: a point moves only up and down, so it keeps it, and a point drawn
    /// over or erased is let go of by itself.
    gain_sel: Option<(ItemId, Vec<f64>)>,
    /// The pitch of each file found so far, and what the Pitch view shows of it (16a).
    pub(crate) pitches: HashMap<SourceId, Arc<moody_analysis::Pitch>>,
    pub(crate) found: HashMap<SourceId, Arc<Found>>,
    /// The notes selected in the Pitch view, on the item they were selected on.
    pitch_sel: Option<(ItemId, BTreeSet<usize>)>,
    /// The item whose rows were last fitted to its notes found.
    pitch_fitted: Option<ItemId>,
    /// The last press on a cut in the Pitch view, for a double click.
    cut_click: DoubleClick<pitch_cuts::CutClick>,
    /// The last press on an ends' handle, for a double click.
    end_click: DoubleClick<(ItemId, usize, NoteEnd)>,
    /// The last press on a formant handle, for a double click.
    formant_click: DoubleClick<(ItemId, usize)>,
    /// The last press on a handle of the Waveform view, for a double click.
    handle_click: DoubleClick<(ItemId, WaveHandle)>,
    /// The Pitch view draws the item's sound behind the notes (its Wave chip); kept with the view.
    pub(crate) wave: bool,
    /// The amounts the Pitch view's head acts at, percent: Correct's strength, Vibrato's
    /// and the Ends'.
    correct_q: u32,
    vibrato_q: u32,
    ends_q: u32,
    /// The Pitch view's item as its edits make it: its own notes (cut and joined) and the
    /// shift it is heard with.
    shown: Option<pitch::Shown>,
    /// The project's revision the tuned items were last looked for at, and the files of
    /// those whose pitch is still to be asked for: they are heard as sung until it is in.
    tuned_rev: Option<u64>,
    tuned: BTreeSet<SourceId>,
    /// Step input while it is on (`step.rs`).
    pub(crate) step: Option<step::StepInput>,
    /// The tracks whose parts that follow are shown in the Drum grid; the others in the
    /// Follow view (16b). Kept with the view.
    pub grid_parts: BTreeSet<TrackId>,
    /// The section chosen on a part's pad (`follow.rs`), on the part it was chosen on.
    follow_section: Option<(ItemId, Option<moody_model::SectionId>)>,
    follow_drag: Option<follow::FollowDrag>,
    /// The drag has a preview going: once it has none, Escape took it back.
    follow_live: bool,
    /// The last press on the Follow groove and on the pad, for a double click.
    tight_click: DoubleClick<()>,
    pad_click: DoubleClick<ItemId>,
    /// The Trackpad view (`trackpad.rs`).
    pub(crate) trackpad: trackpad::TrackpadView,
}

impl Default for EditorPanel {
    fn default() -> Self {
        EditorPanel {
            item: None,
            fitted: None,
            fitted_drums: false,
            pps: 100.0,
            scroll_t: 0.0,
            piano_row: PIANO_ROW,
            drum_row: DRUM_ROW,
            top: 0.0,
            focused: false,
            press: EdPress::None,
            note_click: DoubleClick::default(),
            control_click: DoubleClick::default(),
            lane_click: DoubleClick::default(),
            typing: None,
            item_click: DoubleClick::default(),
            strength: 100,
            grid: Grid::default(),
            last: None,
            follow: true,
            scrolled: false,
            view: Default::default(),
            owed: false,
            label: None,
            anchor: None,
            key_menu: false,
            heard: None,
            sounded: Vec::new(),
            maps: DrumMaps::default(),
            map_steps: HashMap::new(),
            row_click: DoubleClick::default(),
            channels: HashMap::new(),
            channel_ghosts: true,
            lanes: HashMap::new(),
            pitch: BTreeSet::new(),
            wave_zoom: 1.0,
            stretch: None,
            gain_sel: None,
            pitches: HashMap::new(),
            found: HashMap::new(),
            pitch_sel: None,
            pitch_fitted: None,
            end_click: DoubleClick::default(),
            formant_click: DoubleClick::default(),
            handle_click: DoubleClick::default(),
            cut_click: DoubleClick::default(),
            wave: true,
            correct_q: 100,
            vibrato_q: 50,
            ends_q: 50,
            shown: None,
            tuned_rev: None,
            tuned: BTreeSet::new(),
            step: None,
            grid_parts: BTreeSet::new(),
            follow_section: None,
            follow_drag: None,
            follow_live: false,
            tight_click: DoubleClick::default(),
            pad_click: DoubleClick::default(),
            trackpad: Default::default(),
        }
    }
}

/// A row of the editor as shown: a pitch, its name (a key's "C4" or a drum's "Kick"), and
/// where it is across the keys and the notes.
#[derive(Clone, Debug)]
pub struct EditorRow {
    pub pitch: u8,
    pub name: String,
    /// A black key's row (the piano roll only).
    pub black: bool,
    /// Its part of the keyboard or of the names.
    pub key: Rect,
    /// Its part of the notes.
    pub lane: Rect,
}

/// The key's chooser, open under its button: no key, the twelve roots, the scales.
#[derive(Clone, Debug)]
pub struct KeyMenu {
    pub frame: Rect,
    pub none: Rect,
    pub roots: Vec<(u8, Rect)>,
    pub scales: Vec<(Scale, Rect)>,
}

/// Where the editor's parts are, for drawing, the pointer and tests.
#[derive(Clone, Debug)]
pub struct EditorLayout {
    pub zone: Rect,
    pub grip: Rect,
    /// The cross at the end of its line.
    /// The button before the cross: into a window of its own, or back.
    pub window: Rect,
    pub close: Rect,
    /// The item edited, if one is.
    pub item: Option<ItemId>,
    /// It shows a drum grid rather than a piano roll.
    pub drums: bool,
    /// The head's buttons: the Follow view (of a part that follows), the piano roll and the
    /// drum grid, the maps to choose from (while the drum grid is shown), Quantize and its strengths.
    pub follow_view: Option<Rect>,
    pub piano: Option<Rect>,
    pub grid: Option<Rect>,
    /// The drum map's name, a menu (in the drum grid only).
    pub map_button: Option<Rect>,
    /// The Grid button, which opens the grid's menu (`grid.rs`).
    pub grid_choice: Option<Rect>,
    /// The channel button, and the channel it shows (counted from 0; None for all).
    pub channel_button: Option<Rect>,
    pub channel: Option<u8>,
    pub quantize: Option<Rect>,
    pub strengths: Vec<(u32, Rect)>,
    /// Step input's button, lit while it is on.
    pub step: Option<Rect>,
    /// The Trackpad button (in the drum grid), and with its view on Fingers play and Set
    /// pads; the view itself, left of the grid.
    pub trackpad_button: Option<Rect>,
    pub trackpad_play: Option<Rect>,
    pub trackpad_set: Option<Rect>,
    pub trackpad: Option<TrackpadLayout>,
    /// The key in force at the playhead, which the keyboard shows and the chooser changes
    /// (a drum grid has none); the changes of key by when they start, which the rows and
    /// notes are marked by; the key's button in the head, and its chooser while it is open.
    pub key: Option<Key>,
    pub key_changes: Vec<(f64, Key)>,
    pub key_button: Option<Rect>,
    pub key_menu: Option<KeyMenu>,
    pub ruler: Rect,
    /// The keyboard, or the drums' names.
    pub keys: Rect,
    pub notes: Rect,
    /// The Waveform view's own parts, when the item is audio: then `keys` is its level
    /// scale, `notes` its waveform and there are no rows and no velocity lane.
    pub audio: Option<WaveLayout>,
    /// How far time zooms in, points a second: far enough for an audio item's samples.
    pub max_pps: f64,
    /// The lanes under the notes, top to bottom: velocity or a controller each (`lane.rs`).
    pub lanes: Vec<EditorLane>,
    /// The lane that shows velocity, `Rect::NOTHING` while none does.
    pub velocity: Rect,
    /// The rows in sight, top to bottom, those at the edges cut by them.
    pub rows: Vec<EditorRow>,
    /// How many rows there are in all, and how many are scrolled above the top: a fraction
    /// for the one the top cuts.
    pub total_rows: usize,
    pub top: f32,
    pub row_h: f32,
    pub pps: f64,
    /// The time at the notes' left edge, or `lead` right of it.
    pub scroll_t: f64,
    /// Room left of `scroll_t` in the drum grid: a hit at the very start is whole in it.
    pub lead: f32,
    /// The notes heard in the item that are in sight, by their place in its notes, with
    /// where each is drawn and its velocity's bar. The bars are in the order they are
    /// drawn: those of the selected notes last, over the others.
    pub notes_at: Vec<(usize, Rect)>,
    pub bars: Vec<(usize, Rect)>,
    /// The ghosts: the heard notes, in sight, of the other MIDI items on the edited item's
    /// lane, each with its item, where it is drawn and its velocity. Shown only: no gesture,
    /// band or key works on them; a double click edits their item.
    pub ghosts: Vec<(ItemId, Rect, u8)>,
    /// The item's notes of the channels not shown, while one is: by their place in its
    /// notes, where each is drawn and its channel. Grey and faint; only `⌥`-click takes one.
    pub others: Vec<(usize, Rect, u8)>,
}

impl EditorLayout {
    /// The screen x of `secs`.
    pub fn x_of(&self, secs: f64) -> f32 {
        self.notes.left() + self.lead + ((secs - self.scroll_t) * self.pps) as f32
    }

    /// The time at screen x `x`.
    pub fn time_at(&self, x: f32) -> f64 {
        self.scroll_t + (x - self.notes.left() - self.lead) as f64 / self.pps
    }

    /// The key in force at `secs`: none before the first change.
    pub fn key_at(&self, secs: f64) -> Option<Key> {
        self.key_changes.iter().rev().find(|(from, _)| *from <= secs + 1e-9).map(|(_, key)| *key)
    }

    /// The row of `pitch`, when it is shown.
    /// How many rows the notes have room for, a fraction for one cut at the foot.
    pub fn rows_in_sight(&self) -> f32 {
        self.notes.height() / self.row_h
    }

    /// The most rows that can be scrolled above the top: the last whole at the foot.
    pub fn most_top(&self) -> f32 {
        (self.total_rows as f32 - self.rows_in_sight()).max(0.0)
    }

    pub fn row(&self, pitch: u8) -> Option<&EditorRow> {
        self.rows.iter().find(|r| r.pitch == pitch)
    }

    /// The row under the height `y`, when one is shown there.
    pub fn row_at(&self, y: f32) -> Option<&EditorRow> {
        self.rows.iter().find(|r| r.lane.top() <= y && y < r.lane.bottom())
    }

    /// The point at `secs` in the middle of the row of `pitch`; it must be shown.
    pub fn at(&self, secs: f64, pitch: u8) -> Pos2 {
        let row = self.row(pitch).unwrap_or_else(|| panic!("the row of pitch {pitch} is not shown"));
        pos2(self.x_of(secs), row.lane.center().y)
    }

    /// Where note `n` of the item is drawn, when it is heard and in sight.
    pub fn note(&self, n: usize) -> Option<Rect> {
        self.notes_at.iter().find(|(i, _)| *i == n).map(|(_, r)| *r)
    }

    /// The velocity bar of note `n`, when it is in sight.
    pub fn bar(&self, n: usize) -> Option<Rect> {
        self.bars.iter().find(|(i, _)| *i == n).map(|(_, r)| *r)
    }

    /// The height in the velocity lane that sets velocity `v`.
    pub fn velocity_y(&self, v: u8) -> f32 {
        self.velocity.bottom() - self.velocity.height() * v as f32 / 127.0
    }
}

/// What the selection gives the editor to show.
pub(crate) enum Target {
    Midi(ItemId),
    Audio(ItemId),
    /// A click region: its bars (`clickedit.rs`).
    Click(ItemId),
    /// An item that is neither MIDI, audio nor a click region is selected.
    Other,
    Nothing,
}

/// A note of the item as the editor places it: its place among the item's notes, when it
/// starts and ends on the timeline, and whether it is heard (inside the item's window).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed {
    pub index: usize,
    pub note: Note,
    pub on: f64,
    /// Where it ends as the track plays it: at a cut that ends it, or past the item's end
    /// where the next piece carries on.
    pub off: f64,
    pub heard: bool,
    /// Outside the item's window, yet played: a cut picked it up (DESIGN §10).
    pub picked: bool,
}

/// `pitch` as a key is named: middle C (60) is C4.
pub(crate) fn pitch_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[(pitch % 12) as usize], pitch as i32 / 12 - 1)
}

fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

impl App {
    /// Whether the lower zone shows the Editor.
    pub fn editor_shown(&self) -> bool {
        self.panel_shown(Lower::Editor)
    }

    /// Where the Editor's parts are, while it is shown.
    pub fn editor_layout(&self) -> Option<EditorLayout> {
        self.shown_zone(Lower::Editor).map(|zone| self.editor_layout_in(zone))
    }

    /// The MIDI item the Editor edits, if it edits one.
    pub fn editor_item(&self) -> Option<ItemId> {
        match self.editor_target() {
            Target::Midi(id) => Some(id),
            _ => None,
        }
    }

    /// The audio item the Editor shows, if it shows one.
    pub fn editor_audio(&self) -> Option<ItemId> {
        match self.editor_target() {
            Target::Audio(id) => Some(id),
            _ => None,
        }
    }

    /// Whether keys go to the editor: it is shown, and the last press was in it.
    pub(crate) fn editor_focused(&self) -> bool {
        self.editor.focused && self.editor_shown()
    }

    /// What the problems with the drum map files are, as the status line shows them.
    pub(crate) fn drum_map_problems(&self) -> &[String] {
        &self.editor.maps.problems
    }

    /// The names of the drum maps there are, General MIDI's among them.
    pub fn drum_maps(&self) -> Vec<String> {
        self.editor.maps.list.iter().map(|m| m.name.clone()).collect()
    }

    /// The names of the rows of the drum map track `id` plays, top to bottom: a Drum
    /// machine's are its pads'.
    pub fn drum_map_of_track(&self, id: moody_model::TrackId) -> Option<Vec<String>> {
        let track = self.session.project().track(id)?;
        Some(self.editor.maps.of_track(track)?.notes.iter().map(|(_, name)| name.clone()).collect())
    }

    pub(crate) fn drum_maps_dir(&self) -> std::path::PathBuf {
        self.config_dir().join("drum-maps")
    }

    /// What the Editor shows, from the selection: the item it was on while it is still
    /// selected (or has notes selected), else the earliest selected MIDI item, else the
    /// item of the selected notes, else the earliest selected audio item, else the earliest
    /// selected click region.
    pub(crate) fn editor_target(&self) -> Target {
        let project = self.session.project();
        let selection = &self.session.view().selection;
        let is_midi = |id: &ItemId| project.item(*id).is_some_and(|p| p.item.is_midi());
        let is_audio = |id: &ItemId| project.item(*id).is_some_and(|p| p.item.source().is_some());
        let is_click = |id: &ItemId| project.item(*id).is_some_and(|p| p.item.click_pattern().is_some());
        let earliest = |of: &dyn Fn(&ItemId) -> bool| {
            let start = |id: &ItemId| project.item(*id).map_or(0.0, |p| p.item.start);
            selection.items.iter().copied().filter(|id| of(id)).min_by(|a, b| start(a).total_cmp(&start(b)))
        };
        let of_notes = selection.notes.iter().map(|(id, _)| *id).find(is_midi);
        if let Some(id) = self.editor.item {
            if is_midi(&id) && (selection.items.contains(&id) || of_notes == Some(id)) {
                return Target::Midi(id);
            }
            if is_audio(&id) && selection.items.contains(&id) {
                return Target::Audio(id);
            }
            if is_click(&id) && selection.items.contains(&id) {
                return Target::Click(id);
            }
        }
        match (earliest(&is_midi), of_notes, earliest(&is_audio)) {
            (Some(id), _, _) | (None, Some(id), _) => Target::Midi(id),
            (None, None, Some(id)) => Target::Audio(id),
            (None, None, None) => match earliest(&is_click) {
                Some(id) => Target::Click(id),
                None if !selection.items.is_empty() => Target::Other,
                None => Target::Nothing,
            },
        }
    }

    /// What the Editor holds of a press is let go: it is drawn elsewhere from here on.
    pub(crate) fn editor_lets_go(&mut self) {
        self.editor.press = EdPress::None;
    }

    /// `view.toggle_editor`: shows the Editor on the selected MIDI item, or closes the zone.
    pub(crate) fn toggle_editor(&mut self) {
        self.toggle_lower(Lower::Editor);
        self.editor_fresh();
    }

    /// The Editor as it is when it is shown anew: fitted again, held by nothing, and
    /// focused while it is shown.
    pub(crate) fn editor_fresh(&mut self) {
        self.editor.fitted = None;
        self.editor.press = EdPress::None;
        self.editor.focused = self.editor_shown();
    }

    /// Opens the Editor on `id`, fitted to its notes: a double click on a MIDI item.
    pub(crate) fn open_editor_on(&mut self, id: ItemId) {
        self.editor.item = Some(id);
        self.editor.fitted = None;
        self.editor.focused = true;
        if !self.editor_shown() {
            self.toggle_lower(Lower::Editor);
        }
    }

    /// A click on an item in the timeline, released without a drag at `now`: the second of
    /// a double click on a MIDI or an audio item, or a click region, opens the Editor on it
    /// (an audio item in the view last used on its track, a click region in its bars).
    /// Whether it did.
    pub(crate) fn clicked_item(&mut self, id: ItemId, now: f64) -> bool {
        let editable = self.session.project().item(id).is_some_and(|p| {
            let item = &p.item;
            item.is_midi() || item.source().is_some() || item.click_pattern().is_some()
        });
        if self.editor.item_click.second(id, now) && editable {
            self.open_editor_on(id);
            return true;
        }
        false
    }

    /// Sounds `pitch` on the track of `item` for `secs` (setting `hear_edits`): a note
    /// clicked, drawn or moved to another pitch is heard through the track's instrument.
    pub(crate) fn hear_note(&mut self, item: ItemId, pitch: u8, vel: u8, ch: u8, secs: f64) {
        if self.settings.text("hear_edits") == "off" {
            return;
        }
        let Some(track) = self.session.project().item(item).map(|p| p.track.id) else { return };
        self.engine.try_note(track, ch, pitch, vel, secs.clamp(HEAR_LEAST, HEAR_MOST));
        if self.editor.sounded.len() >= 32 {
            self.editor.sounded.remove(0);
        }
        self.editor.sounded.push(pitch);
    }

    /// The pitches the Editor sounded of late, the latest last.
    pub fn sounded(&self) -> &[u8] {
        &self.editor.sounded
    }

    /// Sounds note `n` of `item` as it is now.
    pub(crate) fn hear_note_of(&mut self, item: ItemId, n: usize) {
        let Some(placed) = self.session.project().item(item) else { return };
        let Some(note) = self.placed_notes(placed.item).into_iter().find(|p| p.index == n) else { return };
        self.hear_placed(item, &note, note.note.pitch);
    }

    /// Sounds `note` of `item` at `pitch`: where a drag has taken it.
    pub(crate) fn hear_placed(&mut self, item: ItemId, note: &Placed, pitch: u8) {
        // A hit's length is not shown, and a drum rings on by itself.
        let secs = if self.drum_map_of(item).is_some() { HEAR_LEAST } else { note.off - note.on };
        self.hear_note(item, pitch, note.note.vel, note.note.ch, secs);
    }

    /// The drum map the track of `item` names, when it names one: its grid has rows of drums.
    pub(crate) fn drum_map_of(&self, item: ItemId) -> Option<&DrumMap> {
        let placed = self.session.project().item(item)?;
        self.editor.maps.of_track(placed.track)
    }

    /// Every row of the editor for `item`, top to bottom, as (pitch, name, black key): the
    /// piano's 128 keys, highest first, or the drum map's rows and then one for each other
    /// pitch that has notes.
    fn row_defs(&self, item: &Item, map: Option<&DrumMap>) -> Vec<(u8, String, bool)> {
        let Some(map) = map else {
            return (0..=127u8).rev().map(|p| (p, pitch_name(p), is_black(p))).collect();
        };
        let mut rows: Vec<(u8, String, bool)> = map.notes.iter().map(|(p, n)| (*p, n.clone(), false)).collect();
        let mut others: Vec<u8> = item.midi().map_or(Vec::new(), |m| m.clip.notes.iter().map(|n| n.pitch).collect());
        others.retain(|p| map.name_of(*p).is_none());
        others.sort_unstable_by(|a, b| b.cmp(a));
        others.dedup();
        rows.extend(others.into_iter().map(|p| (p, format!("{} · {p}", pitch_name(p)), false)));
        rows
    }

    /// The changes of key, by when they start, seconds.
    pub(crate) fn editor_keys(&self) -> Vec<(f64, Key)> {
        let props = &self.session.project().props;
        props.keys.iter().map(|k| (props.tempo.bar_start_secs(k.bar), k.key)).collect()
    }

    /// The item's notes placed on the timeline: every one, heard or hidden.
    pub(crate) fn placed_notes(&self, item: &Item) -> Vec<Placed> {
        let Some(midi) = item.midi() else { return Vec::new() };
        let tempo = self.tempo();
        let window = midi.window(item.start, item.end(), &tempo);
        let at = |tick: i64| midi.secs_of(item.start, tick as f64, &tempo);
        // What the track plays of the item as it stands in the project (not one a drag
        // is changing): the one definition of where a note ends (`Track::played_midi`).
        let project = self.session.project();
        let placed = project.item(item.id).filter(|p| p.item == item && !item.mute);
        let played = placed.and_then(|p| self.played_for_drawing(p.track, None));
        let sounds = |n: &Note| played.as_ref().and_then(|p| p.notes.iter().find(|x| x.item == item.id && x.note == *n));
        midi.clip
            .notes
            .iter()
            .enumerate()
            .map(|(index, n)| {
                let heard = Midi::starts_in(n.at, window);
                let off = match (sounds(n), heard) {
                    (Some(played), _) => played.off,
                    (None, true) => at(n.end()).min(item.end()),
                    (None, false) => at(n.end()),
                };
                Placed { index, note: *n, on: at(n.at), off, heard, picked: !heard && sounds(n).is_some() }
            })
            .collect()
    }

    /// The head's buttons from the right edge leftwards, each placed only where it fits
    /// after `from`: (what it is, its rect).
    fn head_buttons(&self, head: Rect, from: f32, drums: bool, follows: bool) -> Vec<(String, Rect)> {
        let mut wanted: Vec<(String, f32)> = vec![("piano".into(), 70.0), ("grid".into(), 66.0)];
        if follows {
            wanted.insert(0, ("follow".into(), 56.0));
        }
        wanted.push(("trackpad".into(), trackpad::BUTTON_W));
        if self.editor.trackpad.on {
            wanted.push(("tp_play".into(), trackpad::PLAY_W));
            wanted.push(("tp_set".into(), trackpad::SET_W));
        }
        if drums {
            wanted.push(("map".into(), 116.0));
        }
        if !drums {
            wanted.push(("key".into(), 118.0));
        }
        wanted.push(("channel".into(), 92.0));
        // As wide as what it says: the font's average letter is a little over half its size.
        let says = format!("Grid: {}", self.editor_grid_text()).chars().count() as f32;
        wanted.push(("snap".into(), (says * crate::kit::button::TEXT_BUTTON_FONT * 0.58 + 16.0).ceil()));
        wanted.push(("quantize".into(), 62.0));
        wanted.extend(STRENGTHS.iter().map(|s| (format!("strength:{s}"), 36.0)));
        wanted.push(("step".into(), 44.0));
        let mut out = Vec::new();
        let mut x = from;
        for (what, w) in wanted {
            let grouped = what == "grid" || what == "piano" && follows || what.starts_with("strength") || what == "tp_set";
            let gap = if grouped { 3.0 } else { 10.0 };
            let left = x + if out.is_empty() { 0.0 } else { gap };
            // The cross has the line's end.
            if left + w > head.right() - panel::BUTTON_H - 8.0 {
                break;
            }
            out.push((what, Rect::from_min_size(pos2(left, head.top() + 1.0), vec2(w, HEAD_H - 2.0))));
            x = left + w;
        }
        out
    }

    pub(crate) fn editor_layout_in(&self, zone: Rect) -> EditorLayout {
        if let Target::Audio(id) = self.editor_target()
            && let Some(placed) = self.session.project().item(id)
        {
            return self.wave_layout_in(zone, placed.item);
        }
        let grip = self.grip_of(Lower::Editor, zone);
        let inner = panel::inner(zone);
        let target = match self.editor_target() {
            Target::Midi(id) => self.session.project().item(id).map(|p| p.item.clone()),
            _ => None,
        };
        let map = target.as_ref().and_then(|item| self.drum_map_of(item.id));
        let drums = map.is_some();
        // The Trackpad view takes the left of the body; the grid is beside it, narrower.
        let pads_view = self.editor.trackpad.on && target.is_some();
        let whole = inner;
        let inner =
            if pads_view { Rect::from_min_max(pos2(inner.left() + trackpad::COLUMN, inner.top()), inner.max) } else { inner };
        let head = panel::line(zone);
        let keys_w = if drums { NAMES_W } else { KEYS_W };
        let body_top = panel::bar_bottom(head) + GAP;
        let left = inner.left() + keys_w;
        let ruler = Rect::from_min_max(pos2(left, body_top), pos2(inner.right(), body_top + RULER_H));
        let row_h = if drums { self.editor.drum_row } else { self.editor.piano_row };
        // The lanes from the foot up, each with a gap over it. Lanes that would leave the grid
        // fewer than six rows are drawn lower, in proportion.
        let wanted = target.as_ref().map_or_else(|| vec![Lane::default()], |item| self.editor_lanes(item.id));
        let room = inner.bottom() - ruler.bottom() - lane::KEPT_ROWS * row_h - GAP * wanted.len() as f32;
        let sum: f32 = wanted.iter().map(|l| l.h).sum();
        let scale = if sum > room { (room / sum).max(0.0) } else { 1.0 };
        let mut lanes = Vec::new();
        let mut bottom = inner.bottom();
        for lane in wanted.iter().rev() {
            let h = (lane.h * scale).max(16.0).round();
            let rect = Rect::from_min_max(pos2(left, bottom - h), pos2(inner.right(), bottom));
            let label = Rect::from_min_max(pos2(inner.left(), rect.top()), pos2(left - 4.0, rect.bottom()));
            let border = Rect::from_min_max(pos2(inner.left(), rect.top() - GAP), pos2(inner.right(), rect.top() + 1.0));
            lanes.insert(0, EditorLane { shows: lane.shows, label, rect, border, control: ControlLane::default() });
            bottom = rect.top() - GAP;
        }
        let velocity = lanes.iter().find(|l| l.shows == LaneShows::Velocity).map_or(Rect::NOTHING, |l| l.rect);
        let notes = Rect::from_min_max(pos2(left, ruler.bottom()), pos2(inner.right(), bottom));
        let keys = Rect::from_min_max(pos2(inner.left(), notes.top()), pos2(left - 1.0, notes.bottom()));
        let mut out = EditorLayout {
            zone,
            grip,
            window: panel::window_rect(head),
            close: panel::close_rect(head),
            item: target.as_ref().map(|i| i.id),
            drums,
            follow_view: None,
            piano: None,
            grid: None,
            map_button: None,
            grid_choice: None,
            channel_button: None,
            channel: target.as_ref().and_then(|i| self.editor_channel(i.id)),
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
            audio: None,
            max_pps: MAX_PPS,
            lanes,
            velocity,
            rows: Vec::new(),
            total_rows: 0,
            top: 0.0,
            row_h,
            pps: self.editor.pps,
            scroll_t: self.editor.scroll_t,
            lead: if drums { hit_width(row_h) * 0.5 + 2.0 } else { 0.0 },
            notes_at: Vec::new(),
            bars: Vec::new(),
            ghosts: Vec::new(),
            others: Vec::new(),
        };
        let Some(item) = target else { return out };
        // The head: its title and the item's name take the left, the buttons what is left.
        for (what, r) in self.head_buttons(head, head.left() + 200.0, drums, item.follow.is_some()) {
            match what.as_str() {
                "follow" => out.follow_view = Some(r),
                "piano" => out.piano = Some(r),
                "grid" => out.grid = Some(r),
                "quantize" => out.quantize = Some(r),
                "step" => out.step = Some(r),
                "snap" => out.grid_choice = Some(r),
                "channel" => out.channel_button = Some(r),
                "key" => out.key_button = Some(r),
                "map" => out.map_button = Some(r),
                "trackpad" => out.trackpad_button = Some(r),
                "tp_play" => out.trackpad_play = Some(r),
                "tp_set" => out.trackpad_set = Some(r),
                w => out.strengths.extend(w.strip_prefix("strength:").and_then(|s| s.parse().ok()).map(|s| (s, r))),
            }
        }
        if let Some(plays) = pads_view.then(|| self.trackpad_plays_on(item.id)).flatten() {
            let body = Rect::from_min_max(pos2(whole.left(), body_top), pos2(whole.left() + trackpad::COLUMN, whole.bottom()));
            out.trackpad = Some(self.trackpad_layout_in(body, &plays));
        }
        if !drums {
            out.key_changes = self.editor_keys();
            out.key = out.key_at(self.cursor());
        }
        if let Some(button) = out.key_button.filter(|_| self.editor.key_menu) {
            out.key_menu = Some(key_menu(button, inner));
        }
        let defs = self.row_defs(&item, map);
        out.total_rows = defs.len();
        out.top = self.editor.top.clamp(0.0, out.most_top());
        for (n, (pitch, name, black)) in defs.into_iter().enumerate().skip(out.top.floor() as usize) {
            let y = notes.top() + (n as f32 - out.top) * row_h;
            if y >= notes.bottom() - 0.01 {
                break;
            }
            out.rows.push(EditorRow {
                pitch,
                name,
                black,
                key: Rect::from_min_max(pos2(keys.left(), y), pos2(keys.right(), y + row_h)),
                lane: Rect::from_min_max(pos2(notes.left(), y), pos2(notes.right(), y + row_h)),
            });
        }
        for n in 0..out.lanes.len() {
            out.lanes[n].control = self.control_lane(&out, &out.lanes[n], &item);
        }
        let bars = velocity.width() > 0.0;
        for p in self.placed_notes(&item).into_iter().filter(|p| p.heard) {
            let Some(rect) = note_rect(&out, &p) else { continue };
            if !self.editable(item.id, &p) {
                if self.editor.channel_ghosts && rect.intersects(notes) {
                    out.others.push((p.index, rect, p.note.ch));
                }
                continue;
            }
            if rect.intersects(notes) {
                out.notes_at.push((p.index, rect));
            }
            let x = out.x_of(p.on);
            if bars && x >= velocity.left() - 1.0 && x <= velocity.right() {
                let top = out.velocity_y(p.note.vel);
                out.bars.push((p.index, Rect::from_min_max(pos2(x - 1.5, top), pos2(x + 2.5, velocity.bottom()))));
            }
        }
        let selection = &self.session.view().selection.notes;
        out.bars.sort_by_key(|(n, _)| selection.contains(&(item.id, *n)));
        let (from, to) = (out.time_at(notes.left()), out.time_at(notes.right()));
        for other in self.editor_neighbours(item.id).into_iter().filter(|o| o.start < to && o.end() > from) {
            for p in self.placed_notes(&other).into_iter().filter(|p| p.heard) {
                if let Some(rect) = note_rect(&out, &p).filter(|r| r.intersects(notes)) {
                    out.ghosts.push((other.id, rect, p.note.vel));
                }
            }
        }
        out
    }

    /// The other MIDI items on the lane of `item`: the same row of the timeline, so the
    /// takes of a track are not mixed.
    pub(super) fn editor_neighbours(&self, item: ItemId) -> Vec<Item> {
        let Some(placed) = self.session.project().item(item) else { return Vec::new() };
        placed.lane.items.iter().filter(|o| o.id != item && o.is_midi()).cloned().collect()
    }

    /// Edits `id` in place of the item the Editor is on, a neighbour whose ghost was pressed
    /// or that the pencil drew in: selected alone, as a click on it in the timeline, with the
    /// view left where it is.
    pub(super) fn editor_switch_to(&mut self, id: ItemId) {
        let selection = &mut self.session.view_mut().selection;
        selection.items = [id].into();
        selection.notes.clear();
        self.editor.item = Some(id);
        self.editor.fitted = Some(id);
        self.editor.press = EdPress::None;
    }

    /// Fits the view to `item`: its length across, its notes' pitches in the middle (a
    /// drum grid from its first row).
    fn fit_editor(&mut self, zone: Rect, item: &Item) {
        let layout = self.editor_layout_in(zone);
        let width = layout.notes.width().max(50.0) as f64;
        let len = item.len.max(0.25);
        self.editor.pps = (width / (len * 1.08)).clamp(MIN_PPS, layout.max_pps);
        self.editor.scroll_t = (item.start - 0.04 * len).max(0.0);
        self.fit_editor_rows(&layout, item);
        self.editor.fitted = Some(item.id);
        self.editor.pitch_fitted = None;
        // Opened on an item, the view stays on it: while playing it pages to the playhead
        // only when the playhead is in sight, as after a scroll.
        self.editor.scrolled = true;
        self.editor.last = None;
    }

    /// Puts the item's pitches in the middle of a piano roll, and a drum grid at its first
    /// row: on opening, and when the view changes from one to the other, since a row means
    /// something else then.
    fn fit_editor_rows(&mut self, layout: &EditorLayout, item: &Item) {
        if layout.audio.is_some() {
            return;
        }
        let shown = layout.rows_in_sight().floor().max(1.0);
        self.editor.top = 0.0;
        self.editor.fitted_drums = layout.drums;
        if !layout.drums {
            let range = item.midi().and_then(|m| m.clip.pitch_range()).unwrap_or((60, 72));
            let middle = (range.0 as f32 + range.1 as f32) * 0.5;
            // Row n is pitch 127 - n.
            let top = (127.0 - middle - shown * 0.5).round();
            let highest = 127.0 - range.1 as f32;
            self.editor.top = top.min(highest).max(0.0);
        }
    }

    /// The lower zone, when it shows the Editor: finds what it edits, takes the pointer,
    /// then draws.
    pub(crate) fn editor_panel(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        self.step_frame(ui.input(|i| i.time));
        if let Target::Click(id) = self.editor_target() {
            self.editor.item = Some(id);
            return self.click_bars(ui, painter, zone);
        }
        if let Some(part) = self.follow_part() {
            self.editor.item = Some(part.id);
            return self.follow_view(ui, painter, zone, &part);
        }
        let item = match self.editor_target() {
            Target::Midi(id) | Target::Audio(id) => self.session.project().item(id).map(|p| p.item.clone()),
            _ => None,
        };
        if let Some(item) = &item {
            self.editor.item = Some(item.id);
            if self.editor.fitted != Some(item.id) {
                self.fit_editor(zone, item);
            }
            let layout = self.editor_layout_in(zone);
            if layout.drums != self.editor.fitted_drums {
                self.fit_editor_rows(&layout, item);
            }
            self.fit_pitch_rows(zone, item);
        }
        let pointed = self.editor_pointer(ui, zone);
        self.editor_follow(zone, ui.input(|i| i.time));
        let layout = self.editor_layout_in(zone);
        self.draw_editor(painter, &layout, pointed);
        // Asked again for the tooltips of the line's ends: the press was given out above.
        let pointer = self.pointer_in(crate::pointer::Part::Lower, zone);
        self.line_end_tips(&pointer, crate::panel::Lower::Editor, layout.close);
    }

    /// The view pages to the playhead as the timeline's does, and never glides: while
    /// playing when the playhead leaves it or passes the line near its right edge, and
    /// stopped when the playhead is moved out of sight. Scrolling or zooming the playhead
    /// out of sight switches that off, so that earlier notes can be looked at while the
    /// song goes on, and so does opening an item elsewhere; moving the playhead, starting
    /// to play or the playhead back in sight, by a scroll or as it plays, switches it on again.
    ///
    /// A press holds the view still, as the timeline's, and for a moment after it is let
    /// go; a page it held back is made then, if the playhead is still out of sight.
    fn editor_follow(&mut self, zone: Rect, time: f64) {
        let held = !matches!(self.editor.press, EdPress::None);
        let view = &mut self.editor.view;
        if view.held && !held {
            view.until = time + crate::timeline::PAGE_AFTER_DRAG;
        }
        view.held = held;
        let paused = held || time < view.until;
        let layout = self.editor_layout_in(zone);
        let (x, now) = (layout.x_of(self.cursor()), self.cursor());
        let width = layout.notes.width();
        let line = layout.notes.left() + width * 0.95;
        let out = x >= line || x < layout.notes.left();
        // Back in sight, the playhead is followed again, however it got there.
        if std::mem::take(&mut self.editor.scrolled) || !out {
            self.editor.follow = !out;
        }
        // The user put the playhead somewhere, or set it going: that is where to look.
        let moved = self.editor.last.is_some_and(|(then, playing, sought)| {
            sought != self.sought || (!playing && self.playing) || (!playing && then != now)
        });
        if moved {
            self.editor.follow = true;
        }
        let wanted = self.editor.follow && out && (self.playing || moved || self.editor.owed);
        self.editor.owed = wanted && paused;
        if wanted && !paused {
            // Leaving to the right the playhead comes in near the left edge; leaving to the
            // left, near the right one, and never before time zero.
            // Gone back by a stop, near the left edge, where the next play would not page.
            let stop = self.returned == Some(self.sought);
            let part = if x < layout.notes.left() && !self.playing && !stop { 0.9 } else { 0.05 };
            self.editor.scroll_t = (now - part * width as f64 / self.editor.pps).max(0.0);
        }
        self.editor.last = Some((now, self.playing, self.sought));
    }

    /// `drum_maps.open_file`: opens the map the edited item's track names when it is a
    /// file's, else a new map in the folder, written with an example to start from.
    pub(crate) fn open_drum_map_file(&mut self) {
        let dir = self.drum_maps_dir();
        let named = self.editor_item().and_then(|id| self.session.project().item(id)?.track.props.drum_map.clone());
        let file = named
            .and_then(|name| {
                let files = std::fs::read_dir(&dir).ok()?;
                files.filter_map(Result::ok).map(|e| e.path()).find(|path| {
                    let text = std::fs::read_to_string(path).unwrap_or_default();
                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    crate::drummap::parse(&stem, &text).0.is_some_and(|m| m.name == name)
                })
            })
            .unwrap_or_else(|| dir.join("kit.toml"));
        self.open_text_file(file, crate::drummap::EXAMPLE, "drum map");
    }

    /// The window's commands that are the Editor's: they need its grid or its item.
    pub(crate) fn editor_command(&mut self, id: &str, args: &serde_json::Value) {
        if matches!(id, grid::GRID | grid::DIVISION | grid::TUPLET) {
            return self.grid_command(id, args);
        }
        if matches!(id, LANE | ADD_LANE | REMOVE_LANE | RENAME_LANE) {
            return self.lane_command(id, args);
        }
        if maps::ACTIONS.contains(&id) {
            return self.map_command(id, args);
        }
        if matches!(id, channel::CHANNEL | channel::NEXT | channel::PREVIOUS | channel::FAINT) {
            return self.channel_command(id, args);
        }
        if self.editor_pitch_view()
            && let Some(item) = self.editor_audio().and_then(|id| self.session.project().item(id)).map(|p| p.item.clone())
        {
            return self.pitch_command(id, &item);
        }
        if id == step::TOGGLE {
            return self.toggle_step();
        }
        if matches!(id, "editor.vibrato" | "editor.ends") {
            self.message = "these are for sung notes: show an audio item in the Editor's Pitch view".into();
            return;
        }
        let Some(item) = self.editor_item() else {
            self.message = "the Editor has no MIDI item to work on".into();
            return;
        };
        let item_arg = item.to_string();
        let selected = self.session.view().selection.notes.iter().any(|(i, _)| *i == item);
        match id {
            "editor.select_all" => {
                let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
                match self.channel_notes(&placed) {
                    Some(notes) if notes.is_empty() => self.session.view_mut().selection.notes.retain(|(i, _)| *i != item),
                    Some(notes) => self.act("note.select", json!({ "item": item_arg, "notes": csv(&notes) })),
                    None => self.act("note.select", json!({ "item": item_arg, "notes": "all" })),
                }
            }
            "editor.nudge" => {
                let steps = args.get("steps").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                let bars = args.get("bars").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                let tempo = self.tempo();
                let at = self.session.project().item(item).map_or(0.0, |p| p.item.start);
                let bar = tempo.signature_at_bar(tempo.bar_at(tempo.beat_at(at)).0).bar_beats();
                let fine = args.get("fine").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                let beats = steps * self.editor_grid() + bars * bar + fine * FINE_NUDGE;
                self.act("note.move", json!({ "item": item_arg, "beats": beats }));
            }
            "editor.select_next" | "editor.select_previous" => {
                let Some(placed) = self.session.project().item(item) else { return };
                // In the order they are read: by time, the lower of a chord first.
                let notes = self.placed_notes(placed.item);
                let mine = notes.iter().filter(|p| self.editable(item, p));
                let mut order: Vec<(f64, u8, usize)> = mine.map(|p| (p.on, p.note.pitch, p.index)).collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let chosen = &self.session.view().selection.notes;
                let mut held = order.iter().enumerate().filter(|(_, n)| chosen.contains(&(item, n.2))).map(|(at, _)| at);
                let forward = id == "editor.select_next";
                // From the last of a selection onwards, from its first backwards; with
                // none, the first note or the last. At either end it stays.
                let to = match (forward, held.next()) {
                    (true, Some(first)) => held.next_back().unwrap_or(first) + 1,
                    (true, None) => 0,
                    (false, Some(first)) => first.checked_sub(1).unwrap_or(usize::MAX),
                    (false, None) => order.len().wrapping_sub(1),
                };
                let Some(&(_, _, n)) = order.get(to) else { return };
                self.act("note.select", json!({ "item": item_arg, "notes": n.to_string() }));
                self.hear_note_of(item, n);
                self.editor_reveal_selected();
            }
            INSERT_NOTE => {
                // At the playhead, at the pitch sounded last, a step of the grid long.
                let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
                let at = self.cursor();
                if at < placed.start || at >= placed.end() {
                    return self.message = "the playhead is not in the Editor's item".into();
                }
                let pitch = self.editor.sounded.last().copied().unwrap_or(60);
                let (beat, beats, channel) = (self.beats_in(&placed, at), self.editor_grid(), self.writing_channel(item));
                self.act(
                    "note.add",
                    json!({ "item": item_arg, "beat": beat, "pitch": pitch, "beats": beats, "velocity": 100, "channel": channel }),
                );
            }
            INVERT => {
                let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
                let mine: Vec<usize> =
                    self.placed_notes(&placed).iter().filter(|p| self.editable(item, p)).map(|p| p.index).collect();
                let chosen = &self.session.view().selection.notes;
                let rest: Vec<usize> = mine.into_iter().filter(|n| !chosen.contains(&(item, *n))).collect();
                match rest.is_empty() {
                    true => self.session.view_mut().selection.notes.retain(|(i, _)| *i != item),
                    false => self.act("note.select", json!({ "item": item_arg, "notes": csv(&rest) })),
                }
            }
            TO_ITEM => {
                let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
                let end = args.get("end").and_then(serde_json::Value::as_bool).unwrap_or(false);
                self.act("cursor.set", json!({ "seconds": if end { placed.end() } else { placed.start } }));
            }
            ZOOM_PITCH => {
                let Some(layout) = self.editor_layout() else { return };
                let by = args.get("by").and_then(serde_json::Value::as_f64).unwrap_or(1.0) as f32;
                self.zoom_rows(&layout, 1.25f32.powf(by), layout.notes.center().y);
            }
            NEXT_ITEM | PREVIOUS_ITEM => {
                let project = self.session.project();
                let Some(placed) = project.item(item) else { return };
                let (start, forward) = (placed.item.start, id == NEXT_ITEM);
                // The MIDI items of its track that play, in order.
                let mut items: Vec<&Item> = placed.track.items().filter(|i| i.is_midi() && !i.mute).collect();
                items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
                let at = items.iter().position(|i| i.id == item);
                let to = match (at, forward) {
                    (Some(n), true) => items.get(n + 1),
                    (Some(n), false) => n.checked_sub(1).and_then(|n| items.get(n)),
                    (None, true) => items.iter().find(|i| i.start > start),
                    (None, false) => items.iter().rev().find(|i| i.start < start),
                };
                let Some(to) = to.map(|i| i.id) else {
                    return self.message =
                        format!("there is no MIDI item {} this one on its track", if forward { "after" } else { "before" });
                };
                let view = self.session.view_mut();
                view.selection.items = [to].into();
                view.selection.notes.clear();
                self.editor.item = Some(to);
            }
            "editor.quantize" => {
                let placed = self.session.project().item(item).map(|p| p.item.clone());
                let notes = match (selected, placed.and_then(|p| self.channel_notes(&p))) {
                    (true, _) => String::new(),
                    (false, Some(notes)) => csv(&notes),
                    (false, None) => "all".into(),
                };
                let (grid, strength) = (self.editor_grid(), self.editor.strength);
                self.act("note.quantize", json!({ "item": item_arg, "notes": notes, "grid": grid, "strength": strength }));
            }
            _ => {}
        }
    }

    /// Whether a key bound to `action` for the Editor is the notes' now. Cut, copy,
    /// duplicate, split, glue and mute are while notes of its item are selected, and a
    /// paste while notes were what was copied last; otherwise the key keeps the meaning it
    /// has in the timeline. Every other key of the Editor is always its own.
    pub(crate) fn editor_takes(&self, action: &str) -> bool {
        // In the Waveform view only ⌥↑ ⌥↓ and ⌫ are its own (`wave_key`); in the Pitch view
        // ↑ ↓ and ⌘A as well (`pitch_key`).
        if self.editor_audio().is_some() {
            let pitch = self.editor_pitch_view()
                && matches!(action, "note.move" | "editor.select_all" | "editor.quantize" | "editor.vibrato" | "editor.ends");
            return pitch || matches!(action, "note.adjust_velocity" | "note.delete");
        }
        if matches!(action, "editor.vibrato" | "editor.ends") {
            return false;
        }
        let Some(item) = self.editor_item() else {
            return !ON_NOTES.contains(&action) && !OF_THE_ITEM.contains(&action) && action != "note.paste";
        };
        match action {
            "note.paste" => self.session.note_clip().is_some() || self.session.control_clip().is_some(),
            // Cut and copy take the events when they were selected last.
            "note.cut" | "note.copy" if self.session.view().selection.controls.iter().any(|(i, _)| *i == item) => true,
            action if ON_NOTES.contains(&action) => self.session.view().selection.notes.iter().any(|(i, _)| *i == item),
            _ => true,
        }
    }

    /// What a key of the Editor runs, and with what: in the Waveform view its keys work on
    /// the gain line over the selected stretch. None when it said why it does nothing.
    pub(crate) fn editor_key(&mut self, id: String, args: serde_json::Value) -> Option<(String, serde_json::Value)> {
        if self.editor_pitch_view() {
            return self.pitch_key(&id, &args);
        }
        if self.editor_audio().is_some() {
            return self.wave_key(&id, &args);
        }
        if let Some(key) = self.control_key(&id, &args) {
            return Some(key);
        }
        self.editor_key_args(&id, args).map(|args| (id, args))
    }

    /// The arguments a key's action runs with in the Editor: a note action is given the
    /// Editor's item, so that it works on it whatever else is selected (a paste has no
    /// selected note to find the item by). None when the key said why it does nothing.
    pub(crate) fn editor_key_args(&mut self, id: &str, mut args: serde_json::Value) -> Option<serde_json::Value> {
        let Some(item) = self.editor_item().filter(|_| id.starts_with("note.")) else { return Some(args) };
        if id == "note.split" && self.drum_map_of(item).is_some() {
            self.message = NO_HIT_SPLIT.into();
            return None;
        }
        if args.get("item").is_none() {
            if !args.is_object() {
                args = json!({});
            }
            args["item"] = json!(item.to_string());
        }
        // The arrows move hits along the rows of a drum grid, which are not in order of pitch.
        if id == "note.move"
            && args.get("rows").is_none()
            && let Some(map) = self.drum_map_of(item)
            && let Some(placed) = self.session.project().item(item)
        {
            let rows: Vec<String> = self.row_defs(placed.item, Some(map)).iter().map(|r| r.0.to_string()).collect();
            args["rows"] = json!(rows.join(","));
        }
        Some(args)
    }

    /// After a key that put notes somewhere (a duplicate, a paste): scrolls the selected
    /// notes into sight when they are not, their end near the right edge so that what they
    /// follow stays in view, or their start near the left when they are wider than that.
    pub(crate) fn editor_reveal_selected(&mut self) {
        let Some(layout) = self.editor_layout() else { return };
        let Some(item) = layout.item.and_then(|id| self.session.project().item(id)).map(|p| p.item.clone()) else { return };
        let selected = &self.session.view().selection.notes;
        let placed = self.placed_notes(&item).into_iter().filter(|n| n.heard && selected.contains(&(item.id, n.index)));
        let ends = |n: &Placed| if layout.drums { n.on } else { n.off };
        let span = placed.fold(None, |span: Option<(f64, f64)>, n| {
            Some(span.map_or((n.on, ends(&n)), |(a, b)| (a.min(n.on), b.max(ends(&n)))))
        });
        let Some((first, last)) = span else { return };
        let width = (layout.notes.width() - layout.lead) as f64 / layout.pps;
        let margin = 0.05 * width;
        if first >= layout.scroll_t - 1e-9 && last <= layout.scroll_t + width - margin * 0.5 {
            return;
        }
        self.editor.scroll_t = (last - width + margin).min(first - margin).max(0.0);
    }

    /// Escape, while a gesture of the editor's is held that previews nothing: let go of it.
    /// Whether there was one.
    pub(crate) fn editor_escape(&mut self) -> bool {
        if std::mem::take(&mut self.editor.key_menu) {
            return true;
        }
        self.editor.anchor = None;
        let press = std::mem::replace(&mut self.editor.press, EdPress::None);
        self.lane_border_back(&press);
        // A stretch being selected or muted goes with its press; one selected, on its own.
        if matches!(press, EdPress::Stretch { .. }) {
            self.editor.stretch = None;
        }
        // The points a band took stay selected; with nothing held, Escape lets go of them too.
        if !matches!(press, EdPress::None) {
            return true;
        }
        if self.trackpad_escape() {
            return true;
        }
        let shown = self.editor_shown();
        shown && (self.editor.stretch.take().is_some() | self.editor.gain_sel.take().is_some())
    }

    /// The name the drum grid's head shows for the map of `item`'s track, and whether the
    /// track names one that is not there (General MIDI's rows then stand in).
    fn map_label(&self, item: ItemId) -> Option<(String, bool)> {
        let placed = self.session.project().item(item)?;
        let name = placed.track.props.drum_map.as_deref()?;
        let found = self.editor.maps.list.iter().any(|m| m.name == name)
            || self.editor.maps.kits.iter().any(|(id, _)| *id == placed.track.id);
        Some(if found { (name.to_string(), false) } else { (format!("“{name}” is missing: {GENERAL_MIDI}"), true) })
    }
}

/// The key's chooser under `button`, kept inside `inner`: a line for no key, a line of
/// roots, the scales three abreast.
fn key_menu(button: Rect, inner: Rect) -> KeyMenu {
    const PAD: f32 = 6.0;
    const H: f32 = 18.0;
    const ROOT_W: f32 = 26.0;
    let width = 12.0 * ROOT_W + 11.0 * 2.0;
    let lines = Scale::ALL.len().div_ceil(3) as f32;
    let size = vec2(width + 2.0 * PAD, 2.0 * PAD + (2.0 + lines) * H + (1.0 + lines) * 3.0 + 4.0);
    let left = button.left().min(inner.right() - size.x).max(inner.left());
    let top = (button.bottom() + 2.0).min(inner.bottom() - size.y).max(inner.top());
    let frame = Rect::from_min_size(pos2(left, top), size);
    let (x, mut y) = (frame.left() + PAD, frame.top() + PAD);
    let none = Rect::from_min_size(pos2(x, y), vec2(70.0, H));
    y += H + 3.0;
    let roots = (0..12u8).map(|n| (n, Rect::from_min_size(pos2(x + n as f32 * (ROOT_W + 2.0), y), vec2(ROOT_W, H)))).collect();
    y += H + 7.0;
    let w = (width - 2.0 * 3.0) / 3.0;
    let scales = Scale::ALL.into_iter().enumerate().map(|(n, scale)| {
        let at = pos2(x + (n % 3) as f32 * (w + 3.0), y + (n / 3) as f32 * (H + 3.0));
        (scale, Rect::from_min_size(at, vec2(w, H)))
    });
    KeyMenu { frame, none, roots, scales: scales.collect() }
}

/// How wide a hit of the drum grid is in rows `row_h` high.
/// How long a note sounded from the Editor lasts, seconds: at least, and at most.
const HEAR_LEAST: f64 = 0.12;
/// What a fine nudge moves notes by, beats: a 128th note, a few milliseconds.
const FINE_NUDGE: f64 = 1.0 / 32.0;
const HEAR_MOST: f64 = 0.8;

fn csv(notes: &[usize]) -> String {
    notes.iter().map(usize::to_string).collect::<Vec<_>>().join(",")
}

fn hit_width(row_h: f32) -> f32 {
    (row_h * 0.8).clamp(7.0, 14.0)
}

/// Where note `p` is drawn: a bar along its row as long as it is heard, or in the drum grid
/// a hit of fixed width centred on its start. None when its row is not shown.
fn note_rect(layout: &EditorLayout, p: &Placed) -> Option<Rect> {
    let row = layout.row(p.note.pitch)?;
    let x0 = layout.x_of(p.on);
    if layout.drums {
        let w = hit_width(layout.row_h);
        return Some(Rect::from_min_max(pos2(x0 - w * 0.5, row.lane.top() + 1.0), pos2(x0 + w * 0.5, row.lane.bottom() - 1.0)));
    }
    let x1 = layout.x_of(p.off).max(x0 + 3.0);
    Some(Rect::from_min_max(pos2(x0, row.lane.top() + 1.0), pos2(x1, row.lane.bottom() - 1.0)))
}
