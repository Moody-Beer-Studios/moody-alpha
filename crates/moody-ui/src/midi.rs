//! MIDI in the window (I-1): the tracks that take MIDI record it rather than audio, its
//! ports are opened once a track takes MIDI, and capture keeps what armed ones hear.

use crate::app::App;
use moody_core::RecordedMidi;
use moody_engine::MidiTake;
use moody_model::{MidiIn, TrackId};

/// How far past its last message a stretch of captured MIDI reaches, seconds, so that its
/// last note-off is inside the item.
const CAPTURE_TAIL: f64 = 0.05;

impl App {
    /// The armed tracks that take MIDI, with what they hear.
    pub(crate) fn armed_midi(&self) -> Vec<(TrackId, MidiIn)> {
        let tracks = self.session.project().all_tracks();
        let armed = tracks.into_iter().filter(|t| t.props.armed && crate::app::can_arm(t));
        armed.filter_map(|t| Some((t.id, t.props.midi_in.clone()?))).collect()
    }

    /// Each frame: the MIDI ports open while a track takes MIDI (and stay open after), and
    /// capture keeping what the armed ones hear.
    pub(crate) fn sync_midi(&mut self) {
        if !self.audio {
            return;
        }
        let takes = self.session.project().all_tracks().iter().any(|t| t.takes_midi() || t.props.midi_out.is_some());
        if takes && !self.midi_open {
            self.engine.open_midi();
            self.midi_open = true;
        }
        let secs = self.settings.num("capture_minutes") * 60.0;
        self.engine.set_midi_capture(secs, self.armed_midi());
    }

    /// Starts recording the armed tracks that take MIDI; which they are. With none armed it
    /// still starts where a track has a Piano: what its face plays is recorded, armed or not.
    pub(crate) fn start_midi_recording(&mut self) -> Vec<TrackId> {
        let tracks = self.armed_midi();
        let piano = || self.session.project().all_tracks().iter().any(|t| t.props.fx.iter().any(crate::plugins::is_piano));
        if tracks.is_empty() && !piano() {
            return Vec::new();
        }
        self.engine.open_midi();
        self.midi_open = true;
        let ids = tracks.iter().map(|(id, _)| *id).collect();
        self.engine.record_midi(tracks);
        ids
    }

    /// Ends the MIDI recording: a take per track from `from` to `until`, what was played
    /// in the pre-roll behind its left edge. Tracks that heard nothing are said. Round a
    /// loop (`looped`, R-6) a take per pass in which something was played, and second the
    /// takes of the pass that was stopped where an earlier one was played to its end:
    /// those are kept but do not play.
    pub(crate) fn finish_midi_recording(
        &mut self,
        start: f64,
        from: f64,
        until: f64,
        looped: Option<(f64, f64)>,
        notes: &mut Vec<String>,
    ) -> (Vec<RecordedMidi>, Vec<RecordedMidi>) {
        if !self.engine.recording_midi() {
            return (Vec::new(), Vec::new());
        }
        let takes = self.engine.finish_midi(start, until);
        let (mut out, mut short) = (Vec::new(), Vec::new());
        let mut tracks: Vec<TrackId> = Vec::new();
        for take in &takes {
            if !tracks.contains(&take.track) {
                tracks.push(take.track);
            }
        }
        for track in tracks {
            let played = |t: &&MidiTake| t.track == track && !(t.notes.is_empty() && t.controls.is_empty());
            let passes: Vec<&MidiTake> = takes.iter().filter(played).collect();
            if passes.is_empty() {
                notes.push(format!("no MIDI came in on “{}”", self.track_name_of(track)));
            }
            let complete = passes.iter().any(|t| t.ended.is_some());
            for take in passes {
                let begins = looped.filter(|_| take.pass > 0).map_or(from, |(start, _)| start);
                let ends = take.ended.map_or(until, |at| looped.map_or(at, |(_, end)| end));
                match take.ended.is_some() || !complete {
                    true => out.push(recorded(take.clone(), begins, ends)),
                    false => short.push(recorded(take.clone(), begins, ends)),
                }
            }
        }
        (out, short)
    }

