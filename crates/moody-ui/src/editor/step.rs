//! Step input (the design page's `editor`): with it on, a note or a chord played on the
//! track's MIDI input is written at the Editor's playhead, a step of the Editor's grid
//! long, and the playhead moves on a step. `→` leaves a rest, `←` goes back a step, `⌫`
//! takes back the last step written, `⇥` ties it on by a step; `Esc` or the button ends it.
//! The trackpad's drums (`trackpad.rs`) are a chord while any finger is down: the step is
//! written when every finger has lifted, so a chord can be built a finger at a time.

use crate::app::App;
use eframe::egui::Key;
use moody_engine::StepNote;
use moody_model::ItemId;
use serde_json::json;

/// The action that turns it on and off.
pub(crate) const TOGGLE: &str = "editor.toggle_step";
/// Notes struck within this long of the first are one chord: one step.
const CHORD_NS: u64 = 50_000_000;
const CHORD_SECS: f64 = 0.05;

/// Step input as it stands: the item it writes into, the chord being gathered and when
/// (egui time) its first note came, and the steps written, the last last, for `⌫`.
pub(crate) struct StepInput {
    item: ItemId,
    chord: Vec<StepNote>,
    since: f64,
    written: Vec<Written>,
}

/// A step written: where it starts (seconds) and its pitches.
struct Written {
    at: f64,
    pitches: Vec<u8>,
}

impl App {
    /// Whether step input is on.
    pub fn stepping(&self) -> bool {
        self.editor.step.is_some()
    }

    /// The button, the menu and the palette: turns step input on, on the MIDI item the
    /// Editor shows, with the playhead put on the grid line at or after it; or off.
    pub(crate) fn toggle_step(&mut self) {
        if self.editor.step.take().is_some() {
            self.engine.set_step_midi(None);
            return;
        }
        let Some(item) = self.editor_item() else {
            self.message = "step input writes into a MIDI item: show one in the Editor".into();
            return;
        };
        let Some(placed) = self.session.project().item(item) else { return };
        let input = placed.track.props.midi_in.clone().unwrap_or_default();
        self.engine.open_midi();
        self.midi_open = true;
        self.engine.set_step_midi(Some(input));
        self.editor.step = Some(StepInput { item, chord: Vec::new(), since: 0.0, written: Vec::new() });
        let at = self.step_line(self.cursor());
        self.step_to(at);
    }

    /// The grid line at or after `t`.
    fn step_line(&self, t: f64) -> f64 {
        let cell = self.editor_cell(t, true);
        if t - cell < 1e-6 { cell } else { self.step_after(cell) }
    }

    /// The grid line a step after the line `at`: the next bar's first where the bar ends sooner.
    fn step_after(&self, at: f64) -> f64 {
        let tempo = self.tempo();
        self.editor_cell(tempo.secs_at(tempo.beat_at(at) + self.editor_grid()) + 1e-9, true)
    }

    /// The grid line a step before the line `at`, not before the item's start.
    fn step_before(&self, at: f64, start: f64) -> f64 {
        let tempo = self.tempo();
        let back = self.editor_cell(tempo.secs_at((tempo.beat_at(at) - self.editor_grid()).max(0.0)) + 1e-9, true);
        back.max(start.min(at))
    }

    fn step_to(&mut self, at: f64) {
        self.session.view_mut().cursor = at;
        self.seek(at);
    }

    /// Each frame: takes the notes struck, writes each chord once it is whole (a note that
    /// comes 50 ms after its first, or 50 ms of the window's time gone), and ends when the
    /// Editor no longer shows its item.
    pub(crate) fn step_frame(&mut self, now: f64) {
        let Some(step) = &self.editor.step else { return };
        if self.editor_item() != Some(step.item) {
            self.editor.step = None;
            self.engine.set_step_midi(None);
            return;
        }
        for note in self.engine.step_notes() {
            let step = self.editor.step.as_mut().expect("on");
            // A keyboard's chord is what comes within 50 ms; the trackpad's, what comes
            // before its fingers lift. One never joins the other's.
            let apart = |f: &StepNote| f.pad != note.pad || !note.pad && note.at_ns.saturating_sub(f.at_ns) > CHORD_NS;
            if step.chord.first().is_some_and(apart) {
                self.write_step();
            }
            let step = self.editor.step.as_mut().expect("on");
            if step.chord.is_empty() {
                step.since = now;
            }
            step.chord.push(note);
        }
        let step = self.editor.step.as_ref().expect("on");
        let whole = match step.chord.first() {
            None => false,
            Some(first) if first.pad => self.trackpad_fingers() == 0,
            Some(_) => now - step.since >= CHORD_SECS,
        };
        if whole {
            self.write_step();
        }
    }

