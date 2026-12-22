//! The document. Plain data: positions are in seconds, levels in decibels, and nothing is
//! stored in samples (ARCHITECTURE §4 to §6).

use crate::gain::GainLine;
use crate::pitch::PitchEdits;
use crate::warp::Warp;
use crate::{
    Automation, ChannelFormat, ClickPattern, Error, FxSlot, ItemId, LaneId, Master, Output, Section, Send, SourceId, TempoMap,
    TrackId,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The version of the file format this build reads and writes.
pub const FORMAT: u32 = 6;

/// The shortest an item may be, in seconds.
pub const MIN_ITEM_LEN: f64 = 0.001;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format: u32,
    /// Preferred rate for recording and rendering. `None` follows the device. This is the
    /// only sample rate a project stores (E-3).
    pub record_rate: Option<u32>,
    pub sources: Vec<Source>,
    /// What the one timeline is set to, apart from its tracks: written beside them, at the
    /// top of the document.
    #[serde(flatten)]
    pub props: ProjectProps,
    pub tracks: Vec<Track>,
}

/// An audio file. Immutable: editing never rewrites it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: SourceId,
    /// Relative to the project folder when the file is inside it, with forward slashes.
    pub path: String,
    /// Content hash; the key for peaks and analysis caches.
    pub hash: String,
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

/// The settings of the project's timeline, replaced as a whole by `Op::SetProject`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectProps {
    pub tempo: TempoMap,
    /// By start. Documents from before sections have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    /// Arrangements (O-3): other orders to play the sections in. Written only when there
    /// are any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrangements: Vec<crate::Arrangement>,
    /// Documents from before the mix have a master at 0 dB with no fx.
    #[serde(default, skip_serializing_if = "Master::is_default")]
    pub master: Master,
    /// Visibility sets (T-8), in the order of their keys (`⌃1…9`). Documents from before
    /// them have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<crate::VisibilitySet>,
    /// Edit groups (D-7). Documents from before them have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<crate::EditGroup>,
    /// The changes of key (the Key lane), by bar: the piano roll shows which rows are in
    /// the key in force. Written only when there are any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<crate::KeyChange>,
    /// How many undo steps are kept beside the document (`.moody/history`): none is the
    /// default, 0 keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_history: Option<u32>,
}

/// The one track type: it can hold items and child tracks (T-1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    #[serde(flatten)]
    pub props: TrackProps,
    /// A track always has one. Their order means nothing for what is heard: the track
    /// plays the unmuted items of all of them (`Track::played`).
    pub lanes: Vec<Lane>,
    /// Its automation lanes and how it plays them (X-7).
    #[serde(default, skip_serializing_if = "Automation::is_empty")]
    pub automation: Automation,
    pub children: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackProps {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    pub gain_db: f64,
    /// −1 is hard left, +1 hard right.
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    pub armed: bool,
    /// Hears its input while armed (R-8); how is the `monitoring` setting's to say. Means
    /// nothing on a track that is not armed or takes MIDI. Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub monitor: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    /// It has no input: it cannot be armed and nothing is recorded on it (an fx return, a
    /// folder that is a bus). `input` and `midi_in` keep what it had, for when it is given
    /// an input again. Written only when on, so documents from before it read and write
    /// unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_input: bool,
    /// Inverts the polarity of what the track hears, before its fx.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phase: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx: Vec<FxSlot>,
    /// The whole chain is out of the sound, each fx keeping its own bypass for when the
    /// chain comes back (`TrackProps::fx_out`). Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fx_bypass: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<Send>,
    /// Device outputs of its own, in place of the master; only a top-level track has them
    /// (T-5, DESIGN §6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
    /// What plays in place of its items, polarity and fx while it is frozen (T-7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze: Option<Freeze>,
    /// How many channels its bus carries (E-8). Not written for stereo, so documents from
    /// before it read and write unchanged.
    #[serde(default, skip_serializing_if = "ChannelFormat::is_stereo")]
    pub format: ChannelFormat,
    /// The MIDI it hears (I-1): a track with one records MIDI, not audio, and plays what
    /// comes in through its instrument. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_in: Option<crate::MidiIn>,
    /// A hardware port and channel its MIDI goes to, in place of its instrument (I-5).
    /// Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_out: Option<crate::MidiOut>,
    /// The drum map its MIDI is edited with (I-2), by its name: the editor shows a drum
    /// grid with the map's rows rather than a piano roll. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_map: Option<String>,
    /// The device map that names its controllers and programs (I-4), by its id: the
    /// map file's name without `.toml`. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_map: Option<String>,
    /// On a folder: the tracks inside it are one edit group (D-7, `Project::edit_groups`).
    /// Means nothing on a track with no tracks inside. Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edit_as_one: bool,
    /// Names typed for its MIDI controllers ("cc74": "Cutoff"), over the device map's:
    /// the Editor's lanes and the automation rows go by them. Written only when there are.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub control_names: std::collections::BTreeMap<String, String>,
    /// How its notes lie on the trackpad (`#trackpad-notes`); None until they are first
    /// changed, which starts from `NotePads::for_track`. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pads: Option<crate::NotePads>,
}

