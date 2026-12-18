//! The Trackpad view (the design page's `trackpad` and `trackpad-notes`): the trackpad drawn
//! as the pads it is cut into, their settings, and the Editor's grid beside them, narrower.
//! While Fingers play is on the trackpad is the pads (`crate::trackpad`): the Editor's track
//! hears it whether or not it is armed, records it while recording, and step input writes it.
//!
//! In the Drum grid the pads are the kit's: Set pads gives the trackpad back, a click on a
//! pad chooses it and the settings give it a drum; they are kept with the drum map
//! (`drummap.rs`). In the Piano roll they are the notes of the key in force: a strip, two
//! octaves, fourths or the key's chords, kept with the track (`NotePads`); Pointer gives the
//! trackpad back. The feel is Settings › Trackpad's, for both.

use super::{EditorLayout, Target};
use crate::app::App;
use crate::drummap::DrumMap;
use crate::gestures::Kind;
use crate::gestures::editor as places;
use crate::kit::{self, State, trackpad as picture};
use crate::trackpad::{Clock, Hit, Layout, Notes};
use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, pos2, vec2};
use moody_model::pads::{chord_name, note_name};
use moody_model::{Held, ItemId, Key, Moves, NoteLayout, NotePads, Scale, TrackId};
use serde_json::{Value, json};

pub(crate) const VIEW: &str = "trackpad.view";
pub(crate) const PLAY: &str = "trackpad.play";
pub(crate) const SET_PADS: &str = "trackpad.set_pads";
pub(crate) const LAYOUT: &str = "trackpad.layout";
pub(crate) const SET_PAD: &str = "trackpad.set_pad";
pub(crate) const OCTAVE: &str = "trackpad.octave";
pub(crate) const HELD: &str = "trackpad.held";
pub(crate) const MOVES: &str = "trackpad.moves";

/// The picture's width at most, the settings' column, and the gaps around them: what the
/// view takes from the left of the Editor's body.
const PICTURE_W: f32 = 300.0;
const SIDE_W: f32 = 200.0;
const GAP: f32 = 14.0;
pub(crate) const COLUMN: f32 = PICTURE_W + GAP + SIDE_W + GAP;
/// The settings' rows.
const LABEL_H: f32 = 14.0;
const CHIP_H: f32 = 18.0;
/// The head's buttons: Trackpad, and with the view on Fingers play and Set pads (Pointer).
pub(crate) const BUTTON_W: f32 = 70.0;
pub(crate) const PLAY_W: f32 = 84.0;
pub(crate) const SET_W: f32 = 66.0;
/// The key the notes' pads play where the song has none.
const NO_KEY: Key = Key { root: 0, scale: Scale::Major };

/// The view as it stands.
#[derive(Default)]
pub(crate) struct TrackpadView {
    /// Shown in the Editor.
    pub on: bool,
    /// The trackpad is given back (Set pads, Pointer); else Fingers play.
    pub setting: bool,
    /// The pad chosen in Set pads.
    pub chosen: usize,
    /// The hits still lit: pad, velocity, when (the window's time).
    flashes: Vec<(usize, u8, f64)>,
    /// The pads held down, each as loud as its finger landed, and how far up they moved.
    held: Vec<(usize, u8)>,
    moved: f32,
    /// The last hit, which the settings say.
    last: Option<Hit>,
    /// The track the engine was told the trackpad plays.
    pub(crate) playing: Option<TrackId>,
    /// The tests set the song's clock on their own times (`trackpad_clock`).
    clock_held: bool,
}

/// What the pads play: a kit, or notes in a key.
#[derive(Clone, Debug)]
pub(crate) enum Plays {
    Drums(DrumMap),
    /// The track's settings, the key in force and whether the song has one.
    Notes(NotePads, Key, bool),
}

impl Plays {
    fn grid(&self) -> (usize, usize) {
        match self {
            Plays::Drums(map) => map.pad_layout().grid(),
            Plays::Notes(pads, key, _) => pads.grid(*key),
        }
    }

    fn pitches(&self) -> Vec<Vec<u8>> {
        match self {
            Plays::Drums(map) => map.pad_pitches(map.pad_layout()).into_iter().map(|p| p.into_iter().collect()).collect(),
            Plays::Notes(pads, key, _) => pads.pads(*key),
        }
    }
}