    /// What capture held of MIDI, as takes: each stretch from its first message to just
    /// past its last.
    pub(crate) fn capture_midi(&mut self) -> Vec<RecordedMidi> {
        let takes = self.engine.capture_midi();
        takes
            .into_iter()
            .map(|take| {
                let (from, until) = (take.from, take.until + CAPTURE_TAIL);
                recorded(take, from, until)
            })
            .collect()
    }
}

fn recorded(take: MidiTake, from: f64, until: f64) -> RecordedMidi {
    RecordedMidi { track: take.track, notes: take.notes, controls: take.controls, from, until }
}

impl App {
    /// What `track` can hear: every port, then each port there is, then each other track
    /// whose Modular sends MIDI out.
    pub(crate) fn midi_choices(&self, track: TrackId) -> Vec<MidiIn> {
        let ports = self.engine.midi_ports().inputs.iter().map(|p| MidiIn { port: Some(p.clone()), ..MidiIn::default() });
        let tracks = self.session.project().all_tracks();
        let sends = |t: &moody_model::Track| t.props.fx.iter().any(|f| f.board.as_ref().is_some_and(|b| b.sends_midi()));
        let senders =
            tracks.into_iter().filter(|t| t.id != track && sends(t)).map(|t| MidiIn { track: Some(t.id), ..MidiIn::default() });
        std::iter::once(MidiIn::default()).chain(ports).chain(senders).collect()
    }

    /// What a track hears, as its header says it: a track's name for MIDI from a track.
    pub(crate) fn midi_in_label(&self, midi: &MidiIn) -> String {
        match midi.track {
            Some(id) => format!("← {}", self.session.project().track(id).map_or("a track", |t| &t.props.name)),
            None => crate::timeline::header::midi_label(midi),
        }
    }
}

/// The action that hides the status line's word on silent MIDI until another track goes silent.
pub(crate) const HIDE_SILENT: &str = "midi.hide_silent";
/// The action that puts an instrument at the start of a track's chain.
pub(crate) const GIVE_INSTRUMENT: &str = "track.give_instrument";
/// How many silent tracks the message's menu offers an instrument for, one line each.
const GIVE_LINES: usize = 8;

impl App {
    /// The tracks that take MIDI and have no instrument that plays (none in the chain, or
    /// one that is missing or bypassed), in the order of the tree. One used as a bus is
    /// left out.
    pub(crate) fn silent_midi_tracks(&self) -> Vec<(TrackId, String)> {
        let installed = self.session.installed();
        let plays = |slot: &moody_model::FxSlot| match &slot.kind {
            moody_model::FxKind::Plugin { format, id, .. } => {
                !slot.bypass
                    && installed.iter().any(|p| p.format == *format && p.id == *id && p.instrument)
                    && self.plugins.why_missing(slot).is_none()
            }
            moody_model::FxKind::Builtin { .. } => !slot.bypass && crate::plugins::is_own_instrument(slot),
        };
        let tracks = self.session.project().all_tracks();
        // A track that other tracks send to, or that holds tracks, and has no MIDI of its
        // own is used as a bus (a return with a reverb): its silence is meant.
        let bus = |t: &moody_model::Track| {
            let fed = !t.children.is_empty() || tracks.iter().any(|o| o.props.sends.iter().any(|s| s.to == t.id));
            fed && !t.items().any(|i| i.is_midi())
        };
        tracks
            .iter()
            .filter(|t| t.takes_midi() && t.props.midi_out.is_none() && t.props.freeze.is_none() && !t.props.fx.iter().any(plays))
            .filter(|t| !bus(t))
            .map(|t| (t.id, t.props.name.clone()))
            .collect()
    }

    /// Whether the status line says that MIDI is silent: some track is, that was not when
    /// it was told to hide that.
    pub(crate) fn silent_midi_said(&self) -> bool {
        self.silent_midi_tracks().iter().any(|(id, _)| !self.silent_hidden.contains(id))
    }