impl TrackProps {
    /// Whether `slot` of its chain is out of the sound: by its own bypass or the chain's.
    pub fn fx_out(&self, slot: &FxSlot) -> bool {
        self.fx_bypass || slot.bypass
    }
}

/// A frozen track: its items through its polarity and fx, rendered once to a file, which
/// plays before its fader, pan and sends, so the mix still works on it. The file is the
/// project's cache (`.moody/freeze/<id>.wav`): when it is lost or no longer fits the
/// track (`key`), the track plays live until it is frozen again.
///
/// A frozen folder is the same with everything inside it in the file: the tracks in it,
/// through their chains, faders and pans, summed through the folder's polarity and fx.
/// Nothing inside it is computed while it is frozen. A track inside whose sends leave the
/// folder has a file of its own (`taps`), which it plays into those sends alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Freeze {
    /// Names the file; not a source of the project's, so no item, relink or collect sees it.
    pub id: SourceId,
    /// What the track was when it was frozen, as `moody_engine::freeze::key` puts it.
    pub key: String,
    /// On a folder: the tracks inside it whose sends leave it, each with its file. Written
    /// only when there are, so documents from before folders froze read and write unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<FreezeTap>,
}

impl Freeze {
    /// A freeze of a track, or of a folder nothing leaves but through its own output.
    pub fn new(id: SourceId, key: impl Into<String>) -> Self {
        Self { id, key: key.into(), taps: Vec::new() }
    }

    /// Every file of the freeze: its own, then its taps'.
    pub fn files(&self) -> impl Iterator<Item = SourceId> + '_ {
        std::iter::once(self.id).chain(self.taps.iter().map(|t| t.id))
    }
}

/// What a track inside a frozen folder plays into the sends that leave the folder: its own
/// output as it was before its fader, rendered to a file with the folder's. Its fader, pan
/// and those sends then act on the file as they did on the track, so a send's level, its
/// mute and all it feeds stay live.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FreezeTap {
    pub track: TrackId,
    pub id: SourceId,
}

/// The device inputs a track records from: `count` channels starting at `first` (1-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    pub first: u16,
    pub count: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub id: LaneId,
    pub name: String,
    /// Its place in the window's palette of lane colours, given when the lane is added so
    /// that it differs from the track's other lanes, and kept when lanes move or go. None
    /// on the lane a track starts with: its place among the lanes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<u8>,
    /// Kept sorted by start, then id, so the file order is stable.
    pub items: Vec<Item>,
}

impl Lane {
    pub fn new(name: impl Into<String>) -> Self {
        Self { id: LaneId::new(), name: name.into(), colour: None, items: Vec::new() }
    }
}

/// A stretch of content placed on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// Position on the timeline, seconds.
    pub start: f64,
    pub len: f64,
    pub content: Content,
    pub gain_db: f64,
    pub fade_in: Fade,
    pub fade_out: Fade,
    /// Whether it does not play: the one flag that decides what a track with takes plays
    /// (a take that was not chosen and an item that was muted are the same thing).
    pub mute: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    /// Always written; read as musical when missing.
    #[serde(default)]
    pub timebase: Timebase,
    /// Plays its stretch of the source backwards (D-13): the same stretch, so reversing
    /// twice gives back what was there. Written only when set.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reversed: bool,
    /// How readily its transients show, 0 (only the clearest) to 1 (D-8); none is the
    /// default. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<f64>,
    /// Rendered through its track's fx in place (D-12): it holds what they made, so it
    /// plays after them, not through them again. Written only when set.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rendered: bool,
    /// Where it plays which second of its source (D-10), in its unwarped frame (see
    /// `warp`): stretched between markers, with its pitch kept. Written only when it has
    /// markers.
    #[serde(default, skip_serializing_if = "Warp::is_empty")]
    pub warp: Warp,
    /// Its warp plays as a tape would: the pitch follows the speed, where otherwise it is
    /// kept. Nothing to hear without markers. Written only when set.
    #[serde(default, skip_serializing_if = "is_false")]
    pub varispeed: bool,
    /// Played this many semitones higher (lower when negative) with its length kept:
    /// through the stretcher's grains, each read faster or slower. Never with `varispeed`,
    /// whose pitch follows the speed instead. Written only when set.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub transpose: f64,
    /// What it holds, for how its stretch and transpose are played (D-10): nothing to hear
    /// without either, nor in a varispeed item. Written only when set.
    #[serde(default, skip_serializing_if = "StretchMode::is_general")]
    pub stretch_mode: StretchMode,
    /// Its level over time, in its source's seconds (16a, `gain`): played before its gain
    /// and fades. Written only when it has points.
    #[serde(default, skip_serializing_if = "GainLine::is_empty")]
    pub gain_line: GainLine,
    /// What is changed of its sung notes (16a, `pitch`), by source second: played through
    /// the pitch shifter. Written only when it has edits.
    #[serde(default, skip_serializing_if = "PitchEdits::is_empty")]
    pub pitch: PitchEdits,
    /// Where it meets the grid, seconds after its start: a snapped move puts this on the
    /// grid instead of its start. A take fitted to its attacks (R-10) keeps its punch-in
    /// here. Trimming leaves it where it is on the timeline; written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<f64>,
    /// A drum part that follows a track (16b): what its notes are made from, made again by
    /// the core when it or its source changes. MIDI items only; written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<crate::Follow>,
}

