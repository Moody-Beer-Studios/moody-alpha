//! The formant handle of the notes selected in the Pitch view (16a, "A formant shift per
//! note"): a small diamond under the middle of a selected note's bar. A drag up or down
//! moves the formants of every note selected by as much, 0.05 semitones a point, 0.01 while
//! `⇧` is held (`pitch.shift_formants`); a double click puts them back as sung. A note whose
//! formants are moved shows its diamond faint while it is not selected.

use super::EditorLayout;
use super::press::EdPress;
use crate::app::App;
use crate::finer::Finer;
use crate::gestures::{Kind, SHIFT, editor as places};
use eframe::egui::{Painter, Pos2, Shape, Stroke, pos2, vec2};
use moody_model::{Item, ItemId};
use serde_json::json;

/// The diamond is this far from its middle to a corner, points; its middle is this far under
/// the bar's bottom; a press this near its middle takes it.
const HALF: f32 = 4.0;
const BELOW: f32 = 8.0;
const REACH: f32 = 6.0;
/// What a point of drag moves the formants by, semitones, and with `⇧`.
const PER_PT: f64 = 0.05;
const FINE_PER_PT: f64 = 0.01;
/// The most the formants move each way: the model's `FORMANT_RANGE`, which holds them too.
const MOST: f64 = 12.0;
/// How strong a moved note's diamond is drawn while it is not selected.
const FAINT: f32 = 0.35;
/// A drag starts past this many points.
const DRAG_FROM: f32 = 3.0;

/// A formant handle: the note, where its diamond is, and whether the note is selected (only
/// then is it taken).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormantHandle {
    pub note: usize,
    pub at: Pos2,
    pub selected: bool,
    pub formant: f64,
}

/// What is said of a formant: "Formant +1.50 st · smaller".
pub fn formant_text(formant: f64) -> String {
    let way = if formant > 0.0 {
        " · smaller"
    } else if formant < 0.0 {
        " · bigger"
    } else {
        ""
    };
    format!("Formant {} st{way}", signed(formant, 2))
}

/// `v` with its sign, a minus sign and not a hyphen, to `places` decimals.
pub(super) fn signed(v: f64, places: usize) -> String {
    let text = format!("{:.*}", places, v.abs());
    if text.trim_start_matches(['0', '.']).is_empty() {
        text
    } else if v < 0.0 {
        format!("−{text}")
    } else {
        format!("+{text}")
    }
}

impl App {
    /// The diamonds of the notes in sight that are selected or have their formants moved.
    pub(super) fn pitch_formants(&self, layout: &EditorLayout, item: &Item) -> Vec<FormantHandle> {
        let Some(view) = layout.pitch() else { return Vec::new() };
        let Some(found) = self.pitch_found(item) else { return Vec::new() };
        let mut out = Vec::new();
        for &(n, bar) in &view.notes {
            let note = &found.notes[n];
            let formant = item.pitch.values_in(note.from, note.to).formant;
            let selected = view.selected.contains(&n);
            if !selected && formant == 0.0 {
                continue;
            }
            // In the middle of the part of the bar in sight.
            let (left, right) = (bar.left().max(layout.notes.left()), bar.right().min(layout.notes.right()));
            out.push(FormantHandle { note: n, at: pos2((left + right) * 0.5, bar.bottom() + BELOW), selected, formant });
        }
        out
    }

    /// The diamond of a selected note at `p`, if any.
    pub(super) fn formant_at(layout: &EditorLayout, p: Pos2) -> Option<FormantHandle> {
        let view = layout.pitch()?;
        let near = view.formants.iter().filter(|h| h.selected).map(|h| (h, h.at.distance(p)));
        near.filter(|(_, d)| *d <= REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(h, _)| *h)
    }

    /// A press on a formant handle: a drag moves the formants of the notes selected, a
    /// double click puts them back as sung. Whether the press took one.
    pub(super) fn pitch_formant_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, fine: bool, now: f64) -> bool {
        let Some(handle) = Self::formant_at(layout, p) else { return false };
        self.press_on(places::PITCH_FORMANT);
        let times = self.pitch_selected_times(item).unwrap_or_default();
        if self.editor.formant_click.second((item.id, handle.note), now) {
            self.does(Kind::Double);
            self.act("pitch.set_notes", json!({ "item": item.id.to_string(), "notes": times, "formant": 0.0 }));
            return true;
        }
        let finer = Finer::new(p, fine);
        self.editor.press = EdPress::PitchFormant { at: p, item: item.id, times, base: handle.formant, finer, moved: false };
        true
    }

    /// A formant handle dragged to `p`; `fine` is `⇧` now, which makes the drag finer.
    pub(super) fn pitch_formant_drag(&mut self, p: Pos2, fine: bool) {
        let EdPress::PitchFormant { at, item, times, base, finer, moved } = &mut self.editor.press else { return };
        let started = !*moved && (p - *at).length() > DRAG_FROM;
        *moved |= started;
        if !*moved {
            return;
        }
        let up = -finer.moved(p, fine, (FINE_PER_PT / PER_PT) as f32).y as f64;
        let by = (up * PER_PT * 100.0).round() / 100.0;
        let (item, times, base): (ItemId, String, f64) = (*item, times.clone(), *base);
        if started {
            self.does_live(Kind::Drag, SHIFT);
            self.editor.formant_click.forget();
        }
        self.editor.label = Some(formant_text((base + by).clamp(-MOST, MOST)));
        if by == 0.0 {
            if self.session.previewing() {
                self.session.cancel_preview();
            }
            return;
        }
        self.editor_preview("pitch.shift_formants", json!({ "item": item.to_string(), "notes": times, "by": by }));
    }

    /// The diamonds: a selected note's in the text colour, or the accent while its formants
    /// are moved; an unselected one's faint.
    pub(super) fn draw_pitch_formants(&self, painter: &Painter, layout: &EditorLayout) {
        let t = &self.theme;
        let Some(view) = layout.pitch() else { return };
        for h in &view.formants {
            let fill = if h.formant != 0.0 { t.accent } else { t.text };
            let (fill, edge) =
                if h.selected { (fill, t.lane) } else { (fill.gamma_multiply(FAINT), t.lane.gamma_multiply(FAINT)) };
            let corners = [vec2(0.0, -HALF), vec2(HALF, 0.0), vec2(0.0, HALF), vec2(-HALF, 0.0)].map(|v| h.at + v).to_vec();
            painter.add(Shape::convex_polygon(corners, fill, Stroke::new(1.0, edge)));
        }
    }
}
