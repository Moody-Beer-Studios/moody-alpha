//! Cuts and stretched ends in the Pitch view (16a, step 5; `#tools`). A cut between two
//! notes that touch is a thin line across the join. `⌥`-click on a note cuts it (the core
//! lands the cut on the quietest point within 20 ms; `pitch.rs`), a drag on a cut moves it
//! and a double click removes it. An end of a note is dragged in time and the sound
//! stretched to it (`pitch.stretch_note`).
//! The notes are the item's: found in its file, cut and joined by its edits.

use super::EditorLayout;
use super::pitch::Found;
use super::press::EdPress;
use super::wave::time_of;
use crate::app::App;
use crate::gestures::{CMD, Kind, editor as places};
use eframe::egui::{CursorIcon, Modifiers, Painter, Pos2, Rect, Stroke, pos2};
use moody_model::{Item, ItemId};
use serde_json::json;

/// A press this near a cut, across, takes it.
const CUT_REACH: f32 = 3.0;
/// A cut's line reaches this far past the two notes' bars, up and down.
const CUT_OVER: f32 = 6.0;
/// A press this near inside an end of a note at least `END_FROM` long takes that end, as a
/// note's end in the piano roll.
const END_REACH: f32 = 4.0;
const END_FROM: f32 = 12.0;

/// A cut between two notes that touch: the time on the timeline, and its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchCut {
    pub at: f64,
    pub line: Rect,
}

impl App {
    /// The cuts in sight: between each two notes that touch.
    pub(super) fn pitch_cuts(&self, layout: &EditorLayout, item: &Item, found: &Found) -> Vec<PitchCut> {
        let Some(view) = layout.pitch() else { return Vec::new() };
        let mut out = Vec::new();
        for pair in view.notes.windows(2) {
            let ((a, ra), (b, rb)) = (pair[0], pair[1]);
            if b != a + 1 || !moody_analysis::tune::touching(&found.notes[a], &found.notes[b]) {
                continue;
            }
            let at = time_of(item, found.notes[a].to);
            let x = layout.x_of(at);
            let (top, bottom) = (ra.top().min(rb.top()) - CUT_OVER, ra.bottom().max(rb.bottom()) + CUT_OVER);
            out.push(PitchCut { at, line: Rect::from_min_max(pos2(x, top), pos2(x, bottom)) });
        }
        out
    }

