//! The Pitch view of an audio item (16a, step 3): the notes of a voice, found in the item's
//! own sound, on the piano roll's rows.
//!
//! Its pitch is found the first time the view is shown on a file, on the analyser's thread
//! (`Analyser::find_pitch`), and kept in the cache with the file's other analysis; until
//! then the view says how far it has got. The notes are cut from it with the file's
//! transients (`moody_analysis::notes`). Each is a bar on the row of its centre, as thick
//! as it is loud, placed where it is heard (through the item's warp), with the pitch as
//! heard drawn through it; what has sound and no pitch is a faint stroke between them.
//!
//! A note is shifted here (step 4): dragged up and down, or by the arrow keys, each one
//! undo step of `pitch.shift_notes`; `⌫` puts it back as sung. The item keeps the values
//! (`moody_model::PitchEdits`), the engine plays the curve made from them, and the view
//! draws the same curve: the pitch as heard, with what was sung faint behind an edited note.

use super::draw::text_in;
use super::press::{EdPress, Release};
use super::wave::{AudioView, WaveLayout, source_of, time_of};
use super::{EditorLayout, EditorRow, Target, is_black, pitch_name};
use crate::app::App;
use crate::gestures::{CMD, Kind, SHIFT, editor as places};
use eframe::egui::{Align2, CornerRadius, FontId, Modifiers, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_analysis::{Curve, Note, Pitch, Vibrato, curve, heard_centre, item_notes, midi_of, sung_share, unpitched};
use moody_model::{Item, ItemId, NoteValues, PitchEdits, SourceId};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What the Pitch view shows of a source: its pitch, the notes found in it and the
/// stretches with sound and no pitch.
#[derive(Debug)]
pub struct Found {
    pub pitch: Arc<Pitch>,
    pub notes: Vec<Note>,
    pub unpitched: Vec<(f64, f64)>,
}

/// The item the Pitch view shows, as its edits make it (made again when they change).
#[derive(Debug)]
pub(crate) struct Shown {
    item: ItemId,
    edits: PitchEdits,
    found: Arc<Found>,
    curve: Curve,
}

/// The Pitch view's own parts.
#[derive(Clone, Debug, Default)]
pub struct PitchLayout {
    /// The notes found that the item plays and that are in sight, by their place among the
    /// source's notes, each with its bar.
    pub notes: Vec<(usize, Rect)>,
    /// The notes selected, by their place among the source's notes.
    pub selected: BTreeSet<usize>,
    /// How far finding the pitch has got, 0 to 1, while it is being found.
    pub finding: Option<f64>,
    /// Less than a third of the item is sung: what was found is drawn faint.
    pub no_single_pitch: bool,
    /// The head's buttons, where they fit.
    pub head: Vec<(super::PitchButton, Rect)>,
    /// The ends' handles of the notes selected: the note, its end, where.
    pub handles: Vec<(usize, super::NoteEnd, Pos2)>,
    /// The formant handles of the notes selected, and of those whose formants are moved.
    pub formants: Vec<super::FormantHandle>,
    /// The cuts between notes that touch, in sight.
    pub cuts: Vec<super::PitchCut>,
}

/// Under this share of the item sung, it has no single pitch.
const LEAST_SUNG: f64 = 1.0 / 3.0;
/// A note's bar is this share of its row thick at these levels and quieter or louder, so
/// it follows the rows' zoom as the piano roll's notes do; never under `THINNEST` points.
const THIN: f32 = 0.3;
const THICK: f32 = 0.8;
const THINNEST: f32 = 2.0;
const QUIET_DB: f32 = -40.0;
const LOUD_DB: f32 = -6.0;
/// The pitch line takes a point at most this often, points across.
const LINE_STEP: f32 = 1.5;
/// A centre at least this many cents from its semitone lies between two.
const BETWEEN: f64 = 30.0;
/// How strong the sound behind the notes is drawn: a share of the text colour.
const WAVE_INK: f32 = 0.1;
/// A press this near a note's bar, up or down, takes it: a thin one is hard to hit.
const NOTE_REACH: f32 = 2.0;
/// A drag of a note starts past this many points.
const DRAG_FROM: f32 = 3.0;
/// What the arrow keys shift by, semitones: `⌥`, and `⌥⇧`.
const KEY_CENTS: f64 = 0.05;
const KEY_CENT: f64 = 0.01;

/// "A3 −23 ct": the semitone nearest `midi` and how far it is from it.
fn cents_name(midi: f64) -> String {
    let near = midi.round().clamp(0.0, 127.0);
    let cents = ((midi - near) * 100.0).round();
    format!("{} {} ct", pitch_name(near as u8), signed(cents, 0))
}

/// `x` with its sign, a true minus, to `places` decimals: "+2", "−0.05", "0".
fn signed(x: f64, places: usize) -> String {
    let text = format!("{:.*}", places, x.abs());
    if text.trim_start_matches(['0', '.']).is_empty() {
        return text;
    }
    format!("{}{text}", if x < 0.0 { "−" } else { "+" })
}

/// Note `n` of `found` as `item` plays it: its centre moved, its vibrato scaled.
fn heard_note(found: &Found, item: &Item, n: usize) -> (Note, NoteValues) {
    let note = &found.notes[n];
    let v = item.pitch.values_in(note.from, note.to);
    let vibrato = note.vibrato.filter(|_| v.vibrato > 0.0).map(|w| Vibrato { cents: w.cents * v.vibrato, ..w });
    (Note { centre: heard_centre(note.centre, &v), vibrato, ..note.clone() }, v)
}

/// What is written beside a note: "A3 −23 ct", "A3 +45 ct · between A3 and A#3", with its
/// vibrato after: "± 35 ct · 5.5 Hz".
pub fn note_label(note: &Note) -> String {
    let near = note.centre.round().clamp(0.0, 127.0);
    let cents = ((note.centre - near) * 100.0).round();
    let name = pitch_name(near as u8);
    let mut text = cents_name(note.centre);
    if cents.abs() >= BETWEEN {
        let other = if cents > 0.0 { near + 1.0 } else { near - 1.0 }.clamp(0.0, 127.0) as u8;
        let (lo, hi) = if cents > 0.0 { (name, pitch_name(other)) } else { (pitch_name(other), name) };
        text += &format!(" · between {lo} and {hi}");
    }
    if let Some(v) = note.vibrato {
        text += &format!(" · ±{:.0} ct · {:.1} Hz", v.cents, v.hz);
    }
    text
}

impl EditorLayout {
    /// The height of `midi` (a pitch with cents) in the Pitch view: a semitone a row, each
    /// whole pitch in the middle of its row.
    pub fn pitch_y(&self, midi: f64) -> f32 {
        self.notes.top() + (127.0 - midi as f32 - self.top + 0.5) * self.row_h
    }

    /// The Pitch view's parts, when it is the view shown.
    pub fn pitch(&self) -> Option<&PitchLayout> {
        self.audio.as_ref().filter(|w| w.view == AudioView::Pitch).and_then(|w| w.pitch.as_ref())
    }

    /// The bar of note `n` of the source, when it is in sight.
    pub fn found_note(&self, n: usize) -> Option<Rect> {
        self.pitch()?.notes.iter().find(|(i, _)| *i == n).map(|(_, r)| *r)
    }
}

/// The stretch of its source an item plays, seconds of the source, in order.
fn source_span(item: &Item) -> (f64, f64) {
    let (a, b) = (source_of(item, item.start), source_of(item, (item.end() - 1e-6).max(item.start)));
    (a.min(b), a.max(b))
}

impl App {
    /// Takes in the pitches found and finds their notes once the file's transients are in
    /// too; asks for the pitch of the item the Pitch view shows, and of every item whose
    /// notes were changed, when it has none yet; makes the curve the view's item is heard with.
    pub(crate) fn tick_pitch(&mut self) {
        for (id, pitch) in self.analyser.take_pitch() {
            self.editor.pitches.insert(id, pitch);
        }
        let ready: Vec<SourceId> = (self.editor.pitches.keys())
            .filter(|id| !self.editor.found.contains_key(id) && self.session.analysis(**id).is_some())
            .copied()
            .collect();
        for id in ready {
            let pitch = Arc::clone(&self.editor.pitches[&id]);
            // The core finds the notes, to edit them by; the engine tunes by the same ones.
            self.session.set_pitch(id, Arc::clone(&pitch));
            let Some(sung) = self.session.sung(id).cloned() else { continue };
            self.media.set_sung(id, Arc::clone(&sung));
            self.synced = None;
            let unpitched = unpitched(&pitch);
            self.editor.found.insert(id, Arc::new(Found { pitch, notes: sung.notes.clone(), unpitched }));
        }
        self.ask_tuned();
        if !self.editor_shown() {
            return;
        }
        let Target::Audio(id) = self.editor_target() else { return };
        let Some(placed) = self.session.project().item(id) else { return };
        let Some(source) = placed.item.source().filter(|_| self.editor.pitch.contains(&placed.track.id)) else { return };
        let item = placed.item.clone();
        if let (Some(sung), Some(of_source)) = (self.session.sung(source), self.editor.found.get(&source))
            && !self.editor.shown.as_ref().is_some_and(|s| s.item == id && s.edits == item.pitch)
        {
            let notes = if item.pitch.is_recut() { item_notes(sung, &item.pitch) } else { sung.notes.clone() };
            let found = Arc::new(Found { pitch: Arc::clone(&sung.pitch), notes, unpitched: of_source.unpitched.clone() });
            // A cut or a join renumbers the notes: the selection stays on the same ones,
            // by where each was sung.
            if let (Some(was), Some((at, selected))) = (&self.editor.shown, &mut self.editor.pitch_sel)
                && was.item == id
                && *at == id
                && was.found.notes.len() != found.notes.len()
            {
                let middles = selected.iter().filter_map(|n| was.found.notes.get(*n)).map(|n| 0.5 * (n.from + n.to));
                *selected = middles.filter_map(|s| found.notes.iter().position(|n| n.from <= s && s < n.to)).collect();
            }
            let curve = curve(sung, &item.pitch);
            self.editor.shown = Some(Shown { item: id, edits: item.pitch.clone(), found, curve });
        }
        self.ask_pitch(source);
    }

    /// What the Pitch view shows of `item`: its file's pitch and the item's own notes.
    pub(super) fn pitch_found(&self, item: &Item) -> Option<Arc<Found>> {
        if let Some(shown) = self.editor.shown.as_ref().filter(|s| s.item == item.id && s.edits == item.pitch) {
            return Some(Arc::clone(&shown.found));
        }
        let source = item.source()?;
        let of_source = self.editor.found.get(&source)?;
        if !item.pitch.is_recut() {
            return Some(Arc::clone(of_source));
        }
        let sung = self.session.sung(source)?;
        let notes = item_notes(sung, &item.pitch);
        Some(Arc::new(Found { pitch: Arc::clone(&of_source.pitch), notes, unpitched: of_source.unpitched.clone() }))
    }

    /// The shift `item` is heard with, once made.
    pub(super) fn shown_curve(&self, item: &Item) -> Option<&Curve> {
        self.editor.shown.as_ref().filter(|s| s.item == item.id).map(|s| &s.curve)
    }

    /// Finds the pitch of `source` on the analyser's thread, once, when its sound is in:
    /// whether it has been asked for.
    fn ask_pitch(&mut self, source: SourceId) -> bool {
        if self.analyser.pitch_asked(source) {
            return true;
        }
        let hash = self.session.project().source(source).map(|s| s.hash.clone());
        let (Some(audio), Some(hash)) = (self.media.get(source).cloned(), hash) else { return false };
        self.analyser.find_pitch(source, hash, audio);
        true
    }

    /// An item whose notes were changed is heard as sung until its notes are found: asks
    /// for the pitch of each, as a project is opened or the edits come in by undo or paste.
    fn ask_tuned(&mut self) {
        let revision = self.session.revision();
        if self.editor.tuned_rev != Some(revision) {
            self.editor.tuned_rev = Some(revision);
            let project = self.session.project();
            let tuned = project.all_tracks().into_iter().flat_map(|t| t.items()).filter(|i| !i.pitch.is_empty());
            self.editor.tuned = tuned.filter_map(Item::source).filter(|s| !self.editor.found.contains_key(s)).collect();
        }
        let tuned = std::mem::take(&mut self.editor.tuned);
        self.editor.tuned = tuned.into_iter().filter(|s| !self.ask_pitch(*s)).collect();
    }

    /// Another project is opened: a new session knows no notes. The pitches found are
    /// kept, by file, and their notes are found again for it as they are needed.
    pub(crate) fn forget_pitch(&mut self) {
        let e = &mut self.editor;
        e.found.clear();
        (e.pitch_sel, e.pitch_fitted, e.shown, e.tuned_rev) = (None, None, None, None);
        e.tuned.clear();
    }

    /// Whether the Editor shows an audio item in the Pitch view.
    pub(crate) fn editor_pitch_view(&self) -> bool {
        let Some(id) = self.editor_audio() else { return false };
        self.session.project().item(id).is_some_and(|p| self.editor.pitch.contains(&p.track.id))
    }

    /// The rows, the notes and what the Pitch view says, for `item`.
    pub(super) fn pitch_layout(&self, out: &mut EditorLayout, item: &Item) {
        out.key_changes = self.editor_keys();
        out.key = out.key_at(self.cursor());
        out.row_h = self.editor.piano_row;
        out.total_rows = 128;
        out.top = self.editor.top.clamp(0.0, out.most_top());
        let (keys, notes) = (out.keys, out.notes);
        for n in (out.top.floor() as usize)..128 {
            let y = notes.top() + (n as f32 - out.top) * out.row_h;
            if y >= notes.bottom() - 0.01 {
                break;
            }
            let pitch = 127 - n as u8;
            out.rows.push(EditorRow {
                pitch,
                name: pitch_name(pitch),
                black: is_black(pitch),
                key: Rect::from_min_max(pos2(keys.left(), y), pos2(keys.right(), y + out.row_h)),
                lane: Rect::from_min_max(pos2(notes.left(), y), pos2(notes.right(), y + out.row_h)),
            });
        }
        let mut layout = PitchLayout { head: self.pitch_head(out), ..Default::default() };
        let source = item.source();
        match self.pitch_found(item) {
            Some(found) => {
                let (a, b) = source_span(item);
                layout.no_single_pitch = sung_share(&found.notes, a, b) < LEAST_SUNG;
                for (i, note) in found.notes.iter().enumerate().filter(|(_, n)| n.to > a && n.from < b) {
                    let (x0, x1) = (out.x_of(time_of(item, note.from.max(a))), out.x_of(time_of(item, note.to.min(b))));
                    let loud = ((note.level_db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0);
                    let h = ((THIN + (THICK - THIN) * loud) * out.row_h).max(THINNEST);
                    let y = out.pitch_y(heard_note(&found, item, i).0.centre.round());
                    let bar =
                        Rect::from_min_max(pos2(x0.min(x1), y - h * 0.5), pos2(x0.max(x1).max(x0.min(x1) + 1.0), y + h * 0.5));
                    if bar.intersects(notes) {
                        layout.notes.push((i, bar));
                    }
                }
            }
            None => layout.finding = Some(source.and_then(|s| self.analyser.pitch_progress(s)).unwrap_or(0.0)),
        }
        if let Some((id, selected)) = &self.editor.pitch_sel
            && *id == item.id
        {
            layout.selected = selected.clone();
        }
        if let Some(w) = &mut out.audio {
            w.pitch = Some(layout);
        }
        if let Some(found) = self.pitch_found(item) {
            let (handles, cuts) = (self.pitch_handles(out, item, &found), self.pitch_cuts(out, item, &found));
            let formants = self.pitch_formants(out, item);
            if let Some(view) = out.audio.as_mut().and_then(|w| w.pitch.as_mut()) {
                (view.handles, view.cuts, view.formants) = (handles, cuts, formants);
            }
        }
    }

    /// Puts the notes found in the middle of the rows, once per item, when they are in.
    pub(super) fn fit_pitch_rows(&mut self, zone: Rect, item: &Item) {
        if self.editor.pitch_fitted == Some(item.id) {
            return;
        }
        let layout = self.editor_layout_in(zone);
        if layout.pitch().is_none() {
            return;
        }
        let Some(found) = self.pitch_found(item) else { return };
        let (a, b) = source_span(item);
        let centres = found.notes.iter().filter(|n| n.to > a && n.from < b).map(|n| n.centre.round());
        let (lo, hi) = centres.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c), hi.max(c)));
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (60.0, 72.0) };
        let shown = layout.rows_in_sight().floor().max(1.0);
        // Row n is pitch 127 − n.
        let top = (127.0 - (lo + hi) as f32 * 0.5 - shown * 0.5).round();
        self.editor.top = top.min(127.0 - hi as f32).clamp(0.0, layout.most_top());
        self.editor.pitch_fitted = Some(item.id);
    }

    /// A press in the Pitch view. On a note: `⌥` cuts it; otherwise the notes selected with
    /// it are taken to be moved up and down, and let go unmoved it selects. A cut and a
    /// note's end are taken first (`pitch_cuts.rs`). Elsewhere a band selects, or let go
    /// unmoved the playhead is placed.
    pub(super) fn pitch_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, mods: Modifiers, now: f64) {
        let Some(view) = layout.pitch().filter(|_| layout.notes.contains(p)) else {
            return self.did(places::REST, Kind::Click);
        };
        let hit = view.notes.iter().rev().find(|(_, r)| r.expand2(vec2(0.0, NOTE_REACH)).contains(p)).map(|(n, _)| *n);
        let found = self.pitch_found(item);
        // `⌘⌥` on a note's end stretches it, over the handle there.
        let stretch = mods.alt && mods.command && !mods.shift;
        if stretch
            && let Some(found) = &found
            && self.pitch_cut_press(p, layout, item, found, hit, mods, now)
        {
            return;
        }
        if self.pitch_end_press(p, layout, item, now) || self.pitch_formant_press(p, layout, item, mods.shift, now) {
            return;
        }
        let Some(found) = found else { return self.did(places::PITCH_GROUND, Kind::Click) };
        if !stretch && self.pitch_cut_press(p, layout, item, &found, hit, mods, now) {
            return;
        }
        let Some(n) = hit else {
            self.press_on(places::PITCH_GROUND);
            let (add, base) = (mods.shift || mods.command, view.selected.clone());
            self.editor.press = EdPress::PitchBand { at: p, item: item.id, base, add, moved: false };
            return;
        };
        self.press_on(places::PITCH_NOTE);
        // `⌥` alone cuts a sung note at the pointer: audio is cut, never drawn (`#tools`).
        if mods.alt && !mods.shift && !mods.command {
            self.does(Kind::Click);
            return self.act("pitch.split_note", json!({ "item": item.id.to_string(), "at": layout.time_at(p.x) }));
        }
        let mut selected = view.selected.clone();
        // As notes in the piano roll: a selected note keeps the others until let go unmoved.
        let release = match (mods.shift || mods.command, selected.contains(&n)) {
            (false, false) => {
                selected = [n].into();
                Release::Keep
            }
            (false, true) => Release::Only,
            (true, false) => {
                selected.insert(n);
                Release::Keep
            }
            (true, true) => Release::Remove,
        };
        let times = note_times(&found, item, &selected);
        self.editor.pitch_sel = Some((item.id, selected));
        let grabbed = (n, heard_note(&found, item, n).0.centre);
        let start = time_of(item, found.notes[n].from.max(source_span(item).0));
        self.editor.press = EdPress::PitchMove { at: p, item: item.id, times, grabbed, start, release, moved: false };
    }

    /// The notes pressed in the Pitch view dragged to `p`: up and down a semitone a row,
    /// with `fine` (`⌘`, read every frame) to the cent.
    /// `fine` (`⌘`) is to the cent and not snapped in time; `one_way` (`⇧`) keeps the
    /// direction the pointer has gone further. Both are read every frame.
    pub(super) fn pitch_drag(&mut self, p: Pos2, layout: &EditorLayout, fine: bool, one_way: bool) {
        let EdPress::PitchMove { at, item, times, grabbed, start, moved, .. } = &mut self.editor.press else { return };
        let started = !*moved && (p - *at).length() > DRAG_FROM;
        *moved |= started;
        if !*moved {
            return;
        }
        let (at, item, times, (_, from), start) = (*at, *item, times.clone(), *grabbed, *start);
        if started {
            self.does_live(Kind::Drag, CMD | SHIFT);
        }
        let (mut dx, mut dy) = (p.x - at.x, at.y - p.y);
        if one_way {
            if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
        }
        let rows = (dy / layout.row_h) as f64;
        let by = if fine { (rows * 100.0).round() / 100.0 } else { rows.round() };
        let to = from + by;
        // The note pressed starts on the grid line it is dragged to, once it is dragged
        // sideways: a sung note is seldom on the grid, and a drag up or down keeps its time.
        let later = match dx.abs() > DRAG_FROM {
            true => {
                self.place_on(start + layout.time_at(at.x + dx) - layout.time_at(at.x), self.snaps(fine), self.editor_grid())
                    - start
            }
            false => 0.0,
        };
        let later = if later.abs() < 1e-9 { 0.0 } else { later };
        let pitch = match fine {
            true => format!("{} · {}", cents_name(to), signed(by, 2)),
            false => format!("{} · {}", pitch_name(to.round().clamp(0.0, 127.0) as u8), signed(by, 0)),
        };
        self.editor.label =
            Some(if later == 0.0 { pitch } else { format!("{pitch} · {} s", signed(later, if fine { 3 } else { 2 })) });
        if by == 0.0 && later == 0.0 {
            // Back where it was: nothing to preview, and a move by nothing is refused.
            if self.session.previewing() {
                self.session.cancel_preview();
            }
            return;
        }
        self.editor_preview("pitch.move_notes", json!({ "item": item.to_string(), "notes": times, "by": by, "later": later }));
    }

    /// A band in the Pitch view dragged to `p`: the notes it touches are selected.
    pub(super) fn pitch_band(&mut self, p: Pos2, layout: &EditorLayout) {
        let EdPress::PitchBand { at, item, base, add, moved } = &mut self.editor.press else { return };
        let started = !*moved && (p - *at).length() > DRAG_FROM;
        *moved |= started;
        if !*moved {
            return;
        }
        let (band, item, add, mut selected) = (Rect::from_two_pos(*at, p), *item, *add, base.clone());
        if started {
            self.does(Kind::Drag);
        }
        if !add {
            selected.clear();
        }
        if let Some(view) = layout.pitch() {
            selected.extend(view.notes.iter().filter(|(_, r)| r.intersects(band)).map(|(n, _)| *n));
        }
        self.editor.pitch_sel = Some((item, selected));
    }

    /// The notes pressed in the Pitch view let go: unmoved, a click that selects.
    pub(super) fn pitch_release(&mut self, press: &EdPress) {
        let EdPress::PitchMove { item, grabbed: (n, _), release, moved: false, .. } = *press else { return };
        self.does(Kind::Click);
        let Some((_, selected)) = self.editor.pitch_sel.as_mut().filter(|(at, _)| *at == item) else { return };
        match release {
            Release::Only => *selected = [n].into(),
            Release::Remove => _ = selected.remove(&n),
            Release::Keep => {}
        }
    }

    /// A key of the Editor in the Pitch view, on the notes selected: `↑` `↓` (the notes'
    /// keys in the piano roll) shift them a semitone, with `⇧` an octave, `⌥` 5 cents and
    /// `⌥⇧` a cent (the velocity's keys there); `⌫` puts them back as sung; `⌘A` selects
    /// every note. What it runs, or None when it ran nothing.
    pub(super) fn pitch_key(&mut self, id: &str, args: &Value) -> Option<(String, Value)> {
        if !matches!(id, "note.move" | "note.adjust_velocity" | "note.delete" | "editor.select_all") {
            // Q, V and E are the head's, run as commands of the Editor (`pitch_command`).
            return Some((id.to_string(), args.clone()));
        }
        let item = self.session.project().item(self.editor_audio()?)?.item.clone();
        let Some(found) = self.pitch_found(&item) else {
            self.message = "the notes are still being found".into();
            return None;
        };
        if id == "editor.select_all" {
            let (a, b) = source_span(&item);
            let all = (0..found.notes.len()).filter(|n| found.notes[*n].to > a && found.notes[*n].from < b).collect();
            self.editor.pitch_sel = Some((item.id, all));
            return None;
        }
        let selected = self.editor.pitch_sel.as_ref().filter(|(at, s)| *at == item.id && !s.is_empty());
        let Some((_, selected)) = selected else {
            self.message =
                "select a note first: ↑ and ↓ shift it a semitone (⇧ an octave, ⌥ 5 cents), ⌫ puts it back as sung".into();
            return None;
        };
        let mut over = json!({ "item": item.id.to_string(), "notes": note_times(&found, &item, selected) });
        let by = |key: &str| args.get(key).and_then(Value::as_f64).unwrap_or(0.0);
        over["by"] = json!(match id {
            "note.move" => by("pitch"),
            "note.adjust_velocity" => by("by").signum() * if by("by").abs() >= 10.0 { KEY_CENT } else { KEY_CENTS },
            _ => return Some(("pitch.as_sung".into(), over)),
        });
        Some(("pitch.shift_notes".into(), over))
    }

    /// The Pitch view: the rows, then what was found, or how far finding it has got.
    pub(super) fn draw_pitch_view(
        &self,
        painter: &Painter,
        layout: &EditorLayout,
        w: &WaveLayout,
        item: &Item,
        hover: Option<Pos2>,
    ) {
        let t = &self.theme;
        self.draw_editor_rows(painter, layout, item);
        let notes = layout.notes;
        let Some(view) = &w.pitch else { return };
        // The sound as heard in time, not in pitch, faint behind the rows' notes: where the
        // words, breaths and consonants are. Mirrored about the middle of the view.
        if self.editor.wave {
            let whole = WaveLayout { bands: vec![notes], zoom: 1.0, ..w.clone() };
            self.draw_wave_body(&painter.with_clip_rect(notes), layout, &whole, item, t.text.gamma_multiply(WAVE_INK));
        }
        let say = |text: &str, at: Pos2, align: Align2| {
            let galley =
                crate::scroll::fitted(painter, text.to_string(), FontId::proportional(11.0), t.dim, notes.width() - 16.0);
            let rect = align.anchor_size(at, galley.size());
            painter.rect_filled(rect.expand(4.0), 3.0, t.panel.gamma_multiply(0.9));
            painter.galley(rect.min, galley, t.dim);
        };
        if let Some(done) = view.finding {
            let text = format!("Finding the pitch… {:.0}%", done * 100.0);
            return say(&text, notes.center(), Align2::CENTER_CENTER);
        }
        let Some(found) = self.pitch_found(item) else { return };
        let clip = painter.with_clip_rect(notes);
        let (a, b) = source_span(item);
        let fade = if view.no_single_pitch { 0.35 } else { 1.0 };
        // What has sound and no pitch: a faint stroke at the level the note before it is heard at.
        for &(from, to) in found.unpitched.iter().filter(|(from, to)| *to > a && *from < b) {
            let before = found.notes.iter().rposition(|n| n.to <= from + 1e-6);
            let Some(level) = before.or((!found.notes.is_empty()).then_some(0)) else { continue };
            let y = layout.pitch_y(heard_note(&found, item, level).0.centre);
            let (x0, x1) = (layout.x_of(time_of(item, from.max(a))), layout.x_of(time_of(item, to.min(b))));
            clip.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(1.0, t.faint.gamma_multiply(fade)));
        }
        let track = &found.pitch.track;
        let curve = self.shown_curve(item);
        for &(n, bar) in &view.notes {
            let note = &found.notes[n];
            let (heard, values) = heard_note(&found, item, n);
            let in_key = layout.key_at(time_of(item, note.from)).is_none_or(|key| key.has(heard.centre.round() as u8));
            let ink = if in_key { t.accent } else { t.armed };
            clip.rect_filled(bar, CornerRadius::same((bar.height() * 0.5) as u8), ink.gamma_multiply(0.8 * fade));
            if view.selected.contains(&n) {
                clip.rect_stroke(
                    bar.expand(1.0),
                    CornerRadius::same((bar.height() * 0.5 + 1.0) as u8),
                    Stroke::new(1.0, t.text),
                    StrokeKind::Inside,
                );
            }
            // The pitch as heard through it, broken where a frame has none; where the note
            // was changed, what was sung faint behind it.
            let hop = track.hop() as f64 / track.rate();
            let first = (note.from.max(a) / hop).floor().max(0.0) as usize;
            let last = ((note.to.min(b) / hop).ceil() as usize).min(track.len().saturating_sub(1));
            let shift = |i: usize| curve.and_then(|c| c.values().get(i)).copied().unwrap_or(0.0);
            let edited = !values.is_as_sung() || (first..=last).any(|i| shift(i) != 0.0);
            let sung = (false, Stroke::new(1.0, t.faint.gamma_multiply(fade)));
            let heard = (true, Stroke::new(1.5, t.text.gamma_multiply(fade)));
            let ways = if edited { vec![sung, heard] } else { vec![heard] };
            for (as_heard, stroke) in ways {
                let mut line: Vec<Pos2> = Vec::new();
                let mut lines = Vec::new();
                for i in first..=last {
                    let Some(hz) = track.hz(i) else {
                        lines.push(std::mem::take(&mut line));
                        continue;
                    };
                    let midi = midi_of(hz) + if as_heard { shift(i) } else { 0.0 };
                    let at = pos2(layout.x_of(time_of(item, track.time(i))), layout.pitch_y(midi));
                    if line.last().is_none_or(|q: &Pos2| (at.x - q.x).abs() >= LINE_STEP) {
                        line.push(at);
                    }
                }
                lines.push(line);
                for line in lines.into_iter().filter(|l| l.len() >= 2) {
                    clip.add(Shape::line(line, stroke));
                }
            }
        }
        self.draw_pitch_cuts(&clip, layout, hover);
        self.draw_pitch_handles(&clip, layout);
        self.draw_pitch_formants(&clip, layout);
        // Beside the note under the pointer and those selected: what it is.
        let hovered = hover
            .filter(|p| notes.contains(*p))
            .and_then(|p| view.notes.iter().rev().find(|(_, r)| r.expand2(vec2(0.0, NOTE_REACH)).contains(p)).map(|(n, _)| *n));
        for &(n, bar) in view.notes.iter().filter(|(n, _)| view.selected.contains(n) || Some(*n) == hovered) {
            let at = pos2(bar.left(), bar.top() - 3.0);
            let (note, v) = heard_note(&found, item, n);
            let mut label = note_label(&note);
            if v.formant != 0.0 {
                label += &format!(" · formant {} st", super::pitch_formant::signed(v.formant, 1));
            }
            text_in(&clip, notes, at, Align2::LEFT_BOTTOM, &label, FontId::proportional(10.0), t.text);
        }
        if let EdPress::PitchBand { at, moved: true, .. } = self.editor.press
            && let Some(p) = hover
        {
            let band = Rect::from_two_pos(at, p).intersect(notes);
            painter.rect_filled(band, 0.0, t.accent.gamma_multiply(0.12));
            painter.rect_stroke(band, 0.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
        if view.no_single_pitch {
            say(
                "No single pitch here: this view is for one voice or one line",
                pos2(notes.center().x, notes.top() + 14.0),
                Align2::CENTER_TOP,
            );
        }
    }
}

/// A time on the timeline inside each of `notes` of `found`, by commas: the middle of the
/// part `item` plays, which is how the pitch actions name a note.
fn note_times(found: &Found, item: &Item, notes: &BTreeSet<usize>) -> String {
    let (a, b) = source_span(item);
    let at = |n: &usize| {
        let note = &found.notes[*n];
        time_of(item, 0.5 * (note.from.max(a) + note.to.min(b)))
    };
    notes.iter().map(|n| format!("{:.6}", at(n))).collect::<Vec<_>>().join(",")
}

impl App {
    /// The times that name the notes selected in the Pitch view on `item`, or None when
    /// none is: the head's buttons then act on every note.
    pub(super) fn pitch_selected_times(&self, item: &Item) -> Option<String> {
        let (_, selected) = self.editor.pitch_sel.as_ref().filter(|(at, s)| *at == item.id && !s.is_empty())?;
        let found = self.pitch_found(item)?;
        Some(note_times(&found, item, selected))
    }
}
