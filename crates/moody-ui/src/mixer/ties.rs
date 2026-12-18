//! A pedal board's values played by MIDI (design page `#guitar`): a right click on a row or
//! a light, Control by MIDI…, and the next controller moved or note struck is tied to it
//! (`board.tie_midi`). From then on what comes in moves the value: a controller over its
//! range (or a part of it), a note or a controller on a switch turns it over. The moves are
//! a preview, one undo step once MIDI has rested a moment.

use super::*;
use moody_engine::ControlIn;
use moody_model::board::{Board, Control, Tie};

/// The command that waits for the controller or note to tie a value to.
pub(crate) const LEARN: &str = "board.learn_midi";
/// How long MIDI rests before what it moved is one undo step, seconds.
const REST: f64 = 0.4;

/// A message as a tie hears it: the control, its channel from 1, and its value.
fn heard(m: &ControlIn) -> Option<(Control, u8, Option<u8>)> {
    let ch = m.ch + 1;
    match m.bytes[0] & 0xf0 {
        0xb0 => Some((Control::Cc(m.bytes[1]), ch, Some(m.bytes[2]))),
        0x90 if m.bytes[2] > 0 => Some((Control::Note(m.bytes[1]), ch, None)),
        _ => None,
    }
}

/// What `tie` makes of a value now at `now` when it hears `cc` (a controller's value, or
/// none for a note struck).
fn tied_value(tie: &Tie, desc: &ParamDesc, now: f64, cc: Option<u8>) -> f64 {
    let at = |part: f64| desc.value_at(tie.low + (tie.high - tie.low) * part);
    match (desc.unit, cc) {
        (Unit::Toggle, Some(v)) => {
            if v >= 64 {
                1.0
            } else {
                0.0
            }
        }
        (Unit::Toggle, None) => {
            if now >= 0.5 {
                0.0
            } else {
                1.0
            }
        }
        (Unit::Choice(names), Some(v)) => at(v as f64 / 127.0).round().clamp(0.0, names.len() as f64 - 1.0),
        (_, Some(v)) => at(v as f64 / 127.0),
        // A note turns it over between the ends of its range.
        (_, None) => {
            let (low, high) = (at(0.0), at(1.0));
            if (now - low).abs() <= (now - high).abs() { high } else { low }
        }
    }
}

impl App {
    /// `board.learn_midi`: the next controller or note that comes in plays `key` of `fx`.
    pub(crate) fn learn_midi(&mut self, args: &Value) {
        let fx = args["fx"].as_str().and_then(|f| f.parse::<FxId>().ok());
        let key = args["key"].as_str().unwrap_or_default().to_string();
        let Some((fx, slot)) = fx.and_then(|fx| self.find_fx(fx).map(|(_, slot)| (fx, slot))) else {
            self.message = "that pedal board is not in the project".into();
            return;
        };
        let title = moody_core::board::keys(&slot).into_iter().find(|(k, _)| *k == key).map(|(_, t)| t);
        let Some(title) = title else {
            self.message = format!("the board has no value {key}");
            return;
        };
        self.message = format!("Move a controller or press a pedal for {title}; Escape stops");
        self.mixer.learning = Some((fx, key));
    }

    /// Ends a learn without tying anything. Whether one was waiting.
    pub(super) fn stop_learning(&mut self) -> bool {
        let stopped = self.mixer.learning.take().is_some();
        if stopped {
            self.message = "Nothing was tied to MIDI".into();
        }
        stopped
    }