    /// A press in the Pitch view on a cut, which moves it or (twice) joins the notes, or on
    /// a note's end, which stretches it: whether it was one.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pitch_cut_press(
        &mut self,
        p: Pos2,
        layout: &EditorLayout,
        item: &Item,
        found: &Found,
        hit: Option<usize>,
        mods: Modifiers,
        now: f64,
    ) -> bool {
        let Some(view) = layout.pitch() else { return false };
        // `⇧` and `⌥` are the note's: `⌥` cuts it, `⇧` adds it to the selection. `⌘⌥` takes
        // a note's end, as it stretches in the timeline, before the handle that sits there.
        let stretch = mods.alt && mods.command;
        if (mods.alt && !stretch) || mods.shift {
            return false;
        }
        let id = item.id.to_string();
        if !stretch && let Some(cut) = view.cuts.iter().find(|c| over(c, p)) {
            self.press_on(places::PITCH_CUT);
            if self.editor.cut_click.second((item.id, cut.at.to_bits()), now) {
                self.does(Kind::Double);
                // Inside the note before the cut: it is joined with the next.
                self.act("pitch.join_notes", json!({ "item": id, "at": cut.at - 0.01 }));
                return true;
            }
            self.editor.press = EdPress::PitchCut { at: p, item: item.id, cut: cut.at, moved: false };
            return true;
        }
        let Some(n) = hit else { return false };
        let middle = |n: usize| {
            let note = &found.notes[n];
            time_of(item, 0.5 * (note.from + note.to))
        };
        let Some(bar) = view.notes.iter().find(|(m, _)| *m == n).map(|(_, r)| *r) else { return false };
        let end = if bar.width() < END_FROM {
            None
        } else if p.x <= bar.left() + END_REACH {
            Some(false)
        } else if p.x >= bar.right() - END_REACH {
            Some(true)
        } else {
            None
        };
        let Some(right) = end else { return false };
        self.press_on(places::PITCH_NOTE_END);
        let note = &found.notes[n];
        let edge = time_of(item, if right { note.to } else { note.from });
        self.editor.press = EdPress::PitchStretch { at: p, item: item.id, note: n, inside: middle(n), right, edge, moved: false };
        true
    }

    /// A cut, or a note's end, dragged to `p`; `snap` against `⌘`.
    pub(super) fn pitch_cut_drag(&mut self, p: Pos2, layout: &EditorLayout, snap: bool) {
        match &mut self.editor.press {
            EdPress::PitchCut { at, item, cut, moved } => {
                let started = !*moved && (p.x - at.x).abs() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let (item, cut, to) = (*item, *cut, *cut + layout.time_at(p.x) - layout.time_at(at.x));
                if started {
                    self.does(Kind::Drag);
                    self.editor.cut_click.forget();
                }
                self.editor.label = Some(format!("Cut · {}", self.editor_position(to)));
                self.preview_or_rest(to != cut, "pitch.move_cut", json!({ "item": item.to_string(), "at": cut, "to": to }));
            }
            EdPress::PitchStretch { at, item, inside, right, edge, moved, .. } => {
                let started = !*moved && (p.x - at.x).abs() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let (item, inside, right, edge, from) = (*item, *inside, *right, *edge, at.x);
                if started {
                    self.does_live(Kind::Drag, CMD);
                }
                let to = self.place_on(edge + layout.time_at(p.x) - layout.time_at(from), snap, self.editor_grid());
                let name = if right { "End" } else { "Start" };
                self.editor.label = Some(format!("{name} · {}", self.editor_position(to)));
                let edge_name = if right { "end" } else { "start" };
                let args = json!({ "item": item.to_string(), "at": inside, "edge": edge_name, "to": to });
                self.preview_or_rest(to != edge, "pitch.stretch_note", args);
            }
            _ => {}
        }
    }

    /// Previews `id` while the drag has moved something, else shows the project as it was.
    fn preview_or_rest(&mut self, moved: bool, id: &str, args: serde_json::Value) {
        if moved {
            self.editor_preview(id, args);
        } else if self.session.previewing() {
            self.session.cancel_preview();
        }
    }

    /// A cut or a note's end let go unmoved: a click. On a note's end it selects the note.
    pub(super) fn pitch_cut_release(&mut self, press: &EdPress) {
        match *press {
            EdPress::PitchCut { moved: false, .. } => self.does(Kind::Click),
            EdPress::PitchStretch { moved: false, item, note, .. } => {
                self.does(Kind::Click);
                self.editor.pitch_sel = Some((item, [note].into()));
            }
            _ => {}
        }
    }

    /// The pointer over a cut, a note's end or the formants' handle.
    pub(super) fn pitch_hover_icon(&self, layout: &EditorLayout, p: Pos2) -> Option<CursorIcon> {
        let view = layout.pitch()?;
        if Self::formant_at(layout, p).is_some() {
            return Some(CursorIcon::ResizeVertical);
        }
        let over_cut = view.cuts.iter().any(|c| over(c, p));
        let over_end = view.notes.iter().any(|(_, r)| {
            r.width() >= END_FROM && r.y_range().contains(p.y) && (p.x - r.left()).abs().min((p.x - r.right()).abs()) <= END_REACH
        });
        (over_cut || over_end).then_some(CursorIcon::ResizeHorizontal)
    }

    /// The cuts, thin lines across each join; the one the pointer would take is drawn whole.
    pub(super) fn draw_pitch_cuts(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let Some(view) = layout.pitch() else { return };
        // Low, but above the wave's ink behind the notes (the design's 0.3 has no wave behind).
        let (faint, taken) = (self.theme.text.gamma_multiply(0.45), self.theme.text);
        for cut in &view.cuts {
            let hot = hover.is_some_and(|p| over(cut, p));
            let x = cut.line.center().x.round() + 0.5;
            painter.line_segment(
                [pos2(x, cut.line.top()), pos2(x, cut.line.bottom())],
                Stroke::new(1.0, if hot { taken } else { faint }),
            );
        }
    }
}

/// Whether `p` is near enough `cut` to take it.
fn over(cut: &PitchCut, p: Pos2) -> bool {
    (cut.line.center().x - p.x).abs() <= CUT_REACH && cut.line.y_range().contains(p.y)
}

/// The item a press in the Pitch view's cuts belongs to, for the double click's memory.
pub(super) type CutClick = (ItemId, u64);