fn is_false(b: &bool) -> bool {
    !*b
}
/// What an item plays. Code that only makes sense for audio matches on this rather than
/// assuming it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    /// A window onto a source.
    Audio {
        source: SourceId,
        /// Where in the source the item starts, seconds.
        offset: f64,
    },
    /// Clicks on the bars and beats of the project. They sit at song positions, not
    /// relative to the item, and have no end, so the item can grow as far as it likes.
    Click(ClickPattern),
    /// Notes and controller events (`midi.rs`), which follow the tempo.
    Midi(crate::Midi),
}

/// What an item's position follows when the tempo map changes (M-2). Positions are
/// stored in seconds either way: a tempo edit moves musical items to keep their beat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timebase {
    /// Stays at its beat.
    #[default]
    Musical,
    /// Stays at its time.
    Absolute,
}

/// What an item is stretched as (D-10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StretchMode {
    /// Anything: drums, a band, a riff.
    #[default]
    General,
    /// One voice, or an instrument that plays one note at a time.
    Voice,
    /// Chords that ring.
    Chords,
}

impl StretchMode {
    pub const ALL: [Self; 3] = [Self::General, Self::Voice, Self::Chords];

    /// As a file and an action's argument have it, and people read it.
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Voice => "voice",
            Self::Chords => "chords",
        }
    }

    pub fn is_general(&self) -> bool {
        *self == Self::General
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fade {
    pub len: f64,
    /// A fade stored without a shape is what every fade was before shapes were chosen:
    /// equal-power, which is also `Default`. The new default for item fades is
    /// `FadeShape::ITEM`, taken when a fade gets its first length, never by reading a file.
    #[serde(default)]
    pub shape: FadeShape,
    /// How the curve bends, -1 to 1: positive rises sooner, negative later, 0 is the shape as
    /// it is. Not written when 0, so that files without it read unchanged.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend: f64,
}

fn is_zero(n: &f64) -> bool {
    *n == 0.0
}

impl Fade {
    /// The gain, 0 to 1, a fade has `x` of the way through it (0 its silent end, 1 its full
    /// end). The one curve the engine and the drawing both use. The three smooth shapes are
    /// warped by `bend`, which keeps both ends and monotonicity; the S-curve takes it as
    /// its steepness instead, since a warp would only make it lopsided.
    pub fn gain(&self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let bend = self.bend.clamp(-1.0, 1.0);
        if let Some(gain) = self.shape.reaper(x, bend) {
            return gain;
        }
        if self.shape == FadeShape::SCurve {
            return FadeShape::s_curve(x, 1.0 + 2.0 * (bend + 1.0));
        }
        if bend == 0.0 {
            return self.shape.gain(x);
        }
        self.shape.gain(x.powf(4f64.powf(-bend)))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeShape {
    Linear,
    /// Keeps the loudness of two uncorrelated sources steady across a crossfade.
    #[default]
    EqualPower,
    /// An even change in loudness: linear in decibels over `LOG_RANGE_DB`.
    Logarithmic,
    /// Eases in and out: `x^p / (x^p + (1-x)^p)`, steeper in the middle the larger `p`.
    SCurve,
    /// The six below are Reaper's fades, so that a fade brought from it sounds as it did:
    /// its curves to the last bit of a 24-bit render (`tools/reaper_fades.py` measures
    /// them). The bend is Reaper's curvature, turned to Moody's sense (positive rises
    /// sooner): the negated curvature of a fade-in, the curvature as it is of a fade-out.
    ///
    /// Its linear (0) and its two steep shapes (3, 4), which are one curve: a line that
    /// the bend blends into `x^4` or `1 - (1-x)^4`.
    ReaperLinear,
    /// Its fast start (1): `1 - (1-x)^2`, blended into `x^4` or `sqrt(1 - (1-x)^8)`.
    ReaperFastStart,
    /// Its slow start (2): a line blended into `x^2` or `1 - (1-x)^2`.
    ReaperSlowStart,
    /// Its S-curve (5): `3x^2 - 2x^3`, which the bend slides sooner or later.
    ReaperSCurve,
    /// Its steep S-curve (6): two quartics that meet in the middle, slid likewise.
    ReaperSteep,
    /// Its equal power (7): a quartic near `sin(x pi/2)`, blended into `x^4`; bent the
    /// other way it is what keeps the power even against that.
    ReaperEqualPower,
}

/// How far down a logarithmic fade starts (or ends), decibels.
pub const LOG_RANGE_DB: f64 = 60.0;

impl FadeShape {
    /// The shape a fade of an item takes when it is first given a length.
    /// Crossfades are equal-power instead.
    pub const ITEM: FadeShape = FadeShape::Logarithmic;

    /// The gain, 0 to 1, a fade of this shape has `x` of the way through it, 0 being its
    /// silent end and 1 its full end (`x` is clamped). The one curve the engine and the
    /// drawing of the waveform both use. The logarithmic one is `10^(-3 (1 - x))` lifted
    /// and scaled to start at exactly 0 and end at exactly 1, so that it is continuous,
    /// monotonic and, away from the silent end, 60 dB per unit of `x`. The S-curve here is
    /// the one of bend 0; `Fade::gain` is the one that bends.
    pub fn gain(self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 || x >= 1.0 {
            return x;
        }
        if let Some(gain) = self.reaper(x, 0.0) {
            return gain;
        }
        match self {
            FadeShape::SCurve => FadeShape::s_curve(x, 3.0),
            FadeShape::Linear => x,
            FadeShape::EqualPower => (x * std::f64::consts::FRAC_PI_2).sin(),
            FadeShape::Logarithmic => {
                let (floor, rate) = (10f64.powf(-LOG_RANGE_DB / 20.0), -LOG_RANGE_DB / 20.0);
                ((10f64.powf(rate * (1.0 - x)) - floor) / (1.0 - floor)).max(0.0)
            }
            // Reaper's: answered above.
            _ => x,
        }
    }

    /// The gain of one of Reaper's shapes `x` of the way (0 to 1, ends excluded) with
    /// `bend`; none for Moody's own shapes.
    fn reaper(self, x: f64, bend: f64) -> Option<f64> {
        use std::f64::consts::PI;
        // Reaper's curvature, as a fade-in has it: positive is later.
        let c = -bend;
        let lerp = |a: f64, b: f64| a + (b - a) * c.abs();
        let quartic = |x: f64| x.powi(4);
        let equal = |x: f64| PI / 2.0 * x + (4.0 - 1.25 * PI) * x * x - (4.0 - PI) * x.powi(3) + (1.0 - PI / 4.0) * quartic(x);
        // Time slid along a quadratic Bezier from (0,0) to (1,1) by way of (.5+k, .5-k).
        let slid = |k: f64| {
            if k.abs() < 1e-9 {
                return x;
            }
            let b = 1.0 + 2.0 * k;
            let s = (b - (b * b - 8.0 * k * x).max(0.0).sqrt()) / (4.0 * k);
            s - 2.0 * k * s * (1.0 - s)
        };
        let late = c > 0.0;
        Some(match self {
            FadeShape::ReaperLinear => lerp(x, if late { quartic(x) } else { 1.0 - quartic(1.0 - x) }),
            FadeShape::ReaperFastStart => {
                lerp(1.0 - (1.0 - x) * (1.0 - x), if late { quartic(x) } else { (1.0 - (1.0 - x).powi(8)).sqrt() })
            }
            FadeShape::ReaperSlowStart => lerp(x, if late { x * x } else { 1.0 - (1.0 - x) * (1.0 - x) }),
            FadeShape::ReaperSCurve => {
                let u = slid(0.25 * c);
                u * u * (3.0 - 2.0 * u)
            }
            FadeShape::ReaperSteep => {
                let u = slid(0.3125 * c);
                if u < 0.5 { 0.5 * quartic(2.0 * u) } else { 1.0 - 0.5 * quartic(2.0 * (1.0 - u)) }
            }
            FadeShape::ReaperEqualPower if c >= 0.0 => lerp(equal(x), quartic(x)),
            FadeShape::ReaperEqualPower => {
                let other = lerp(equal(1.0 - x), quartic(1.0 - x));
                (1.0 - other * other).max(0.0).sqrt()
            }
            _ => return None,
        })
    }

    /// `x^p / (x^p + (1-x)^p)`, exact at both ends.
    fn s_curve(x: f64, p: f64) -> f64 {
        if x <= 0.0 {
            0.0
        } else if x >= 1.0 {
            1.0
        } else {
            let (a, b) = (x.powf(p), (1.0 - x).powf(p));
            a / (a + b)
        }
    }

    /// Moody's own shapes, in the order a double click goes through them, and Reaper's.
    pub const ALL: [FadeShape; 10] = [
        FadeShape::Logarithmic,
        FadeShape::EqualPower,
        FadeShape::Linear,
        FadeShape::SCurve,
        FadeShape::ReaperLinear,
        FadeShape::ReaperFastStart,
        FadeShape::ReaperSlowStart,
        FadeShape::ReaperSCurve,
        FadeShape::ReaperSteep,
        FadeShape::ReaperEqualPower,
    ];

    /// The next shape when a fade is double-clicked: logarithmic, equal-power, linear,
    /// S-curve. Reaper's are not in the round (an action sets them): one of them goes to
    /// the first.
    pub fn next(self) -> FadeShape {
        match self {
            FadeShape::Logarithmic => FadeShape::EqualPower,
            FadeShape::EqualPower => FadeShape::Linear,
            FadeShape::Linear => FadeShape::SCurve,
            _ => FadeShape::Logarithmic,
        }
    }

    /// The name actions use for it.
    pub fn name(self) -> &'static str {
        match self {
            FadeShape::Linear => "linear",
            FadeShape::EqualPower => "equal_power",
            FadeShape::Logarithmic => "logarithmic",
            FadeShape::SCurve => "s_curve",
            FadeShape::ReaperLinear => "reaper_linear",
            FadeShape::ReaperFastStart => "reaper_fast_start",
            FadeShape::ReaperSlowStart => "reaper_slow_start",
            FadeShape::ReaperSCurve => "reaper_s_curve",
            FadeShape::ReaperSteep => "reaper_steep",
            FadeShape::ReaperEqualPower => "reaper_equal_power",
        }
    }

    /// The shape an action's name stands for.
    pub fn from_name(name: &str) -> Option<FadeShape> {
        FadeShape::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Stored as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour(pub u8, pub u8, pub u8);

impl Serialize for Colour {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2))
    }
}

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii());
        let byte = |i: usize| hex.and_then(|h| u8::from_str_radix(&h[i..i + 2], 16).ok());
        match (byte(0), byte(2), byte(4)) {
            (Some(r), Some(g), Some(b)) => Ok(Colour(r, g, b)),
            _ => Err(serde::de::Error::custom(format!("not a colour: {text:?}"))),
        }
    }
}

