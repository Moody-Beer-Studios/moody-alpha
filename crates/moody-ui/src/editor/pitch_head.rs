//! The Pitch view's head (16a, step 5): *Wave*, which shows the item's sound behind the
//! notes, and *Correct*, *Vibrato*, *Ends* and *As sung*, each acting on the notes selected
//! or on every note of the item when none is, the first three at the amount chosen beside
//! them. `Q`, `V` and `E` press the first three, `⌫` is As sung on the notes selected.

use super::wave::AudioView;
use super::{EditorLayout, HEAD_H};
use crate::app::App;
use crate::gestures::{Kind, editor as places};
use crate::kit::State;
use crate::panel;
use eframe::egui::{Painter, Pos2, Rect, pos2, vec2};
use moody_model::Item;
use serde_json::{Value, json};

/// A button of the Pitch view's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PitchButton {
    Wave,
    Correct,
    Strength(u32),
    Vibrato,
    VibratoAmount(u32),
    Ends,
    EndsAmount(u32),
    AsSung,
}

/// The amounts each button offers, percent.
const STRENGTHS: [u32; 3] = [100, 75, 50];
const VIBRATOS: [u32; 3] = [100, 50, 0];
const ENDS: [u32; 4] = [0, 50, 100, 150];

impl PitchButton {
    fn label(self) -> String {
        match self {
            PitchButton::Wave => "Wave".into(),
            PitchButton::Correct => "Correct".into(),
            PitchButton::Vibrato => "Vibrato".into(),
            PitchButton::Ends => "Ends".into(),
            PitchButton::AsSung => "As sung".into(),
            PitchButton::Strength(q) | PitchButton::VibratoAmount(q) | PitchButton::EndsAmount(q) => format!("{q}%"),
        }
    }

    fn is_amount(self) -> bool {
        matches!(self, PitchButton::Strength(_) | PitchButton::VibratoAmount(_) | PitchButton::EndsAmount(_))
    }
}

impl App {
    /// The head's buttons after Waveform | Pitch, left to right, each placed only where it
    /// fits before the panel's own buttons.
    pub(super) fn pitch_head(&self, layout: &EditorLayout) -> Vec<(PitchButton, Rect)> {
        let Some(w) = layout.audio.as_ref().filter(|w| w.view == AudioView::Pitch) else { return Vec::new() };
        let mut wanted = vec![(PitchButton::Wave, 46.0), (PitchButton::Correct, 60.0)];
        wanted.extend(STRENGTHS.map(|q| (PitchButton::Strength(q), 36.0)));
        wanted.push((PitchButton::Vibrato, 58.0));
        wanted.extend(VIBRATOS.map(|q| (PitchButton::VibratoAmount(q), 36.0)));
        wanted.push((PitchButton::Ends, 44.0));
        wanted.extend(ENDS.map(|q| (PitchButton::EndsAmount(q), 38.0)));
        wanted.push((PitchButton::AsSung, 60.0));
        let end = layout.window.left().min(layout.close.left()) - 8.0;
        let (top, h) = (w.pitch_button.top(), HEAD_H - 2.0);
        let mut out: Vec<(PitchButton, Rect)> = Vec::new();
        let mut x = w.pitch_button.right();
        for (what, width) in wanted {
            let left = x + if what.is_amount() { 3.0 } else { 10.0 };
            if left + width > end.min(panel::inner(layout.zone).right() - panel::BUTTON_H - 8.0) {
                break;
            }
            out.push((what, Rect::from_min_size(pos2(left, top), vec2(width, h))));
            x = left + width;
        }
        out
    }

    /// Whether the Pitch view draws the item's sound behind the notes.
    pub fn editor_wave(&self) -> bool {
        self.editor.wave
    }

    /// A press on the Pitch view's head; whether it was on one of its buttons.
    pub(super) fn pitch_head_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item) -> bool {
        let Some((what, _)) = self.pitch_head(layout).into_iter().find(|(_, r)| r.contains(p)) else { return false };
        match what {
            PitchButton::Wave => {
                self.did(places::PITCH_WAVE, Kind::Click);
                self.editor.wave = !self.editor.wave;
            }
            PitchButton::Strength(q) | PitchButton::VibratoAmount(q) | PitchButton::EndsAmount(q) => {
                self.did(places::PITCH_AMOUNT, Kind::Click);
                match what {
                    PitchButton::Strength(_) => self.editor.correct_q = q,
                    PitchButton::VibratoAmount(_) => self.editor.vibrato_q = q,
                    _ => self.editor.ends_q = q,
                }
            }
            PitchButton::Correct => {
                self.did(places::PITCH_DO, Kind::Click);
                self.pitch_command("editor.quantize", item);
            }
            PitchButton::Vibrato => {
                self.did(places::PITCH_DO, Kind::Click);
                self.pitch_command("editor.vibrato", item);
            }
            PitchButton::Ends => {
                self.did(places::PITCH_DO, Kind::Click);
                self.pitch_command("editor.ends", item);
            }
            PitchButton::AsSung => {
                self.did(places::PITCH_DO, Kind::Click);
                self.pitch_command("editor.as_sung", item);
            }
        }
        true
    }

    /// A command of the head on `item`: Correct (`editor.quantize`, as Quantize is in the
    /// piano roll), Vibrato, Ends and As sung, on the notes selected or all of them.
    pub(super) fn pitch_command(&mut self, id: &str, item: &Item) {
        let notes = self.pitch_selected_times(item).unwrap_or_default();
        let over = json!({ "item": item.id.to_string(), "notes": notes });
        let with = |mut args: Value, more: &[(&str, u32)]| {
            for (k, v) in more {
                args[*k] = json!(v);
            }
            args
        };
        let (action, args) = match id {
            "editor.quantize" => ("pitch.correct", with(over, &[("strength", self.editor.correct_q)])),
            "editor.vibrato" => ("pitch.set_notes", with(over, &[("vibrato", self.editor.vibrato_q)])),
            "editor.ends" => {
                let q = self.editor.ends_q;
                ("pitch.set_notes", with(over, &[("in_amount", q), ("out_amount", q)]))
            }
            "editor.as_sung" => ("pitch.as_sung", over),
            _ => return,
        };
        self.act(action, args);
    }

    /// The Pitch view's head.
    pub(super) fn draw_pitch_head(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        let buttons = self.pitch_head(layout);
        // Each run of amounts is one group, as Quantize's strengths are.
        let mut i = 0;
        while i < buttons.len() {
            if buttons[i].0.is_amount() {
                let j = (i..buttons.len()).take_while(|k| buttons[*k].0.is_amount()).last().unwrap_or(i);
                crate::kit::button::group(painter, t, buttons[i].1, buttons[j].1);
                i = j;
            }
            i += 1;
        }
        for (what, r) in buttons {
            let state = State::hovered(r, hover);
            let label = what.label();
            match what {
                PitchButton::Wave => crate::kit::button::text(painter, t, r, &label, state, self.editor.wave),
                PitchButton::Strength(q) => crate::kit::button::grouped(painter, t, r, &label, state, self.editor.correct_q == q),
                PitchButton::VibratoAmount(q) => {
                    crate::kit::button::grouped(painter, t, r, &label, state, self.editor.vibrato_q == q)
                }
                PitchButton::EndsAmount(q) => crate::kit::button::grouped(painter, t, r, &label, state, self.editor.ends_q == q),
                _ => crate::kit::button::text(painter, t, r, &label, state, false),
            }
        }
    }
}