/// Where the view's parts are.
#[derive(Clone, Debug)]
pub struct TrackpadLayout {
    /// The trackpad, in its own shape; its pads, nearest row first.
    pub picture: Rect,
    pub cols: usize,
    pub pads: Vec<Rect>,
    pub side: Rect,
    /// The drums' layouts; none on notes.
    pub layouts: Vec<(Layout, Rect)>,
    /// The notes' layouts, the octave's − and +, what a held finger does and what moving it
    /// sends; none on drums.
    pub note_layouts: Vec<(NoteLayout, Rect)>,
    pub key: Rect,
    pub octave: Option<[Rect; 2]>,
    pub held: Vec<(Held, Rect)>,
    pub moves: Vec<(Moves, Rect)>,
    /// Step input: Off and On.
    pub step: [Rect; 2],
    /// In Set pads: what the chosen pad can play, the map's rows and Nothing (None).
    pub drums: Vec<(Option<u8>, Rect)>,
    /// What the view says under the settings.
    pub words: Rect,
}

impl TrackpadLayout {
    pub fn layout(&self, layout: Layout) -> Rect {
        self.layouts.iter().find(|(l, _)| *l == layout).map(|(_, r)| *r).expect("every layout has its chip")
    }

    pub fn note_layout(&self, layout: NoteLayout) -> Rect {
        self.note_layouts.iter().find(|(l, _)| *l == layout).map(|(_, r)| *r).expect("every layout has its chip")
    }

    pub fn holding(&self, held: Held) -> Rect {
        self.held.iter().find(|(h, _)| *h == held).map(|(_, r)| *r).expect("every way has its chip")
    }

    pub fn moving(&self, moves: Moves) -> Rect {
        self.moves.iter().find(|(m, _)| *m == moves).map(|(_, r)| *r).expect("every move has its chip")
    }

    pub fn drum(&self, pitch: Option<u8>) -> Option<Rect> {
        self.drums.iter().find(|(p, _)| *p == pitch).map(|(_, r)| *r)
    }
}

fn chip_w(text: &str) -> f32 {
    (text.chars().count() as f32 * 5.9 + 14.0).ceil()
}

/// Chips in a row from `x`, going on to the next line where they do not fit: their rects and
/// the bottom of the last line.
fn chips_from(left: f32, right: f32, top: f32, names: &[&str]) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (left, top);
    let mut out = Vec::new();
    for name in names {
        let w = chip_w(name);
        if x > left && x + w > right {
            (x, y) = (left, y + CHIP_H + 4.0);
        }
        out.push(Rect::from_min_size(pos2(x, y), vec2(w, CHIP_H)));
        x += w + 3.0;
    }
    (out, y + CHIP_H)
}

impl App {
    /// What the pads of the Editor's item play, while it shows a MIDI item: its drum map's
    /// kit, or its track's notes in the key at the playhead.
    pub(crate) fn trackpad_plays_on(&self, item: ItemId) -> Option<Plays> {
        if let Some(map) = self.drum_map_of(item) {
            return Some(Plays::Drums(map.clone()));
        }
        let track = &self.session.project().item(item)?.track;
        let pads = track.props.pads.unwrap_or_else(|| NotePads::for_track(&track.props.name));
        let props = &self.session.project().props;
        let cursor = self.cursor();
        let key = props.keys.iter().rev().find(|k| props.tempo.bar_start_secs(k.bar) <= cursor + 1e-9).map(|k| k.key);
        Some(Plays::Notes(pads, key.unwrap_or(NO_KEY), key.is_some()))
    }

    /// The item the Trackpad view is on, its track and what its pads play, while the Editor
    /// shows it.
    fn trackpad_shown(&self) -> Option<(ItemId, TrackId, Plays)> {
        if !self.editor.trackpad.on || !self.editor_shown() || self.follow_part().is_some() {
            return None;
        }
        let Target::Midi(item) = self.editor_target() else { return None };
        let plays = self.trackpad_plays_on(item)?;
        Some((item, self.session.project().item(item)?.track.id, plays))
    }