/// Where a track sits: at the top of the project or under another track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parent {
    Root,
    Track(TrackId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackSlot {
    pub parent: Parent,
    pub index: usize,
}

/// An item together with where it lives.
#[derive(Clone, Copy, Debug)]
pub struct ItemRef<'a> {
    pub track: &'a Track,
    pub lane: &'a Lane,
    pub item: &'a Item,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// An empty project.
    pub fn new() -> Self {
        Self {
            format: FORMAT,
            record_rate: None,
            sources: Vec::new(),
            props: ProjectProps {
                tempo: TempoMap::default(),
                sections: Vec::new(),
                arrangements: Vec::new(),
                master: Master::default(),
                sets: Vec::new(),
                groups: Vec::new(),
                keys: Vec::new(),
                keep_history: None,
            },
            tracks: Vec::new(),
        }
    }

    pub fn source(&self, id: SourceId) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// Every track, parents before children.
    pub fn all_tracks(&self) -> Vec<&Track> {
        let mut out = Vec::new();
        walk(&self.tracks, 0, &mut |t, _| out.push(t));
        out
    }

    /// Tracks in display order with their depth in the tree.
    pub fn tracks_flat(&self) -> Vec<(&Track, usize)> {
        let mut out = Vec::new();
        walk(&self.tracks, 0, &mut |t, depth| out.push((t, depth)));
        out
    }

    /// The end of the last item, seconds.
    pub fn end(&self) -> f64 {
        self.all_tracks().into_iter().flat_map(|t| t.items()).map(Item::end).fold(0.0, f64::max)
    }

    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.all_tracks().into_iter().find(|t| t.id == id)
    }

    /// The frozen folder `id` is inside, if it is in one: the outermost, whose files hold
    /// everything below it. Never the track itself.
    pub fn frozen_above(&self, id: TrackId) -> Option<&Track> {
        fn search<'a>(tracks: &'a [Track], id: TrackId, above: Option<&'a Track>) -> Option<Option<&'a Track>> {
            tracks.iter().find_map(|t| {
                if t.id == id {
                    return Some(above);
                }
                search(&t.children, id, above.or(t.props.freeze.as_ref().map(|_| t)))
            })
        }
        search(&self.tracks, id, None).flatten()
    }

    pub fn lane(&self, id: LaneId) -> Option<(&Track, &Lane)> {
        self.all_tracks().into_iter().find_map(|t| t.lanes.iter().find(|l| l.id == id).map(|l| (t, l)))
    }

    pub fn item(&self, id: ItemId) -> Option<ItemRef<'_>> {
        self.all_tracks().into_iter().find_map(|track| {
            track.lanes.iter().find_map(|lane| lane.items.iter().find(|i| i.id == id).map(|item| ItemRef { track, lane, item }))
        })
    }

    /// Where a track sits among its siblings.
    pub fn slot_of(&self, id: TrackId) -> Option<TrackSlot> {
        fn search(tracks: &[Track], parent: Parent, id: TrackId) -> Option<TrackSlot> {
            tracks.iter().enumerate().find_map(|(index, t)| {
                if t.id == id { Some(TrackSlot { parent, index }) } else { search(&t.children, Parent::Track(t.id), id) }
            })
        }
        search(&self.tracks, Parent::Root, id)
    }

    pub(crate) fn track_mut(&mut self, id: TrackId) -> Result<&mut Track, Error> {
        fn search(tracks: &mut [Track], id: TrackId) -> Option<&mut Track> {
            for t in tracks {
                if t.id == id {
                    return Some(t);
                }
                if let Some(found) = search(&mut t.children, id) {
                    return Some(found);
                }
            }
            None
        }
        search(&mut self.tracks, id).ok_or(Error::missing("track", id))
    }

    pub(crate) fn siblings_mut(&mut self, parent: Parent) -> Result<&mut Vec<Track>, Error> {
        match parent {
            Parent::Root => Ok(&mut self.tracks),
            Parent::Track(id) => Ok(&mut self.track_mut(id)?.children),
        }
    }

    pub(crate) fn lane_mut(&mut self, id: LaneId) -> Result<&mut Lane, Error> {
        fn search(tracks: &mut [Track], id: LaneId) -> Option<&mut Lane> {
            for t in tracks {
                if let Some(i) = t.lanes.iter().position(|l| l.id == id) {
                    return Some(&mut t.lanes[i]);
                }
                if let Some(found) = search(&mut t.children, id) {
                    return Some(found);
                }
            }
            None
        }
        search(&mut self.tracks, id).ok_or(Error::missing("lane", id))
    }

    /// The document as text: pretty JSON with a stable key order (S-1).
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a project always serialises");
        text.push('\n');
        text
    }

    /// Reads a document of this format, or of an older one that is still read, which is
    /// migrated (S-6).
    pub fn from_json(text: &str) -> Result<Self, Error> {
        Self::from_json_reporting(text).map(|(project, _)| project)
    }

    /// As `from_json`, and also the format the text was in when it had to be migrated, so
    /// that the caller can keep a copy of the original.
    pub fn from_json_reporting(text: &str) -> Result<(Self, Option<u32>), Error> {
        let mut value: serde_json::Value = serde_json::from_str(text).map_err(|e| Error::Format(e.to_string()))?;
        let migrated = crate::migrate::migrate(&mut value)?;
        let project = serde_json::from_value(value).map_err(|e| Error::Format(e.to_string()))?;
        Ok((project, migrated))
    }
}

