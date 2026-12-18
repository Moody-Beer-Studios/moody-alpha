//! The ends' handles of the notes selected in the Pitch view (16a, step 5): a small round
//! handle on the pitch line at a note's start (In) and its end (Out). A drag up or down sets
//! how far the pitch strays there, 1% a point; sideways how long it takes, away from the note
//! longer, 2 ms a point; every note selected moves by as much (`pitch.adjust_ends`). `⇧`
//! while dragging keeps the direction the pointer has gone further. A double click puts both
//! values of that end back as sung.

use super::EditorLayout;
use super::pitch::Found;
use super::press::EdPress;
use super::wave::time_of;
use crate::app::App;
use crate::gestures::{Kind, SHIFT, editor as places};
use eframe::egui::{Painter, Pos2, Stroke, pos2};
use moody_analysis::{Curve, Shape, heard_centre, midi_of};
use moody_model::{Item, ItemId};
use serde_json::json;

/// An end of a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteEnd {
    In,
    Out,
}

impl NoteEnd {
    fn name(self) -> &'static str {
        match self {
            NoteEnd::In => "in",
            NoteEnd::Out => "out",
        }
    }

    fn label(self) -> &'static str {
        match self {
            NoteEnd::In => "In",
            NoteEnd::Out => "Out",
        }
    }
}

/// A handle is drawn this big across, points, and a press this near it takes it.
const HANDLE: f32 = 6.0;
const HANDLE_REACH: f32 = 6.0;
/// How far inside the note its handle sits, seconds: on the line, not on the bar's round end.
const INSET: f64 = 0.012;
/// What a point of drag changes: percent of the amount, and milliseconds of the length.
const AMOUNT_PER_PT: f64 = 1.0;
const MS_PER_PT: f64 = 2.0;
/// The most an amount and a length go to, percent and ms: the model's `SCALE_MOST` and
/// `END_LONGEST`, which hold them too.
const AMOUNT_MOST: f64 = 200.0;
const LENGTH_MOST: f64 = 300.0;

/// The pitch heard at source second `s` of `found`, MIDI with cents: the line through the
/// note, or its centre as heard where a frame has no pitch.
fn heard_at(found: &Found, curve: Option<&Curve>, s: f64, centre: f64) -> f64 {
    let track = &found.pitch.track;
    let hop = track.hop() as f64 / track.rate();
    let i = ((s / hop).round().max(0.0) as usize).min(track.len().saturating_sub(1));
    let shift = curve.and_then(|c| c.values().get(i)).copied().unwrap_or(0.0);
    track.hz(i).map_or(centre, |hz| midi_of(hz) + shift)
}

impl App {
    /// The handles of the notes selected that are in sight: the note, its end, where.
    pub(super) fn pitch_handles(&self, layout: &EditorLayout, item: &Item, found: &Found) -> Vec<(usize, NoteEnd, Pos2)> {
        let Some(view) = layout.pitch() else { return Vec::new() };
        let curve = self.shown_curve(item);
        let mut out = Vec::new();
        for &(n, bar) in view.notes.iter().filter(|(n, _)| view.selected.contains(n)) {
            let note = &found.notes[n];
            let centre = heard_centre(note.centre, &item.pitch.values_in(note.from, note.to));
            let inset = INSET.min((note.to - note.from) * 0.25);
            for (end, s) in [(NoteEnd::In, note.from + inset), (NoteEnd::Out, note.to - inset)] {
                let x = layout.x_of(time_of(item, s));
                if (bar.left()..=bar.right()).contains(&x) {
                    out.push((n, end, pos2(x, layout.pitch_y(heard_at(found, curve, s, centre)))));
                }
            }
        }
        out
    }

    /// A press on an ends' handle: a drag sets that end of the notes selected, a double
    /// click puts it back as sung. Whether the press took one.
    pub(super) fn pitch_end_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, now: f64) -> bool {
        let Some(view) = layout.pitch() else { return false };
        let near = view.handles.iter().map(|h| (h, h.2.distance(p))).filter(|(_, d)| *d <= HANDLE_REACH);
        let Some(((n, end, _), _)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) else { return false };
        let (n, end) = (*n, *end);
        let Some(found) = self.pitch_found(item) else { return false };
        self.press_on(places::PITCH_HANDLE);
        let times = self.pitch_selected_times(item).unwrap_or_default();
        if self.editor.end_click.second((item.id, n, end), now) {
            self.does(Kind::Double);
            let key = |what: &str| format!("{}_{what}", end.name());
            let args = json!({ "item": item.id.to_string(), "notes": times, key("amount"): 100, key("length"): -1 });
            return {
                self.act("pitch.set_notes", args);
                true
            };
        }
        let note = &found.notes[n];
        let v = item.pitch.values_in(note.from, note.to);
        let shape = Shape::new(&found.pitch, note);
        let (e, found_secs) = match end {
            NoteEnd::In => (v.into, shape.in_secs()),
            NoteEnd::Out => (v.out, shape.out_secs()),
        };
        let base = (e.amount * 100.0, e.len.unwrap_or(found_secs) * 1000.0);
        self.editor.press = EdPress::PitchEnd { at: p, item: item.id, end, times, base, moved: false };
        true
    }

    /// An ends' handle dragged to `p`; `one_way` (`⇧`, read every frame) keeps the
    /// direction the pointer has gone further.
    pub(super) fn pitch_end_drag(&mut self, p: Pos2, one_way: bool) {
        let EdPress::PitchEnd { at, item, end, times, base, moved } = &mut self.editor.press else { return };
        let started = !*moved && (p - *at).length() > 3.0;
        *moved |= started;
        if !*moved {
            return;
        }
        let (at, item, end, times, base): (Pos2, ItemId, NoteEnd, String, (f64, f64)) = (*at, *item, *end, times.clone(), *base);
        if started {
            self.does_live(Kind::Drag, SHIFT);
            self.editor.end_click.forget();
        }
        let (mut dx, mut dy) = (p.x - at.x, at.y - p.y);
        if one_way {
            if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
        }
        // Away from the note lengthens: leftwards at its start, rightwards at its end.
        let away = if end == NoteEnd::In { -dx } else { dx };
        let amount_by = (dy as f64 * AMOUNT_PER_PT).round();
        let length_by = (away as f64 * MS_PER_PT).round();
        let amount = (base.0 + amount_by).clamp(0.0, AMOUNT_MOST);
        let length = (base.1 + length_by).clamp(0.0, LENGTH_MOST);
        self.editor.label = Some(format!("{} {amount:.0}% · {length:.0} ms", end.label()));
        if amount_by == 0.0 && length_by == 0.0 {
            if self.session.previewing() {
                self.session.cancel_preview();
            }
            return;
        }
        let args = json!({ "item": item.to_string(), "notes": times, "end": end.name(), "amount_by": amount_by, "length_by": length_by });
        self.editor_preview("pitch.adjust_ends", args);
    }

    /// The handles of the notes selected.
    pub(super) fn draw_pitch_handles(&self, painter: &Painter, layout: &EditorLayout) {
        let t = &self.theme;
        let Some(view) = layout.pitch() else { return };
        for (_, _, at) in &view.handles {
            painter.circle(*at, HANDLE * 0.5, t.text, Stroke::new(1.0, t.lane));
        }
    }
}