    /// Whether the trackpad is the pads now: the view is shown at Fingers play.
    pub fn trackpad_plays(&self) -> bool {
        !self.editor.trackpad.setting && self.trackpad_shown().is_some()
    }

    /// Fingers on the trackpad now.
    pub fn trackpad_fingers(&self) -> usize {
        self.trackpad.pads().down()
    }

    /// For the tests: a frame of fingers on the trackpad at `secs`, as the framework would
    /// give it: (id, x, y, size), x and y 0 to 1 from the near left corner.
    pub fn touch_trackpad(&mut self, secs: f64, fingers: &[(u64, f32, f32, f32)]) {
        let contacts: Vec<crate::trackpad::Contact> =
            fingers.iter().map(|(id, x, y, size)| crate::trackpad::Contact { id: *id, x: *x, y: *y, size: *size }).collect();
        self.trackpad.pads().frame(secs, None, &contacts);
    }

    /// For the tests: where the song is for a held finger's repeats, on the tests' times.
    pub fn trackpad_clock(&mut self, at: f64, beat: f64, per_sec: f64, step: f64) {
        self.trackpad.pads().clock = Clock { at, beat, per_sec, step };
        self.editor.trackpad.clock_held = true;
    }

    /// Each frame, before the pointer is read: the trackpad plays while the view is at
    /// Fingers play and the window is in front, and the pads follow the map or the key.
    /// Whether a click or a scroll now is the trackpad's.
    pub(crate) fn trackpad_frame(&mut self, focused: bool, now: f64) -> bool {
        let shown = self.trackpad_shown();
        // Moody leaving the front gives the trackpad back.
        if shown.is_some() && !focused && !self.editor.trackpad.setting {
            self.editor.trackpad.setting = true;
        }
        let plays = shown.as_ref().filter(|_| !self.editor.trackpad.setting);
        let track = plays.map(|(_, track, _)| *track);
        if self.editor.trackpad.playing != track {
            self.editor.trackpad.playing = track;
            if track.is_some() {
                self.midi_open = true;
                self.trackpad.connect(self.engine.trackpad_in());
                self.trackpad.start();
            }
            self.route_pad();
        }
        let hold = track.is_some() && self.settings.text("trackpad_hold_pointer") == "on";
        self.trackpad.hold_pointer(hold);
        let channel = plays.map_or(0, |(item, _, _)| self.writing_channel(*item).saturating_sub(1));
        let listen = self.settings.num("trackpad_listen_ms") / 1000.0;
        // The song's beat now, its tempo and the Editor's grid: where a held finger repeats.
        let tempo = self.tempo();
        let beat = tempo.beat_at(self.cursor());
        let per_sec = tempo.bpm_at(beat) / 60.0;
        let step = self.editor_grid();
        let stepping = self.stepping();
        let clock_held = self.editor.trackpad.clock_held;
        let (busy, hits, held, moved) = {
            let mut pads = self.trackpad.pads();
            pads.playing = track.is_some();
            if !pads.playing {
                let at = pads.now();
                pads.frame(at, None, &[]);
            }
            if let Some((_, _, what)) = plays {
                pads.grid = what.grid();
                pads.pitches = what.pitches();
                pads.notes = match what {
                    Plays::Drums(_) => None,
                    Plays::Notes(np, _, _) => Some(Notes { held: np.held, moves: np.moves, slides: np.layout.slides() }),
                };
            }
            (pads.channel, pads.listen, pads.stepping) = (channel, listen, stepping);
            if !clock_held {
                pads.clock = Clock { at: pads.now(), beat, per_sec, step };
            }
            (pads.busy(), pads.take_hits(), pads.held_pads(), pads.moved())
        };
        let view = &mut self.editor.trackpad;
        view.flashes.retain(|(_, _, at)| now - at < 0.25);
        for hit in hits {
            view.flashes.push((hit.pad, hit.vel, now));
            view.last = Some(hit);
        }
        (view.held, view.moved) = (held, moved);
        busy
    }