fn walk<'a>(tracks: &'a [Track], depth: usize, visit: &mut impl FnMut(&'a Track, usize)) {
    for t in tracks {
        visit(t, depth);
        walk(&t.children, depth + 1, visit);
    }
}

impl Source {
    /// Length in seconds.
    pub fn secs(&self) -> f64 {
        self.frames as f64 / self.rate as f64
    }
}

impl Track {
    /// A track with default settings and one empty lane.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: TrackId::new(),
            props: TrackProps {
                name: name.into(),
                colour: None,
                gain_db: 0.0,
                pan: 0.0,
                mute: false,
                solo: false,
                armed: false,
                monitor: false,
                input: None,
                no_input: false,
                phase: false,
                fx: Vec::new(),
                fx_bypass: false,
                sends: Vec::new(),
                output: None,
                freeze: None,
                format: ChannelFormat::Stereo,
                midi_in: None,
                midi_out: None,
                drum_map: None,
                device_map: None,
                edit_as_one: false,
                control_names: Default::default(),
                pads: None,
            },
            lanes: vec![Lane::new("Take 1")],
            automation: Automation::default(),
            children: Vec::new(),
        }
    }

    /// The items on all lanes of this track (not of its children).
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.lanes.iter().flat_map(|l| l.items.iter())
    }

    /// Whether this is a click track: it has items, and all of them are click regions.
    /// What it is called does not matter, so it can be renamed.
    pub fn is_click(&self) -> bool {
        let mut items = self.items().peekable();
        items.peek().is_some() && items.all(|i| matches!(i.content, Content::Click(_)))
    }

    /// Whether it takes MIDI: it has a MIDI input, which a track with an instrument gets.
    /// Such a track records MIDI rather than audio.
    pub fn takes_midi(&self) -> bool {
        self.props.midi_in.is_some()
    }
}