    /// Forgets the hidden tracks that are no longer silent, so that one that goes silent
    /// again is said again. Every frame, before the status line.
    pub(crate) fn settle_silent_hidden(&mut self) {
        if self.silent_hidden.is_empty() {
            return;
        }
        let silent = self.silent_midi_tracks();
        self.silent_hidden.retain(|id| silent.iter().any(|(t, _)| t == id));
    }

    /// `midi.hide_silent`: the status line stops saying that MIDI is silent until another
    /// track goes silent. The project is not changed.
    pub(crate) fn hide_silent_midi(&mut self) {
        let silent = self.silent_midi_tracks();
        if silent.is_empty() {
            self.message = "every track that takes MIDI has an instrument".into();
            return;
        }
        self.silent_hidden = silent.into_iter().map(|(id, _)| id).collect();
    }

    /// `track.give_instrument`: `kind` at the start of the chain of `track`, the selected
    /// tracks when it is empty. A missing instrument stays where it is, for when it is back.
    pub(crate) fn give_instrument(&mut self, args: &serde_json::Value) {
        let given = serde_json::json!({ "track": args["track"], "kind": args["kind"], "index": 0 });
        self.act("fx.add", given);
    }

    /// The lines the message's menu starts with while there are silent tracks: an instrument
    /// for each, then hiding the word while it is said.
    pub(crate) fn silent_midi_lines(&self) -> Vec<(crate::menu::MenuItem, serde_json::Value)> {
        use crate::menu::MenuItem;
        let silent = self.silent_midi_tracks();
        if silent.is_empty() {
            return Vec::new();
        }
        let mut lines: Vec<_> = silent
            .iter()
            .take(GIVE_LINES)
            .map(|(id, name)| {
                let title = format!("Give “{name}” an instrument…");
                let line = MenuItem::Action { id: GIVE_INSTRUMENT, title, shortcut: None, enabled: true };
                (line, serde_json::json!({ "track": id.to_string() }))
            })
            .collect();
        if self.silent_midi_said() {
            let title = "Hide “no instrument” until another track goes silent".to_string();
            lines.push((MenuItem::Action { id: HIDE_SILENT, title, shortcut: None, enabled: true }, serde_json::Value::Null));
        }
        lines.push((MenuItem::Separator, serde_json::Value::Null));
        lines
    }

    /// What the status line says of MIDI that goes nowhere: tracks with no instrument that
    /// plays, unless hidden, and tracks that play to a port that is not there.
    pub(crate) fn silent_midi_notices(&self) -> Vec<String> {
        let tracks = self.session.project().all_tracks();
        let silent = self.silent_midi_tracks();
        // One notice for each kind, however many tracks: the status line has to keep room
        // for what was just done (as with outputs the device does not have).
        let mut out = Vec::new();
        let said = silent.iter().any(|(id, _)| !self.silent_hidden.contains(id));
        match &silent[..] {
            _ if !said => {}
            [(_, name)] => out.push(format!("“{name}” has no instrument: its MIDI is silent")),
            _ => out.push(format!("{} tracks have no instrument: their MIDI is silent", silent.len())),
        }
        // A port unplugged: the track's MIDI goes nowhere until it is back.
        let gone: Vec<(&str, &str)> = tracks
            .iter()
            .filter(|_| self.midi_open)
            .filter_map(|t| Some((t.props.name.as_str(), t.props.midi_out.as_ref()?.port.as_str())))
            .filter(|(_, port)| !self.midi_port_there(port))
            .collect();
        match gone[..] {
            [] => {}
            [(name, port)] => out.push(format!("“{name}” plays to {port}, which is not there")),
            _ => out.push(format!("{} tracks play to MIDI ports that are not there", gone.len())),
        }
        out
    }

    /// Whether the MIDI output port `name` is there, as last listed.
    pub(crate) fn midi_port_there(&self, name: &str) -> bool {
        self.engine.midi_ports().outputs.iter().any(|p| p == name)
    }
}

impl App {
    /// On the simulated devices: plays `bytes` on the simulated MIDI input port `port`,
    /// `after` seconds of the device's clock from now. Whether there is such a port open.
    pub fn simulate_midi(&mut self, port: &str, after: f64, bytes: [u8; 3]) -> bool {
        self.engine.sim_midi(port, after, bytes)
    }
}