    /// Writes the chord gathered at the playhead, one undo step, and moves on a step.
    fn write_step(&mut self) {
        let Some(step) = self.editor.step.as_mut() else { return };
        let chord = std::mem::take(&mut step.chord);
        let item = step.item;
        let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
        let mut pitches: Vec<u8> = Vec::new();
        let mut velocities = Vec::new();
        for note in &chord {
            if pitches.contains(&note.pitch) {
                continue;
            }
            pitches.push(note.pitch);
            velocities.push(note.vel.to_string());
        }
        let at = self.cursor();
        let list = |v: Vec<String>| v.join(",");
        self.act(
            "note.step",
            json!({
                "item": item.to_string(), "beat": self.beats_in(&placed, at), "beats": self.editor_grid(),
                "pitches": list(pitches.iter().map(u8::to_string).collect()), "velocities": list(velocities),
                "channel": self.writing_channel(item),
            }),
        );
        if let Some(step) = self.editor.step.as_mut() {
            step.written.push(Written { at, pitches });
        }
        let next = self.step_after(at);
        self.step_to(next);
        self.editor_reveal_selected();
    }

    /// The places in the item of the notes of a step written.
    fn step_notes_of(&self, item: ItemId, written: &Written) -> Vec<usize> {
        let Some(placed) = self.session.project().item(item) else { return Vec::new() };
        let Some(midi) = placed.item.midi() else { return Vec::new() };
        let tick = midi.tick_at(placed.item.start, written.at, &self.tempo()).round() as i64;
        let notes = midi.clip.notes.iter().enumerate();
        notes.filter(|(_, n)| n.at == tick && written.pitches.contains(&n.pitch)).map(|(i, _)| i).collect()
    }

    /// The keys step input takes while it is on, with no modifier held: `→`, `←`, `⌫` and
    /// `⇥`. Whether it took this one.
    pub(crate) fn step_key(&mut self, key: Key, plain: bool) -> bool {
        let Some(step) = &self.editor.step else { return false };
        if !plain || !matches!(key, Key::ArrowRight | Key::ArrowLeft | Key::Backspace | Key::Tab) {
            return false;
        }
        let item = step.item;
        let start = self.session.project().item(item).map_or(0.0, |p| p.item.start);
        let at = self.step_line(self.cursor());
        match key {
            Key::ArrowRight => self.step_to(self.step_after(at)),
            Key::ArrowLeft => self.step_to(self.step_before(at, start)),
            Key::Backspace => {
                let Some(last) = self.editor.step.as_mut().and_then(|s| s.written.pop()) else {
                    self.message = "no step to take back".into();
                    return true;
                };
                let notes = self.step_notes_of(item, &last);
                if !notes.is_empty() {
                    let notes: Vec<String> = notes.iter().map(usize::to_string).collect();
                    self.act("note.delete", json!({ "item": item.to_string(), "notes": notes.join(",") }));
                }
                self.step_to(last.at);
            }
            _ => {
                let last = self.editor.step.as_ref().and_then(|s| s.written.last());
                let notes = last.map(|w| self.step_notes_of(item, w)).unwrap_or_default();
                if notes.is_empty() {
                    self.message = "no step to tie: play one first".into();
                    return true;
                }
                let notes: Vec<String> = notes.iter().map(usize::to_string).collect();
                let tie = json!({ "item": item.to_string(), "notes": notes.join(","), "tie": self.editor_grid() });
                self.act("note.step", tie);
                self.step_to(self.step_after(at));
            }
        }
        true
    }
}