impl Item {
    /// An item showing `len` seconds of a source from `offset`, with no fades.
    pub fn new(source: SourceId, start: f64, len: f64, offset: f64) -> Self {
        Self::with(Content::Audio { source, offset }, start, len)
    }

    /// A click region from `start`, `len` seconds long.
    pub fn click(pattern: ClickPattern, start: f64, len: f64) -> Self {
        Self::with(Content::Click(pattern), start, len)
    }

    /// A MIDI item from `start`, `len` seconds long, its clip counted from its start.
    pub fn new_midi(clip: crate::Clip, start: f64, len: f64) -> Self {
        Self::with(Content::Midi(crate::Midi::new(clip)), start, len)
    }

    fn with(content: Content, start: f64, len: f64) -> Self {
        Self {
            id: ItemId::new(),
            start,
            len,
            content,
            gain_db: 0.0,
            fade_in: Fade::default(),
            fade_out: Fade::default(),
            mute: false,
            name: None,
            colour: None,
            timebase: Timebase::Musical,
            reversed: false,
            sensitivity: None,
            rendered: false,
            varispeed: false,
            transpose: 0.0,
            stretch_mode: StretchMode::General,
            warp: Warp::default(),
            gain_line: GainLine::default(),
            pitch: PitchEdits::default(),
            anchor: None,
            follow: None,
        }
    }