    /// Where the view's parts are, in the Editor's body left of the grid.
    pub(super) fn trackpad_layout_in(&self, body: Rect, plays: &Plays) -> TrackpadLayout {
        let (cols, rows) = plays.grid();
        let w = PICTURE_W.min((body.height() - picture::WORDS_H - 8.0) * picture::ASPECT).max(80.0);
        let h = w / picture::ASPECT;
        let top = body.top() + ((body.height() - h - picture::WORDS_H) * 0.5).max(4.0);
        let pic = Rect::from_min_size(pos2(body.left() + 4.0 + (PICTURE_W - w) * 0.5, top), vec2(w, h));
        let pads = (0..cols * rows).map(|n| picture::cell(pic, cols, rows, n)).collect();
        let side =
            Rect::from_min_max(pos2(body.left() + PICTURE_W + GAP, body.top()), pos2(body.left() + COLUMN - GAP, body.bottom()));
        let mut out = TrackpadLayout {
            picture: pic,
            cols,
            pads,
            side,
            layouts: Vec::new(),
            note_layouts: Vec::new(),
            key: Rect::NOTHING,
            octave: None,
            held: Vec::new(),
            moves: Vec::new(),
            step: [Rect::NOTHING; 2],
            drums: Vec::new(),
            words: Rect::NOTHING,
        };
        let mut y = side.top() + LABEL_H;
        match plays {
            Plays::Drums(map) => {
                let names: Vec<&str> = Layout::ALL.iter().map(|l| l.name()).collect();
                let (rects, bottom) = chips_from(side.left(), side.right(), y, &names);
                out.layouts = Layout::ALL.into_iter().zip(rects).collect();
                y = bottom + 8.0 + LABEL_H;
                out.step = step_chips(side.left(), y);
                y += CHIP_H + 8.0 + LABEL_H;
                if self.editor.trackpad.setting {
                    let (mut x, mut row_y) = (side.left(), y);
                    let choices = map.notes.iter().map(|(p, n)| (Some(*p), n.as_str())).chain([(None, "Nothing")]);
                    for (pitch, name) in choices {
                        let w = chip_w(name).min(side.width());
                        if x + w > side.right() {
                            x = side.left();
                            row_y += CHIP_H + 4.0;
                        }
                        if row_y + CHIP_H > side.bottom() {
                            break;
                        }
                        out.drums.push((pitch, Rect::from_min_size(pos2(x, row_y), vec2(w, CHIP_H))));
                        x += w + 4.0;
                    }
                    y = row_y + CHIP_H + 8.0;
                }
            }
            Plays::Notes(..) => {
                let names: Vec<&str> = NoteLayout::ALL.iter().map(|l| l.name()).collect();
                let (rects, bottom) = chips_from(side.left(), side.right(), y, &names);
                out.note_layouts = NoteLayout::ALL.into_iter().zip(rects).collect();
                y = bottom + 8.0 + LABEL_H;
                // The key, then the lowest pad between − and +.
                out.key = Rect::from_min_size(pos2(side.left(), y), vec2(side.width(), CHIP_H));
                let at = side.right() - 2.0 * 22.0 - 3.0 - 30.0;
                out.octave = Some([
                    Rect::from_min_size(pos2(at, y), vec2(22.0, CHIP_H)),
                    Rect::from_min_size(pos2(side.right() - 22.0, y), vec2(22.0, CHIP_H)),
                ]);
                y += CHIP_H + 8.0 + LABEL_H;
                let names: Vec<&str> = Held::ALL.iter().map(|h| h.name()).collect();
                let (rects, bottom) = chips_from(side.left(), side.right(), y, &names);
                out.held = Held::ALL.into_iter().zip(rects).collect();
                y = bottom + 8.0 + LABEL_H;
                let names: Vec<&str> = Moves::ALL.iter().map(|m| m.name()).collect();
                let (rects, bottom) = chips_from(side.left(), side.right(), y, &names);
                out.moves = Moves::ALL.into_iter().zip(rects).collect();
                y = bottom + 8.0 + LABEL_H;
                out.step = step_chips(side.left(), y);
                y += CHIP_H + 8.0;
            }
        }
        out.words = Rect::from_min_max(pos2(side.left(), y), pos2(side.right(), side.bottom().max(y)));
        out
    }

