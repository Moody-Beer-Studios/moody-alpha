//! Processors in a chain. Built-ins and hosted plug-ins implement the same trait, so the
//! engine does not care which it runs (ARCHITECTURE §8). Built-ins also describe their
//! parameters, so that Moody can draw them.

pub mod amp;
pub mod analyser;
pub mod board;
pub mod cab;
pub mod chorus;
pub mod cloud;
pub mod compressor;
pub mod convolution;
pub mod delay;
pub mod drive;
pub mod drums;
pub mod eq;
pub mod flanger;
pub mod gate;
pub mod gated;
pub mod granular_delay;
pub mod lfo;
pub mod limiter;
pub mod loudness;
pub mod modular;
pub mod multi_tap;
pub mod octaver;
pub mod oversample;
pub mod phaser;
pub mod piano;
pub mod pitch_delay;
pub mod plate;
mod readout;
pub mod reverb;
pub mod reverse;
pub mod reverse_delay;
pub mod sampler;
pub mod saturator;
pub mod shimmer;
pub mod spring;
pub mod stutter;
pub mod svf;
pub mod synth;
pub mod tape;
pub mod tremolo;
pub mod tuner;
pub mod utility;
pub mod vibrato;
pub mod wah;

pub use readout::Readout;

use std::sync::Arc;

/// A stereo processor, or one channel on a mono track (`process_mono`). The engine owns it
/// on the audio thread once it is in a plan.
pub trait Fx: Send {
    /// Off the audio thread, before first use and when the rate changes.
    fn prepare(&mut self, rate: f64, max_block: usize);
    /// Stereo, in place. Never allocates, locks or blocks.
    fn process(&mut self, l: &mut [f32], r: &mut [f32]);
    /// Frames of delay the processor adds.
    fn latency(&self) -> usize {
        0
    }
    /// Seconds it keeps sounding after its input ends.
    fn tail(&self) -> f64 {
        0.0
    }
    fn reset(&mut self);
    /// Safe on the audio thread.
    fn set_param(&mut self, id: u32, value: f64);
    /// On the audio thread in place of `process` while the graph does not run, so that a
    /// hosted plug-in still takes in parameters set from its window or a strip.
    fn idle(&mut self) {}
    /// Off the audio thread and before `prepare`: the sound file the slot names, one vector
    /// per channel at its own rate (a convolution's response). Most take none.
    fn take_file(&mut self, _channels: Vec<Vec<f32>>, _rate: f64) {}
    /// Off the audio thread and before `prepare`: the bytes of a file the slot names that
    /// is not sound (an amp's `.nam` capture). Most take none.
    fn take_bytes(&mut self, _bytes: Vec<u8>) {}
    /// Off the audio thread and before `prepare`: asks it to take and give `channels` (1
    /// or 2) from its next `prepare` on. Whether it will. A built-in is a stereo pair
    /// whatever the track; a plug-in may offer a mono layout (E-8).
    fn set_channels(&mut self, channels: usize) -> bool {
        channels == 2
    }
    /// One channel in place, on a mono track. `spare` is as long as `x`, for it to use as
    /// it likes. Unless it runs mono itself, it gets the signal on both sides and the two
    /// sides it gives are summed and halved: a mono signal through a symmetric processor
    /// comes out exactly as a stereo pair of it would on each side.
    fn process_mono(&mut self, x: &mut [f32], spare: &mut [f32]) {
        let spare = &mut spare[..x.len()];
        spare.copy_from_slice(x);
        self.process(x, spare);
        for (a, b) in x.iter_mut().zip(spare.iter()) {
            *a = 0.5 * (*a + *b);
        }
    }
    /// What it measures for the window to show (a gain reduction, a spectrum, a loudness):
    /// made with the instance and shared with it, so that the audio thread only stores
    /// into it. Asked for off the audio thread. None for one with nothing to show, as a
    /// hosted plug-in.
    fn readout(&self) -> Option<Arc<Readout>> {
        None
    }
    /// The readouts of what it holds, by the id each has in it: a pedal board's nodes'.
    fn node_readouts(&self) -> Vec<(u32, Arc<Readout>)> {
        Vec::new()
    }
    /// Whether it plays notes: an instrument. Asked off the audio thread, once it is made.
    fn takes_notes(&self) -> bool {
        false
    }
    /// Whether it only measures: what it gives is what it got. Such a one sits out while
    /// a stopped transport rings out (`idle` in place of `process`), so that it goes on
    /// showing what played. Asked off the audio thread, once it is made.
    fn only_measures(&self) -> bool {
        false
    }
    /// The MIDI for the next `process`, in order, frames counted from `from` (the place
    /// of the next block in the one the events were placed in). Never allocates.
    fn notes(&mut self, _events: &[crate::midi::MidiEvent], _from: u32) {}
    /// The MIDI it gave in its last `process`, frames from that block's start: a Modular's
    /// MIDI out, for another track to play.
    fn midi_out(&self) -> &[crate::midi::MidiEvent] {
        &[]
    }
    /// Where the transport is at the start of the next block.
    fn transport(&mut self, _transport: &crate::midi::Transport) {}
}