    pub fn end(&self) -> f64 {
        self.start + self.len
    }

    /// Where on the timeline it meets the grid: its anchor, or else its start.
    pub fn grid_point(&self) -> f64 {
        self.start + self.anchor.unwrap_or(0.0)
    }

    /// Keeps its anchor where it was on the timeline, its start having moved from `was`.
    fn anchored_from(&mut self, was: f64) {
        if let Some(anchor) = &mut self.anchor {
            *anchor += was - self.start;
        }
    }

    /// Source seconds read a second heard within a grain, for its `transpose`: 1 when it
    /// has none, 2 an octave up.
    pub fn transpose_ratio(&self) -> f64 {
        if self.transpose == 0.0 { 1.0 } else { (self.transpose / 12.0).exp2() }
    }

    /// The source an audio item shows.
    pub fn source(&self) -> Option<SourceId> {
        match self.content {
            Content::Audio { source, .. } => Some(source),
            Content::Click(_) | Content::Midi(_) => None,
        }
    }

    /// Where in its source an audio item starts, seconds; for a MIDI item, how far its
    /// clip's origin is before its start.
    pub fn offset(&self) -> Option<f64> {
        match &self.content {
            Content::Audio { offset, .. } => Some(*offset),
            Content::Midi(midi) => Some(midi.offset),
            Content::Click(_) => None,
        }
    }

    pub fn click_pattern(&self) -> Option<&ClickPattern> {
        match &self.content {
            Content::Click(pattern) => Some(pattern),
            Content::Audio { .. } | Content::Midi(_) => None,
        }
    }

    /// The MIDI of a MIDI item.
    pub fn midi(&self) -> Option<&crate::Midi> {
        match &self.content {
            Content::Midi(midi) => Some(midi),
            _ => None,
        }
    }

    pub fn is_midi(&self) -> bool {
        matches!(self.content, Content::Midi(_))
    }

    /// Whether `at` is far enough inside the item to split there.
    pub fn can_split_at(&self, at: f64) -> bool {
        at >= self.start + MIN_ITEM_LEN && at <= self.end() - MIN_ITEM_LEN
    }

    /// The two halves of this item cut at timeline position `at`. The left half keeps the
    /// id; the cut edges get no fade.
    pub fn split_at(&self, at: f64) -> (Item, Item) {
        let cut = at - self.start;
        let mut left = self.clone();
        left.len = cut;
        left.fade_out = Fade { len: 0.0, ..self.fade_out };
        left.fit_fades();
        let mut right = self.clone();
        right.id = ItemId::new();
        right.start = at;
        right.anchored_from(self.start);
        right.len = self.len - cut;
        left.cut_source(self, self.start, at);
        right.cut_source(self, at, self.end());
        right.fade_in = Fade { len: 0.0, ..self.fade_in };
        right.fit_fades();
        (left, right)
    }