    /// A press in the view or on its buttons. Whether it was one.
    pub(super) fn trackpad_press(&mut self, p: Pos2, layout: &EditorLayout) -> bool {
        let Some(item) = layout.item else { return false };
        if layout.trackpad_button.is_some_and(|r| r.contains(p)) {
            self.did(places::TRACKPAD_BUTTON, Kind::Click);
            self.trackpad_command(VIEW, &Value::Null);
            return true;
        }
        if layout.trackpad_play.is_some_and(|r| r.contains(p)) {
            self.did(places::TRACKPAD_MODE, Kind::Click);
            self.trackpad_command(PLAY, &Value::Null);
            return true;
        }
        if layout.trackpad_set.is_some_and(|r| r.contains(p)) {
            self.did(places::TRACKPAD_MODE, Kind::Click);
            self.trackpad_command(SET_PADS, &Value::Null);
            return true;
        }
        let Some(tp) = &layout.trackpad else { return false };
        if p.x >= layout.keys.left() || p.y < tp.side.top() {
            return false;
        }
        if let Some(n) = tp.pads.iter().position(|r| r.contains(p)) {
            self.did(places::TRACKPAD_PAD, Kind::Click);
            self.editor.trackpad.chosen = n;
            let pitches = self.trackpad_plays_on(item).map(|what| what.pitches()).and_then(|p| p.get(n).cloned());
            let ch = self.writing_channel(item).saturating_sub(1);
            for pitch in pitches.unwrap_or_default() {
                self.hear_note(item, pitch, 100, ch, 0.25);
            }
            return true;
        }
        let choice = |act: &str, args: Value| (act.to_string(), args);
        let chosen = None
            .or_else(|| tp.layouts.iter().find(|(_, r)| r.contains(p)).map(|(l, _)| choice(LAYOUT, json!({ "layout": l.key() }))))
            .or_else(|| {
                tp.note_layouts.iter().find(|(_, r)| r.contains(p)).map(|(l, _)| choice(LAYOUT, json!({ "layout": l.key() })))
            })
            .or_else(|| {
                let by = tp.octave.and_then(|[down, up]| [(down, -1), (up, 1)].into_iter().find(|(r, _)| r.contains(p)))?.1;
                Some(choice(OCTAVE, json!({ "by": by })))
            })
            .or_else(|| tp.held.iter().find(|(_, r)| r.contains(p)).map(|(h, _)| choice(HELD, json!({ "held": h.key() }))))
            .or_else(|| tp.moves.iter().find(|(_, r)| r.contains(p)).map(|(m, _)| choice(MOVES, json!({ "moves": m.key() }))));
        if let Some((act, args)) = chosen {
            self.did(places::TRACKPAD_CHOICE, Kind::Click);
            self.trackpad_command(&act, &args);
            return true;
        }
        if let Some(on) = tp.step.iter().position(|r| r.contains(p)) {
            self.did(places::TRACKPAD_CHOICE, Kind::Click);
            if self.stepping() != (on == 1) {
                self.toggle_step();
            }
            return true;
        }
        if let Some((pitch, _)) = tp.drums.iter().find(|(_, r)| r.contains(p)) {
            self.did(places::TRACKPAD_CHOICE, Kind::Click);
            let drum = pitch.map_or(String::new(), |p| p.to_string());
            self.trackpad_command(SET_PAD, &json!({ "pad": self.editor.trackpad.chosen + 1, "drum": drum }));
            return true;
        }
        self.did(places::TRACKPAD_REST, Kind::Click);
        true
    }

    /// Escape while the trackpad plays gives it back. Whether it did.
    pub(super) fn trackpad_escape(&mut self) -> bool {
        if !self.trackpad_plays() {
            return false;
        }
        self.editor.trackpad.setting = true;
        true
    }

