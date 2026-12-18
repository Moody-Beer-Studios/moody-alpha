//! Controller lanes and MIDI out in the window (I-4, I-5, I-6), apart from their rows in
//! the timeline (`timeline/controllers.rs`): what a controller's value reads as, what
//! `automation.add` offers a track that plays MIDI, and the header's menu where a track's
//! input, output, channel and device map are chosen.

use crate::app::{App, InputChoice};
use crate::palette::Choice;
use moody_model::devicemap::program_text;
use moody_model::{AutoLane, AutoTarget, DeviceMap, MidiOut, Track};

/// A controller lane's value as people read it: the device map's label ("Lead"), a
/// program's number and name ("12 · Big Lead"), else its number; a bend from its centre.
pub(crate) fn value_text(map: Option<&DeviceMap>, lane: &AutoLane, v: f64) -> String {
    if let Some(label) = map.and_then(|m| m.label(&lane.target, v)) {
        return label;
    }
    match lane.target {
        AutoTarget::Program => program_text(v),
        AutoTarget::Bend => format!("{:+.0}", v.round() - 8192.0),
        _ => format!("{:.0}", v.round()),
    }
}

/// What a track's MIDI goes to, as its strip says it: "→ ch 3 · Pedal" (the channel
/// first, so that it is still read when a long port name is cut), "→ Instrument".
pub(crate) fn output_label(out: Option<&MidiOut>) -> String {
    match out {
        Some(o) => format!("→ ch {} · {}", o.channel + 1, o.port),
        None => "→ Instrument".into(),
    }
}

impl App {
    /// What `automation.add` offers a track that takes or sends MIDI besides its mix: the
    /// controllers its device map names, by name, then the program, the bend and the
    /// pressure, then every CC by number. Those it has a lane of already are left out.
    pub(crate) fn controller_choices(&self, track: &Track) -> Vec<Choice> {
        if !track.takes_midi() && track.props.midi_out.is_none() {
            return Vec::new();
        }
        let has = |target: &AutoTarget| track.automation.of(target).is_some();
        let map = self.device_map_of(track.id);
        let mut out = Vec::new();
        for c in map.map(|m| m.controllers.as_slice()).unwrap_or_default() {
            let target = AutoTarget::of_control(c.control);
            if !has(&target) {
                let what = target.midi_name().unwrap_or_default();
                out.push(Choice::new(c.name.clone(), target.key()).noted(&format!("{what} · {}", map.map_or("", |m| &m.name))));
            }
        }
        let general = [
            (AutoTarget::Program, "program change, with its bank"),
            (AutoTarget::Bend, "pitch bend"),
            (AutoTarget::Pressure, "channel pressure"),
        ];
        for (target, note) in general {
            if !has(&target) && !out.iter().any(|c| c.value == target.key()) {
                out.push(Choice::new(target.midi_name().unwrap_or_default(), target.key()).noted(note));
            }
        }
        for number in 0..=127u8 {
            let target = AutoTarget::Cc { number };
            if !has(&target) && !out.iter().any(|c| c.value == target.key()) {
                out.push(Choice::new(format!("CC {number}"), target.key()).noted("controller"));
            }
        }
        out
    }

    /// What the palette offers for `track.set_midi_output`'s port (the instrument, then
    /// each output port) or `track.set_device_map`'s map (none, then each map).
    pub(crate) fn midi_out_palette(&self, id: &str) -> Vec<Choice> {
        if id == "track.set_device_map" {
            let none = Choice::new("No device map", "").noted("controllers by number");
            let maps = self.device_maps.list.iter().map(|m| Choice::new(m.name.clone(), m.id.clone()).noted(&m.id));
            return std::iter::once(none).chain(maps).collect();
        }
        let instrument = Choice::new("Instrument", "").noted("the first instrument of its chain");
        let ports = self.engine.midi_ports().outputs.iter().map(|p| Choice::new(p.clone(), p.clone()).noted("MIDI output"));
        std::iter::once(instrument).chain(ports).collect()
    }

    /// The lines the header's menu has for a track that takes MIDI, after its inputs:
    /// where its MIDI goes (its instrument, or each output port, which then asks for the
    /// channel), and which device map names its controllers.
    pub(crate) fn midi_out_choices(&self, track: &Track) -> Vec<InputChoice> {
        let mut out = vec![InputChoice::Out(None)];
        out.extend(self.engine.midi_ports().outputs.iter().map(|p| InputChoice::Out(Some(p.clone()))));
        // A port no longer there is still the track's, and shown.
        if let Some(o) = track.props.midi_out.as_ref().filter(|o| !self.engine.midi_ports().outputs.contains(&o.port)) {
            out.push(InputChoice::Out(Some(o.port.clone())));
        }
        out.push(InputChoice::Map(None));
        out.extend(self.device_maps.list.iter().map(|m| InputChoice::Map(Some(m.id.clone()))));
        out
    }

    /// The channels of `port`, the second step of choosing an output.
    pub(crate) fn midi_channel_choices(&self, port: &str) -> Vec<InputChoice> {
        (0..16).map(|c| InputChoice::Channel(port.to_string(), c)).collect()
    }

    /// What a line of the menu says.
    pub(crate) fn midi_menu_text(&self, choice: &InputChoice) -> String {
        match choice {
            InputChoice::Out(None) => "→ Instrument".into(),
            InputChoice::Out(Some(port)) => format!("→ {port} …"),
            InputChoice::Channel(port, c) => format!("{port} · ch {}", c + 1),
            InputChoice::Map(None) => "No device map".into(),
            InputChoice::Map(Some(id)) => {
                let name = self.device_maps.list.iter().find(|m| m.id == *id).map_or(id.as_str(), |m| m.name.as_str());
                format!("Map: {name}")
            }
            _ => String::new(),
        }
    }

    /// Whether `choice` is what the track has now.
    pub(crate) fn midi_menu_current(&self, track: &Track, choice: &InputChoice) -> bool {
        match choice {
            InputChoice::Out(port) => track.props.midi_out.as_ref().map(|o| &o.port) == port.as_ref(),
            InputChoice::Channel(port, c) => track.props.midi_out.as_ref().is_some_and(|o| o.port == *port && o.channel == *c),
            InputChoice::Map(id) => track.props.device_map == *id,
            _ => false,
        }
    }
}