/// What a parameter's number means, for drawing it and its value, and how it is dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Db,
    Percent,
    /// 0 is off, 1 is on.
    Toggle,
    Hz,
    Ms,
    Seconds,
    /// A compressor's: 4 is 4:1.
    Ratio,
    /// A filter's quality, a plain number.
    Q,
    /// A slope, in dB per octave.
    DbPerOctave,
    /// A pitch, in semitones: a control moves it by octaves.
    Semitones,
    /// One of these, by its place from 0.
    Choice(&'static [&'static str]),
    /// A key, as MIDI numbers it: 60 is middle C (C4).
    Note,
}

impl Unit {
    /// Whether it is dragged on a log scale: an octave, or a doubling of a time or a ratio,
    /// is as far wherever it is, so that 20 Hz–20 kHz is not all in its last tenth.
    pub fn skewed(self) -> bool {
        matches!(self, Unit::Hz | Unit::Ms | Unit::Seconds | Unit::Ratio | Unit::Q)
    }

    /// Whether it takes whole values only.
    pub fn stepped(self) -> bool {
        matches!(self, Unit::Toggle | Unit::Choice(_) | Unit::Note)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamDesc {
    /// What `Fx::set_param` takes.
    pub id: u32,
    /// What the document stores it under; stable.
    pub name: &'static str,
    /// Shown.
    pub title: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: Unit,
    /// The heading it is shown under ("Band 2"), or empty.
    pub group: &'static str,
    /// Set in the built-in's picture, and automated, but not a row of its panel.
    pub in_picture: bool,
}

impl ParamDesc {
    pub const fn new(id: u32, name: &'static str, title: &'static str, min: f64, max: f64, default: f64, unit: Unit) -> Self {
        Self { id, name, title, min, max, default, unit, group: "", in_picture: false }
    }

    pub const fn in_picture(self) -> Self {
        Self { in_picture: true, ..self }
    }

    pub const fn in_group(self, group: &'static str) -> Self {
        Self { group, ..self }
    }

    /// Where `value` is along a control, from 0 to 1, on the unit's law.
    pub fn position(&self, value: f64) -> f64 {
        if self.max <= self.min {
            return 0.0;
        }
        let value = value.clamp(self.min, self.max);
        if self.unit.skewed() && self.min > 0.0 {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    /// The value at `position` (0 to 1) along a control, on the unit's law; whole for a
    /// stepped unit.
    pub fn value_at(&self, position: f64) -> f64 {
        let p = position.clamp(0.0, 1.0);
        let value = if self.unit.skewed() && self.min > 0.0 {
            self.min * (self.max / self.min).powf(p)
        } else {
            self.min + p * (self.max - self.min)
        };
        if self.unit.stepped() { value.round() } else { value }
    }
}

/// A built-in processor: what the document calls it and what it can be set to.
#[derive(Clone, Copy, Debug)]
pub struct Builtin {
    pub name: &'static str,
    pub title: &'static str,
    pub params: &'static [ParamDesc],
    make: fn() -> Box<dyn Fx>,
}

impl Builtin {
    /// A new instance, with every parameter at its default.
    pub fn make(&self) -> Box<dyn Fx> {
        (self.make)()
    }

    pub fn param(&self, name: &str) -> Option<&'static ParamDesc> {
        self.params.iter().find(|p| p.name == name)
    }

    /// What sort of effect it is, which the chooser shows and finds it by: a search for
    /// "reverb" finds the shimmer too.
    pub fn sort(&self) -> &'static str {
        match self.name {
            "eq" => "Equaliser",
            "compressor" | "limiter" | "gate" => "Dynamics",
            "saturator" | "overdrive" | "distortion" | "fuzz" => "Drive",
            "amp" | "cab" => "Amp",
            "wah" => "Filter",
            "octaver" | "synth" => "Pitch",
            "drums" | "sampler" | "piano" => "Instrument",
            "board" => "Guitar",
            "reverb" | "shimmer" | "plate" | "spring" | "gated" | "reverse" | "convolution" | "cloud" => "Reverb",
            "delay" | "tape" | "pitch_delay" | "reverse_delay" | "multi_tap" | "granular_delay" | "stutter" => "Delay",
            "chorus" | "flanger" | "phaser" | "vibrato" | "tremolo" => "Modulation",
            "tuner" | "analyser" | "loudness" => "Meter",
            _ => "Utility",
        }
    }
}

/// In the order the chooser offers them: what a strip needs most often first.
pub const BUILTINS: &[Builtin] = &[
    Builtin { name: "eq", title: "EQ", params: eq::PARAMS, make: || Box::new(eq::Eq::default()) },
    Builtin {
        name: "compressor",
        title: "Compressor",
        params: compressor::PARAMS,
        make: || Box::new(compressor::Compressor::default()),
    },
    Builtin { name: "limiter", title: "Limiter", params: limiter::PARAMS, make: || Box::new(limiter::Limiter::default()) },
    Builtin { name: "gate", title: "Gate", params: gate::PARAMS, make: || Box::new(gate::Gate::default()) },
    Builtin {
        name: "saturator",
        title: "Saturator",
        params: saturator::PARAMS,
        make: || Box::new(saturator::Saturator::default()),
    },
    Builtin { name: "reverb", title: "Reverb", params: reverb::PARAMS, make: || Box::new(reverb::Reverb::default()) },
    Builtin { name: "shimmer", title: "Shimmer", params: shimmer::PARAMS, make: || Box::new(shimmer::Shimmer::default()) },
    Builtin { name: "plate", title: "Plate", params: plate::PARAMS, make: || Box::new(plate::Plate::default()) },
    Builtin { name: "spring", title: "Spring", params: spring::PARAMS, make: || Box::new(spring::SpringReverb::default()) },
    Builtin { name: "gated", title: "Gated reverb", params: gated::PARAMS, make: || Box::new(gated::Gated::default()) },
    Builtin { name: "reverse", title: "Reverse reverb", params: reverse::PARAMS, make: || Box::new(reverse::Reverse::default()) },
    Builtin {
        name: "convolution",
        title: "Convolution",
        params: convolution::PARAMS,
        make: || Box::new(convolution::Convolution::default()),
    },
    Builtin { name: "cloud", title: "Cloud", params: cloud::PARAMS, make: || Box::new(cloud::Cloud::default()) },
    Builtin { name: "delay", title: "Delay", params: delay::PARAMS, make: || Box::new(delay::Delay::default()) },
    Builtin { name: "tape", title: "Tape echo", params: tape::PARAMS, make: || Box::new(tape::TapeEcho::default()) },
    Builtin {
        name: "pitch_delay",
        title: "Pitch delay",
        params: pitch_delay::PARAMS,
        make: || Box::new(pitch_delay::PitchDelay::default()),
    },
    Builtin {
        name: "reverse_delay",
        title: "Reverse delay",
        params: reverse_delay::PARAMS,
        make: || Box::new(reverse_delay::ReverseDelay::default()),
    },
    Builtin {
        name: "multi_tap",
        title: "Multi-tap",
        params: multi_tap::PARAMS,
        make: || Box::new(multi_tap::MultiTap::default()),
    },
    Builtin {
        name: "granular_delay",
        title: "Granular delay",
        params: granular_delay::PARAMS,
        make: || Box::new(granular_delay::GranularDelay::default()),
    },
    Builtin { name: "stutter", title: "Stutter", params: stutter::PARAMS, make: || Box::new(stutter::Stutter::default()) },
    Builtin {
        name: "overdrive",
        title: "Overdrive",
        params: drive::overdrive::PARAMS,
        make: || Box::new(drive::Drive::new(drive::Kind::Overdrive)),
    },
    Builtin {
        name: "distortion",
        title: "Distortion",
        params: drive::distortion::PARAMS,
        make: || Box::new(drive::Drive::new(drive::Kind::Distortion)),
    },
    Builtin { name: "fuzz", title: "Fuzz", params: drive::fuzz::PARAMS, make: || Box::new(drive::Drive::new(drive::Kind::Fuzz)) },
    Builtin { name: "chorus", title: "Chorus", params: chorus::PARAMS, make: || Box::new(chorus::Chorus::default()) },
    Builtin { name: "flanger", title: "Flanger", params: flanger::PARAMS, make: || Box::new(flanger::Flanger::default()) },
    Builtin { name: "phaser", title: "Phaser", params: phaser::PARAMS, make: || Box::new(phaser::Phaser::default()) },
    Builtin { name: "vibrato", title: "Vibrato", params: vibrato::PARAMS, make: || Box::new(vibrato::Vibrato::default()) },
    Builtin { name: "tremolo", title: "Tremolo", params: tremolo::PARAMS, make: || Box::new(tremolo::Tremolo::default()) },
    Builtin { name: "amp", title: "Amp", params: amp::PARAMS, make: || Box::new(amp::Amp::default()) },
    Builtin { name: "cab", title: "Cab", params: cab::PARAMS, make: || Box::new(cab::Cab::default()) },
    Builtin { name: "wah", title: "Wah", params: wah::PARAMS, make: || Box::new(wah::Wah::default()) },
    Builtin { name: "octaver", title: "Octaver", params: octaver::PARAMS, make: || Box::new(octaver::Octaver::default()) },
    Builtin { name: "synth", title: "Synth", params: synth::PARAMS, make: || Box::new(synth::Synth::default()) },
    Builtin { name: "drums", title: "Drum machine", params: drums::PARAMS, make: || Box::new(drums::DrumMachine::default()) },
    Builtin { name: "sampler", title: "Sampler", params: sampler::PARAMS, make: || Box::new(sampler::Sampler::default()) },
    Builtin { name: "piano", title: "Piano", params: piano::PARAMS, make: || Box::new(piano::Piano::default()) },
    Builtin { name: "board", title: "Pedal board", params: board::PARAMS, make: || Box::new(board::Board::empty()) },
    Builtin { name: "utility", title: "Utility", params: utility::PARAMS, make: || Box::new(utility::Utility::default()) },
    Builtin { name: "tuner", title: "Tuner", params: tuner::PARAMS, make: || Box::new(tuner::Tuner::default()) },
    Builtin { name: "analyser", title: "Analyser", params: analyser::PARAMS, make: || Box::new(analyser::Analyser::default()) },
    Builtin {
        name: "loudness",
        title: "Loudness",
        params: loudness::PARAMS,
        make: || Box::new(loudness::LoudnessMeter::default()),
    },
];

pub fn builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// A built-in, or a node only a pedal board has (a Split, a Mix).
pub fn builtin_or_node(name: &str) -> Option<&'static Builtin> {
    builtin(name)
        .or_else(|| board::NODES.iter().find(|b| b.name == name))
        .or_else(|| modular::NODES.iter().find(|b| b.name == name))
}

/// How long a level change takes, so that moving a fader does not click.
const GLIDE_SECS: f64 = 0.02;

/// A value that moves to where it is set in equal steps over `GLIDE_SECS`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glide {
    pub now: f32,
    target: f32,
    step: f32,
    steps: u32,
    len: u32,
}

