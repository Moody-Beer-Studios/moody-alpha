//! What Moody knows about a plug-in without hosting it: the scan's results, which are cached and
//! cross the helper process as JSON.

use std::path::PathBuf;

use moody_model::PluginFormat;
use serde::{Deserialize, Serialize};

/// One plug-in in a bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// Scans cached before VST3 was hosted have only CLAP plug-ins.
    #[serde(default = "clap")]
    pub format: PluginFormat,
    /// The `.clap` or `.vst3` bundle (or file) it lives in.
    pub bundle: PathBuf,
    /// CLAP's id, or a VST3 class id as 32 hex digits.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub description: String,
    /// CLAP feature tags such as `audio-effect`, `instrument`, `reverb`; VST3
    /// sub-categories such as `Fx`, `Instrument`, `Reverb`.
    pub features: Vec<String>,
    /// Empty for a VST3 plug-in until it is loaded: its scan does not instantiate it.
    pub audio_inputs: Vec<PortInfo>,
    pub audio_outputs: Vec<PortInfo>,
    pub note_inputs: u32,
    pub note_outputs: u32,
    /// Why it cannot be put in a chain, if it cannot. An instrument can (M5).
    pub not_an_effect: Option<String>,
}

impl PluginInfo {
    /// Whether it can be put in a chain: it has audio out. An instrument can, and plays
    /// the MIDI its track hears (M5).
    pub fn is_effect(&self) -> bool {
        self.not_an_effect.is_none()
    }

    /// Whether it plays notes: it says it is an instrument, or it takes notes and has no
    /// main audio input. The chooser shows these in a group of their own.
    pub fn is_instrument(&self) -> bool {
        self.features.iter().any(|f| f.eq_ignore_ascii_case("instrument"))
            || (self.note_inputs > 0 && !self.audio_inputs.iter().any(|p| p.main))
    }

    /// Whether it says it plays drums: VST3's `Drum` sub-category, CLAP's `drum` and
    /// `drum-machine` features. Its track's MIDI is then edited in the drum grid.
    pub fn is_drums(&self) -> bool {
        self.features.iter().any(|f| f.eq_ignore_ascii_case("drum") || f.eq_ignore_ascii_case("drum-machine"))
    }

    pub(crate) fn judge(&mut self) {
        self.not_an_effect = self.audio_outputs.is_empty().then(|| "it has no audio output".into());
    }

    /// What a VST3 scan can tell without making an instance: nothing against it. Whether it
    /// has the buses a chain needs is found when one is loaded.
    pub(crate) fn judge_by_category(&mut self) {
        self.not_an_effect = None;
    }
}

fn clap() -> PluginFormat {
    PluginFormat::Clap
}

/// An audio port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub channels: u32,
    /// The main port carries the signal; others are side-chains or extra outputs.
    pub main: bool,
    /// `mono`, `stereo` or another layout the plug-in names.
    pub port_type: Option<String>,
}

/// A parameter as the plug-in describes it. Values are in `min..=max`, and linear there as
/// the plug-in sees them, so that a control can drag across the range evenly and step by 1
/// when stepped: CLAP's plain values; for VST3 the normalised value, times the step count
/// when it has steps. What a value means is the plug-in's to say (`param_text`).
///
/// It crosses from a helper that hosts the plug-in as JSON, its numbers bit for bit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamInfo {
    pub id: u32,
    pub name: String,
    /// What VST3 shows after its value, such as `dB`; empty for CLAP, whose text has it.
    pub units: String,
    /// A path like `Oscillators/Osc 1` that groups parameters; empty when flat.
    pub module: String,
    #[serde(with = "bits")]
    pub min: f64,
    #[serde(with = "bits")]
    pub max: f64,
    #[serde(with = "bits")]
    pub default: f64,
    pub stepped: bool,
    pub hidden: bool,
    pub read_only: bool,
    pub bypass: bool,
    pub automatable: bool,
    pub is_enum: bool,
}

/// A number as its bits, for serde: what a plug-in gives may be infinite, which JSON has
/// no number for, and comes back as it was whatever it is.
pub(crate) mod bits {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(value.to_bits())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        u64::deserialize(deserializer).map(f64::from_bits)
    }
}