    /// The `trackpad.*` actions.
    pub(crate) fn trackpad_command(&mut self, id: &str, args: &Value) {
        let Some(item) = self.editor_item() else {
            self.message = "the trackpad plays the Editor's track: show a MIDI item in the Editor".into();
            return;
        };
        let drums = self.drum_map_of(item).is_some();
        let track = self.session.project().item(item).map(|p| p.track.id.to_string()).unwrap_or_default();
        let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or("").to_string();
        let view = &mut self.editor.trackpad;
        match id {
            VIEW => {
                view.on = !view.on;
                view.setting = false;
            }
            PLAY => (view.on, view.setting) = (true, false),
            SET_PADS => (view.on, view.setting) = (true, true),
            LAYOUT if !drums => {
                let key = text("layout");
                if NoteLayout::from_key(&key).is_none() {
                    self.message = format!("“{key}” is no layout of the notes: strip, octaves, fourths or chords");
                    return;
                }
                self.act("track.set_pads", json!({ "track": track, "layout": key }));
            }
            LAYOUT => {
                let key = text("layout");
                let Some(layout) = Layout::from_key(&key) else {
                    self.message = format!("“{key}” is no layout of the pads: 3c, 2x3, 2x4 or 3x4");
                    return;
                };
                view.chosen = view.chosen.min(layout.pads() - 1);
                _ = self.change_map("Choose the pads", |map| {
                    map.pads.layout = Some(layout);
                    Ok(())
                });
            }
            OCTAVE | HELD | MOVES if drums => {
                self.message = "a drum's pad plays its row: octaves, holding and moving are the notes' settings".into();
            }
            OCTAVE => {
                let by = args.get("by").and_then(Value::as_f64).unwrap_or(0.0);
                self.act("track.set_pads", json!({ "track": track, "octave_by": by }));
            }
            HELD => self.act("track.set_pads", json!({ "track": track, "held": text("held") })),
            MOVES => self.act("track.set_pads", json!({ "track": track, "moves": text("moves") })),
            SET_PAD if !drums => {
                self.message = "the notes' pads play the key in force: change the key in the Key lane, or the layout".into();
            }
            SET_PAD => {
                let pad = args.get("pad").and_then(Value::as_f64).unwrap_or(0.0);
                let drum = match args.get("drum") {
                    Some(Value::String(s)) => s.trim().to_string(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                _ = self.change_map("Set a pad", |map| {
                    let layout = map.pad_layout();
                    if pad < 1.0 || pad.fract() != 0.0 || pad as usize > layout.pads() {
                        return Err(format!("a pad of {} is 1 to {}", layout.name(), layout.pads()));
                    }
                    let pitch = if drum.is_empty() || drum.eq_ignore_ascii_case("nothing") {
                        None
                    } else {
                        let by_pitch = super::maps::parse_pitch(&drum).filter(|p| map.name_of(*p).is_some());
                        let by_name = map.notes.iter().find(|(_, n)| n.eq_ignore_ascii_case(&drum)).map(|(p, _)| *p);
                        Some(by_pitch.or(by_name).ok_or_else(|| format!("the drum map has no row “{drum}”"))?)
                    };
                    map.set_pad(layout, pad as usize - 1, pitch);
                    Ok(())
                });
            }
            _ => {}
        }
    }

    /// The view: the picture of the pads and the settings beside it.
    pub(super) fn draw_trackpad(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let (Some(tp), Some(item)) = (&layout.trackpad, layout.item) else { return };
        let Some(plays) = self.trackpad_plays_on(item) else { return };
        let Some(placed) = self.session.project().item(item) else { return };
        let t = &self.theme;
        let view = &self.editor.trackpad;
        let now = painter.ctx().input(|i| i.time);
        let [r, g, b] = t.track_colour_of(&self.session.project().tracks_flat(), placed.track.id);
        let accent = eframe::egui::Color32::from_rgb(r, g, b);
        let pitches = plays.pitches();
        // What each pad says: a drum's name; a note and its octave; a chord.
        let names: Vec<(Option<String>, Option<String>, bool)> = match &plays {
            Plays::Drums(map) => {
                pitches.iter().map(|p| (p.first().and_then(|p| map.name_of(*p)).map(String::from), None, false)).collect()
            }
            Plays::Notes(np, key, _) => pitches
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let root = np.is_root(*key, k);
                    match p.as_slice() {
                        [] => (None, None, false),
                        [one] => {
                            let name = note_name(*one);
                            let (letter, octave) =
                                name.split_at(name.find(|c: char| c.is_ascii_digit() || c == '-').unwrap_or(name.len()));
                            let sub = if np.layout == NoteLayout::Chords { format!("bass {octave}") } else { octave.to_string() };
                            (Some(letter.to_string()), Some(sub), root)
                        }
                        chord => (Some(chord_name(chord)), None, root),
                    }
                })
                .collect(),
        };
        let pads: Vec<picture::Pad> = names
            .iter()
            .enumerate()
            .map(|(k, (name, sub, root))| {
                let flash = view.flashes.iter().filter(|(pad, _, _)| *pad == k).map(|(_, v, at)| picture::flash(*v, now - at));
                let held = view.held.iter().filter(|(pad, _)| *pad == k).map(|(_, v)| picture::held(*v));
                picture::Pad {
                    name: name.as_deref(),
                    sub: sub.as_deref(),
                    root: *root,
                    lit: flash.chain(held).fold(0.0, f32::max),
                    chosen: view.setting && view.chosen == k && matches!(plays, Plays::Drums(_)),
                }
            })
            .collect();
        let words = match (&plays, view.setting) {
            (Plays::Drums(_), true) => "Set pads: click a pad, then choose its drum",
            (Plays::Notes(..), true) => "Pointer: a click on a pad sounds it",
            _ => "The edge nearest you · Esc gives the trackpad back",
        };
        picture::pads(painter, t, tp.picture, tp.cols, &pads, accent, words);
        if let Some((pad, _)) = view.held.first().filter(|_| view.moved > 0.0)
            && let Some(cell) = tp.pads.get(*pad)
        {
            picture::moved(painter, t, *cell, view.moved);
        }
        if !view.flashes.is_empty() || !view.held.is_empty() {
            painter.ctx().request_repaint();
        }

        let side = tp.side;
        let label = |r: Rect, text: &str| {
            painter.text(
                pos2(side.left(), r.top() - 3.0),
                Align2::LEFT_BOTTOM,
                text.to_uppercase(),
                FontId::proportional(9.0),
                t.faint,
            )
        };
        let state = |r: Rect| State::at(r, hover, false);
        let chips = |rects: &[Rect], names: &[&str], on: &dyn Fn(usize) -> bool| {
            // A group's ground under each line of it.
            let mut line: Vec<Rect> = Vec::new();
            for r in rects.iter().chain([&Rect::NOTHING]) {
                if line.last().is_some_and(|l| (l.top() - r.top()).abs() > 1.0 || *r == Rect::NOTHING) {
                    kit::button::group(painter, t, line[0], *line.last().expect("one"));
                    line.clear();
                }
                line.push(*r);
            }
            for (k, (r, name)) in rects.iter().zip(names).enumerate() {
                kit::button::grouped(painter, t, *r, name, state(*r), on(k));
            }
        };
        label(tp.step[0], "Step input");
        chips(&tp.step, &["Off", "On"], &|k| self.stepping() == (k == 1));
        let small = FontId::proportional(10.0);
        let mut y = tp.words.top();
        let note = match &plays {
            Plays::Drums(map) => {
                let chosen_layout = map.pad_layout();
                label(tp.layouts[0].1, "Pads");
                let rects: Vec<Rect> = tp.layouts.iter().map(|(_, r)| *r).collect();
                let names: Vec<&str> = tp.layouts.iter().map(|(l, _)| l.name()).collect();
                chips(&rects, &names, &|k| tp.layouts[k].0 == chosen_layout);
                if view.setting {
                    let chosen = pitches.get(view.chosen).and_then(|p| p.first()).copied();
                    if let Some((_, first)) = tp.drums.first() {
                        label(*first, &format!("Pad {} plays", view.chosen + 1));
                    }
                    for (pitch, r) in &tp.drums {
                        let name = pitch.and_then(|p| map.name_of(p)).unwrap_or("Nothing");
                        kit::button::text(painter, t, *r, name, state(*r), *pitch == chosen);
                    }
                } else {
                    let says = match view.last {
                        Some(hit) => format!(
                            "{}, {}. Put a finger down: the pad under it plays, as loud as the finger lands.",
                            hit.pitch.and_then(|p| map.name_of(p)).unwrap_or("Nothing"),
                            hit.vel
                        ),
                        None => "Put a finger down: the pad under it plays, as loud as the finger lands.".into(),
                    };
                    let galley = painter.layout(says, small.clone(), t.dim, side.width() - 4.0);
                    let h = galley.size().y;
                    painter.galley(pos2(side.left(), y), galley, t.dim);
                    y += h + 8.0;
                }
                format!(
                    "Kept with the drum map “{}”: the same kit has the same pads in every project. Soft to loud: Settings › Trackpad.",
                    map.name
                )
            }
            Plays::Notes(np, key, keyed) => {
                label(tp.note_layouts[0].1, "Pads");
                let rects: Vec<Rect> = tp.note_layouts.iter().map(|(_, r)| *r).collect();
                let names: Vec<&str> = tp.note_layouts.iter().map(|(l, _)| l.name()).collect();
                chips(&rects, &names, &|k| tp.note_layouts[k].0 == np.layout);
                label(tp.key, if *keyed { "In key" } else { "No key: C major" });
                let key_name = format!("{} {}", Key::root_name(key.root), key.scale.name().to_lowercase());
                painter.text(
                    pos2(side.left(), tp.key.center().y),
                    Align2::LEFT_CENTER,
                    key_name,
                    FontId::proportional(11.0),
                    t.text,
                );
                if let Some([down, up]) = tp.octave {
                    let lowest = pitches.iter().find_map(|p| p.first()).copied();
                    kit::button::text(painter, t, down, "−", state(down), false);
                    kit::button::text(painter, t, up, "+", state(up), false);
                    let mid = pos2((down.right() + up.left()) * 0.5, down.center().y);
                    let says = lowest.map_or("–".into(), note_name);
                    painter.text(mid, Align2::CENTER_CENTER, says, FontId::proportional(11.0), t.text);
                    painter.text(pos2(down.left() - 6.0, mid.y), Align2::RIGHT_CENTER, "from", FontId::proportional(10.0), t.dim);
                }
                label(tp.held[0].1, "A held finger");
                let rects: Vec<Rect> = tp.held.iter().map(|(_, r)| *r).collect();
                let names: Vec<&str> = tp.held.iter().map(|(h, _)| h.name()).collect();
                chips(&rects, &names, &|k| tp.held[k].0 == np.held);
                label(tp.moves[0].1, "Moved up while held");
                let rects: Vec<Rect> = tp.moves.iter().map(|(_, r)| *r).collect();
                let names: Vec<&str> = tp.moves.iter().map(|(m, _)| m.name()).collect();
                chips(&rects, &names, &|k| tp.moves[k].0 == np.moves);
                let says = match view.last {
                    Some(hit) => {
                        let what = pitches.get(hit.pad).map_or(String::new(), |p| match p.as_slice() {
                            [one] => note_name(*one),
                            chord => chord_name(chord),
                        });
                        format!("{what}, {}.", hit.vel)
                    }
                    None if np.layout == NoteLayout::Chords => {
                        "Near row: the bass note. Then the triad, then the seventh.".into()
                    }
                    None => "Every pad is in the key: no wrong notes. The root's pads are tinted.".into(),
                };
                let galley = painter.layout(says, small.clone(), t.dim, side.width() - 4.0);
                let h = galley.size().y;
                if y + h <= side.bottom() {
                    painter.galley(pos2(side.left(), y), galley, t.dim);
                }
                y += h + 8.0;
                "Kept with the track. Soft to loud: Settings › Trackpad.".to_string()
            }
        };
        let note = self.trackpad.pads().trouble.clone().unwrap_or(note);
        let galley = painter.layout(note, FontId::proportional(9.5), t.faint, side.width() - 4.0);
        if y + galley.size().y <= side.bottom() && !(view.setting && matches!(plays, Plays::Drums(_))) {
            painter.galley(pos2(side.left(), y), galley, t.faint);
        }
    }

    /// The status line's words while the trackpad plays.
    pub(crate) fn trackpad_status(&self) -> Option<String> {
        let (item, _, _) = self.trackpad_shown().filter(|_| !self.editor.trackpad.setting)?;
        let name = self.session.project().item(item)?.track.props.name.clone();
        Some(format!("The trackpad plays {name} · Esc gives it back"))
    }
}

/// Step input's Off and On at `left`, `top`.
fn step_chips(left: f32, top: f32) -> [Rect; 2] {
    [Rect::from_min_size(pos2(left, top), vec2(36.0, CHIP_H)), Rect::from_min_size(pos2(left + 39.0, top), vec2(36.0, CHIP_H))]
}