impl Glide {
    pub fn new(value: f32) -> Self {
        Self { now: value, target: value, step: 0.0, steps: 0, len: 1 }
    }

    pub fn prepare(&mut self, rate: f64) {
        self.len = ((GLIDE_SECS * rate) as u32).max(1);
    }

    pub fn set(&mut self, value: f32) {
        self.target = value;
        self.steps = self.len;
        self.step = (value - self.now) / self.len as f32;
    }

    pub fn snap(&mut self) {
        self.now = self.target;
        self.steps = 0;
    }

    pub fn next(&mut self) -> f32 {
        if self.steps > 0 {
            self.steps -= 1;
            self.now = if self.steps == 0 { self.target } else { self.now + self.step };
        }
        self.now
    }

    pub fn still(&self) -> bool {
        self.steps == 0
    }
}

/// The coefficient of a one-pole smoother that gets 1 − 1/e of the way in `secs`.
pub(crate) fn pole(secs: f64, rate: f64) -> f32 {
    if secs <= 0.0 { 0.0 } else { (-1.0 / (secs * rate)).exp() as f32 }
}

/// Values this small are taken as zero in feedback paths, so that a tail dies to true
/// silence rather than into subnormal numbers, which are slow on some CPUs (x86).
pub(crate) fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// dB of a linear level, with silence as a floor rather than minus infinity.
pub(crate) fn level_db(x: f32) -> f32 {
    20.0 * x.max(1e-10).log10()
}
