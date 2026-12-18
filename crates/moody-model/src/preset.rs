//! A track preset (DESIGN §6): a track's set-up kept under a name, to put on a new track or
//! on one that has a set-up already. It is the user's, not a project's: the window keeps
//! each in a file of its own. It holds what makes the track sound and where it listens and
//! plays: its fx with their settings, input, outputs, sends, format, polarity, MIDI, maps,
//! colour and the name a new track gets. Not its items or automation, nor its level and pan
//! or the switches of the moment (mute, solo, arm, freeze): those belong to the song.

use crate::{
    ChannelFormat, Colour, FxId, FxKind, FxSlot, Input, MidiIn, MidiOut, Output, Project, Send, SendId, Track, TrackProps,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackPreset {
    /// What it is called in menus and its file.
    pub name: String,
    /// The name a track made from it gets.
    pub track: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_input: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phase: bool,
    #[serde(default, skip_serializing_if = "ChannelFormat::is_stereo")]
    pub format: ChannelFormat,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx: Vec<PresetFx>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<PresetSend>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_in: Option<MidiIn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_out: Option<MidiOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_map: Option<String>,
}

/// An fx of a preset: what it runs, with no instance of its own until it is put on a track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetFx {
    pub kind: FxKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Box<crate::Board>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pads: Vec<crate::Pad>,
}

/// A send of a preset, to a track by its name: ids are a project's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetSend {
    pub to: String,
    pub gain_db: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mute: bool,
}

/// A track's props with a preset put on them, and the sends of the preset that were not
/// made.
pub struct Applied {
    pub props: TrackProps,
    pub lost_sends: Vec<LostSend>,
}

/// A send of a preset's that was not made: to a track of a name the project has not, or to
/// the track itself or one whose signal comes back to it.
#[derive(Clone, Debug, PartialEq)]
pub struct LostSend {
    pub to: String,
    /// Whether a track of that name is there.
    pub here: bool,
}

impl TrackPreset {
    /// The set-up of `track` in `project`, as a preset called `name`.
    pub fn of(name: impl Into<String>, track: &Track, project: &Project) -> Self {
        let p = &track.props;
        let to_name = |s: &Send| project.track(s.to).map(|t| t.props.name.clone());
        let sends =
            p.sends.iter().filter_map(|s| Some(PresetSend { to: to_name(s)?, gain_db: s.gain_db, pre: s.pre, mute: s.mute }));
        Self {
            name: name.into(),
            track: p.name.clone(),
            colour: p.colour,
            input: p.input,
            no_input: p.no_input,
            phase: p.phase,
            format: p.format,
            fx: p
                .fx
                .iter()
                .map(|s| PresetFx {
                    kind: s.kind.clone(),
                    bypass: s.bypass,
                    file: s.file.clone(),
                    board: s.board.clone(),
                    pads: s.pads.clone(),
                })
                .collect(),
            sends: sends.collect(),
            output: p.output,
            midi_in: p.midi_in.clone(),
            midi_out: p.midi_out.clone(),
            drum_map: p.drum_map.clone(),
            device_map: p.device_map.clone(),
        }
    }

    /// `props` of track `id` with this set-up in place of theirs: new instances of its fx,
    /// its sends to the first track of each name that can take them (not the track itself,
    /// nor one whose signal comes back to it). What is not part of a preset stays, the
    /// name too. A track inside a folder plays through the folder, so it takes no outputs.
    pub fn apply(&self, id: crate::TrackId, props: &TrackProps, project: &Project) -> Applied {
        let top = project.tracks.iter().any(|t| t.id == id);
        let mut lost_sends = Vec::new();
        let mut sends = Vec::new();
        for s in &self.sends {
            let named: Vec<crate::TrackId> =
                project.all_tracks().into_iter().filter(|t| t.props.name == s.to).map(|t| t.id).collect();
            match named.iter().find(|to| **to != id && !project.reaches(**to, id)) {
                Some(to) => sends.push(Send { id: SendId::new(), to: *to, gain_db: s.gain_db, pre: s.pre, mute: s.mute }),
                None => lost_sends.push(LostSend { to: s.to.clone(), here: !named.is_empty() }),
            }
        }
        let fx = self
            .fx
            .iter()
            .map(|f| FxSlot {
                id: FxId::new(),
                kind: f.kind.clone(),
                bypass: f.bypass,
                file: f.file.clone(),
                board: f.board.clone(),
                pads: f.pads.clone(),
            })
            .collect();
        let props = TrackProps {
            colour: self.colour,
            input: self.input,
            no_input: self.no_input,
            // A track with no input is never armed.
            armed: props.armed && !self.no_input,
            monitor: props.monitor && !self.no_input,
            phase: self.phase,
            format: self.format,
            fx,
            sends,
            output: self.output.filter(|_| top),
            midi_in: self.midi_in.clone(),
            midi_out: self.midi_out.clone(),
            drum_map: self.drum_map.clone(),
            device_map: self.device_map.clone(),
            ..props.clone()
        };
        Applied { props, lost_sends }
    }

    /// What its file holds.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a preset is always JSON")
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("line {}: {e}", e.line()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Parent, TrackSlot};

    fn project_with(names: &[&str]) -> Project {
        let mut project = Project::new();
        for (index, name) in names.iter().enumerate() {
            let op = crate::Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index }, track: Track::new(*name) };
            op.apply(&mut project).unwrap();
        }
        project
    }

    #[test]
    fn a_preset_finds_the_track_its_send_went_to_by_name() {
        let mut from = project_with(&["Guitar", "Verb"]);
        let (guitar, verb) = (from.tracks[0].id, from.tracks[1].id);
        let mut props = from.tracks[0].props.clone();
        props.sends.push(Send::new(verb, -6.0));
        props.fx.push(FxSlot::new(FxKind::Builtin { name: "utility".into(), params: Default::default() }));
        crate::Op::SetTrack { id: guitar, props }.apply(&mut from).unwrap();
        let preset = TrackPreset::of("Amp", from.track(guitar).unwrap(), &from);
        let read = TrackPreset::from_json(&preset.to_json()).unwrap();
        assert_eq!(read, preset);

        let to = project_with(&["Lead", "Verb", "Delay"]);
        let lead = to.tracks[0].clone();
        let applied = read.apply(lead.id, &lead.props, &to);
        assert_eq!(applied.props.name, "Lead");
        assert_eq!(applied.props.sends.len(), 1);
        assert_eq!(applied.props.sends[0].to, to.tracks[1].id);
        assert_eq!(applied.props.sends[0].gain_db, -6.0);
        assert_ne!(applied.props.fx[0].id, from.track(guitar).unwrap().props.fx[0].id);
        assert!(applied.lost_sends.is_empty());

        let none = project_with(&["Lead"]);
        let applied = read.apply(none.tracks[0].id, &none.tracks[0].props, &none);
        assert_eq!(applied.lost_sends, [LostSend { to: "Verb".into(), here: false }]);
    }
}