    /// This item with its edges moved to `start` and `end`, as far as the content allows:
    /// an edge cannot pass the other edge, time zero, or either end of an audio source
    /// `source_secs` long (which nothing else reads). The content stays where it is on
    /// the timeline.
    pub fn trimmed(&self, source_secs: f64, start: f64, end: f64) -> Item {
        // Where the source's start and end are on the timeline; reversed, its end is first.
        // In the unwarped frame they are where the warp plays the source's first and last
        // second (at 0 and `source_secs` without one).
        let (first, last) = (self.warp.position(0.0), self.warp.position(source_secs));
        let (earliest, latest) = match self.content {
            Content::Audio { offset, .. } if self.reversed => {
                ((self.end() + offset - last).max(0.0), self.end() + offset - first)
            }
            Content::Audio { offset, .. } => ((self.start - offset + first).max(0.0), self.start - offset + last),
            // Notes have no end: what is outside the window is silence or hidden notes.
            Content::Click(_) | Content::Midi(_) => (0.0, f64::INFINITY),
        };
        let start = start.min(self.end() - MIN_ITEM_LEN).max(earliest);
        let end = end.max(start + MIN_ITEM_LEN).min(latest.max(start + MIN_ITEM_LEN));
        let mut item = self.clone();
        item.cut_source(self, start, end);
        item.start = start;
        item.anchored_from(self.start);
        item.len = end - start;
        item.fit_fades();
        item
    }

    /// Makes this audio item, a copy of `whole` that is to show only `start..end` of the
    /// timeline (inside or around it), start in the source where that stretch does. A
    /// reversed item plays its source from the end of its stretch, so a cut at its start
    /// leaves its offset and a cut at its end moves it.
    pub fn cut_source(&mut self, whole: &Item, start: f64, end: f64) {
        let moved = if whole.reversed { whole.end() - end } else { start - whole.start };
        match (&mut self.content, whole.offset()) {
            (Content::Audio { offset, .. }, Some(from)) => *offset = (from + moved).max(whole.warp.position(0.0).min(0.0)),
            // The origin stays where it is: a MIDI item may start before it.
            (Content::Midi(midi), Some(from)) => midi.offset = from + moved,
            _ => {}
        }
    }

    /// Where in its source an audio item plays at `t` on the timeline, seconds: backwards
    /// from the end of its stretch when reversed.
    pub fn source_at(&self, t: f64) -> Option<f64> {
        let offset = self.offset()?;
        Some(self.warp.source(if self.reversed { offset + self.end() - t } else { offset + t - self.start }))
    }

    /// Where in its unwarped frame (see `warp`) an audio item is at `t` on the timeline.
    pub fn frame_at(&self, t: f64) -> Option<f64> {
        let offset = self.offset()?;
        Some(if self.reversed { offset + self.end() - t } else { offset + t - self.start })
    }

    /// Where on the timeline the item is at `x` of its unwarped frame.
    pub fn time_of_frame(&self, x: f64) -> Option<f64> {
        let offset = self.offset()?;
        Some(if self.reversed { self.end() - (x - offset) } else { self.start + x - offset })
    }

    /// Where on the timeline the audio item plays its source's second `s`, if it is in the
    /// item's stretch of it.
    pub fn time_of_source(&self, s: f64) -> Option<f64> {
        let offset = self.offset()?;
        let x = self.warp.position(s);
        let t = if self.reversed { self.end() - (x - offset) } else { self.start + x - offset };
        (x >= offset && x <= offset + self.len).then_some(t)
    }

    /// Whether `next`, an audio item, plays on in its source from where this one stops,
    /// in the same direction: as the two halves of a split do.
    pub fn runs_into(&self, next: &Item) -> bool {
        const NEAR: f64 = 1e-6;
        match (&self.content, &next.content) {
            (Content::Audio { source: a, offset: at }, Content::Audio { source: b, offset: bt }) => {
                a == b
                    && self.reversed == next.reversed
                    && self.rendered == next.rendered
                    && self.varispeed == next.varispeed
                    && self.transpose == next.transpose
                    && self.stretch_mode == next.stretch_mode
                    && self.warp == next.warp
                    && self.gain_line == next.gain_line
                    && self.pitch == next.pitch
                    && match self.reversed {
                        false => (bt - (at + self.len)).abs() < NEAR,
                        true => (at - (bt + next.len)).abs() < NEAR,
                    }
            }
            _ => false,
        }
    }

    /// Shortens the fades so that they fit in the item without overlapping.
    pub fn fit_fades(&mut self) {
        self.fade_in.len = self.fade_in.len.clamp(0.0, self.len);
        self.fade_out.len = self.fade_out.len.clamp(0.0, self.len - self.fade_in.len);
    }
}