    /// Every frame: listens for MIDI while a value is tied or being learnt, ties what a learn
    /// waits for, and plays the tied values.
    pub(crate) fn follow_ties(&mut self, now: f64) {
        let boards = self.tied_boards();
        let want = self.mixer.learning.is_some() || !boards.is_empty();
        if want != self.mixer.listening {
            self.engine.listen_controls(want);
            self.mixer.listening = want;
        }
        if let Some((fx, _, at)) = &self.mixer.midi_moved
            && now - at > REST
        {
            let _ = fx;
            self.mixer.midi_moved = None;
            self.session.commit_preview();
        }
        if !want {
            return;
        }
        for m in self.engine.controls() {
            let Some((control, ch, cc)) = heard(&m) else { continue };
            if let Some((fx, key)) = self.mixer.learning.take() {
                let args = json!({ "fx": fx.to_string(), "key": key, "control": control.text().to_lowercase(), "channel": ch, "port": m.port });
                self.act("board.tie_midi", args);
                self.message = format!("{} on channel {ch} plays it now", control.text());
                continue;
            }
            for (fx, board) in &boards {
                for tie in board.ties.iter().filter(|t| t.control == control && t.channel == ch) {
                    if !tie.port.is_empty() && tie.port != m.port {
                        continue;
                    }
                    self.play_tie(*fx, tie, cc, now);
                }
            }
        }
    }

    /// The boards with values tied to MIDI, and their graphs.
    fn tied_boards(&self) -> Vec<(FxId, Board)> {
        let project = self.session.project();
        let tracks = project.tracks_flat();
        let chains = tracks.iter().map(|(t, _)| &t.props.fx).chain([&project.props.master.fx]);
        chains.flatten().filter_map(|s| s.board.as_ref().filter(|b| !b.ties.is_empty()).map(|b| (s.id, (**b).clone()))).collect()
    }

    /// Moves `tie`'s value as `cc` says, in the preview of what MIDI moved.
    fn play_tie(&mut self, fx: FxId, tie: &Tie, cc: Option<u8>, now: f64) {
        // A drag of something else is under way: MIDI waits for it.
        if self.session.previewing() && self.mixer.midi_moved.as_ref().is_none_or(|(f, ..)| *f != fx) {
            if self.mixer.midi_moved.is_none() {
                return;
            }
            self.mixer.midi_moved = None;
            self.session.commit_preview();
        }
        let Some((_, slot)) = self.find_fx(fx) else { return };
        let Some((desc, value)) = moody_core::board::value(&slot, &tie.key) else { return };
        let to = tied_value(tie, desc, value, cc);
        let mut moved = match self.mixer.midi_moved.take() {
            Some((f, moved, _)) if f == fx => moved,
            _ => BTreeMap::new(),
        };
        moved.insert(tie.key.clone(), to);
        let values = moved.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
        self.preview("fx.set_params", json!({ "fx": fx.to_string(), "values": values }));
        self.mixer.midi_moved = Some((fx, moved, now));
    }

    /// A right click in a panel: on a pedal board's row, mark or light, that value's menu.
    pub(super) fn right_on_board(&mut self, params: &ParamsLayout, p: Pos2) {
        // A Drum machine's pad: its menu, the pad selected.
        if let Some((fx, pad)) = self.pad_in(params, p) {
            self.did(crate::gestures::mixer::PAD, crate::gestures::Kind::Right);
            self.select_pad(fx, pad);
            return self.open_context_on(p, crate::context::Target::Pad(fx, pad));
        }
        let row = params.rows.iter().find(|(_, r)| r.contains(p)).map(|(k, _)| *k);
        let mark = params.board.as_ref().and_then(|b| b.marks.iter().find(|(_, r)| r.contains(p)).map(|(k, _)| *k));
        let light = params.board.as_ref().and_then(|b| {
            let n = b.nodes.iter().find(|n| n.light.is_some_and(|l| l.expand(2.0).contains(p)))?;
            Some(crate::plugins::keep(moody_model::board::Board::value_key(n.id, "on")))
        });
        let board = self.find_fx(params.fx).is_some_and(|(_, s)| moody_core::board::is_board(&s));
        let Some(key) = row.or(mark).or(light).filter(|_| board) else { return };
        self.did(crate::gestures::mixer::BOARD_VALUE, crate::gestures::Kind::Right);
        self.open_context_on(p, crate::context::Target::BoardValue(params.fx, key));
    }

    /// What a value's tie says beside it, "CC 11", when it has one.
    pub(super) fn tie_text(&self, fx: FxId, key: &str) -> Option<String> {
        let (_, slot) = self.find_fx(fx)?;
        let board = slot.board.as_ref()?;
        board.ties.iter().find(|t| t.key == key).map(|t| t.control.text())
    }
}
