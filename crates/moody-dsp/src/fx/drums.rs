//! The Drum machine: 16 pads, each played by one key. A pad's sound is either made as it
//! plays (a kick, a snare, hats: the Moody kit, so that no samples ship with Moody) or a
//! sample. Each pad has the same few values (tune, decay, level, pan, tone, character,
//! start); what tone and character do depends on the sound. A pad in a choke group stops
//! the others of its group (an open hat stopped by the closed one).
//!
//! The pads themselves (key, sound, choke group) are not values but the document's: the
//! rack makes a new instance when they change (`DrumMachine::new`).

mod classic;

use super::wah::Tpt;
use super::{Fx, ParamDesc, Readout, Unit, flush};
use crate::db_to_gain;
use crate::midi::MidiEvent;
use std::f64::consts::TAU;
use std::sync::Arc;

/// How many pads a kit has.
/// The built-in's name.
pub const NAME: &str = "drums";
pub const PADS: usize = 16;
/// The values each pad has, numbered `pad * PER_PAD + value`.
pub const PER_PAD: u32 = 8;
pub const TUNE: u32 = 0;
pub const DECAY: u32 = 1;
pub const LEVEL: u32 = 2;
pub const PAN: u32 = 3;
pub const TONE: u32 = 4;
pub const CHARACTER: u32 = 5;
pub const START: u32 = 6;
/// The kit's own values, after the pads'.
pub const VELOCITY: u32 = PADS as u32 * PER_PAD;
pub const KIT_LEVEL: u32 = VELOCITY + 1;

/// The id of value `value` of pad `pad` (from 0).
pub const fn param(pad: usize, value: u32) -> u32 {
    pad as u32 * PER_PAD + value
}

macro_rules! pads {
    ($($n:literal),*) => {
        &[
            $(
                ParamDesc::new(($n - 1) * PER_PAD + TUNE, concat!("pad", $n, "_tune"), "Tune", -24.0, 24.0, 0.0, Unit::Semitones).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + DECAY, concat!("pad", $n, "_decay"), "Decay", 10.0, 400.0, 100.0, Unit::Percent).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + LEVEL, concat!("pad", $n, "_level"), "Level", -48.0, 12.0, 0.0, Unit::Db).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + PAN, concat!("pad", $n, "_pan"), "Pan", -100.0, 100.0, 0.0, Unit::Percent).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + TONE, concat!("pad", $n, "_tone"), "Tone", 0.0, 100.0, 50.0, Unit::Percent).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + CHARACTER, concat!("pad", $n, "_character"), "Character", 0.0, 100.0, 50.0, Unit::Percent).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + START, concat!("pad", $n, "_start"), "Start", 0.0, 1000.0, 0.0, Unit::Ms).in_group(concat!("Pad ", $n)),
                ParamDesc::new(($n - 1) * PER_PAD + 7, concat!("pad", $n, "_spare"), "Spare", 0.0, 1.0, 0.0, Unit::Percent).in_group(concat!("Pad ", $n)).in_picture(),
            )*
            ParamDesc::new(VELOCITY, "velocity", "Velocity", 0.0, 100.0, 70.0, Unit::Percent),
            ParamDesc::new(KIT_LEVEL, "level", "Level", -24.0, 12.0, -8.0, Unit::Db),
        ]
    };
}

pub const PARAMS: &[ParamDesc] = pads!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);

/// A sound Moody makes, by the name the document stores it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Kick,
    Rim,
    Snare,
    Clap,
    Tom,
    Hat,
    OpenHat,
    Crash,
    Ride,
    Cowbell,
    Shaker,
    BoomKick,
    BoomSnare,
    BoomClap,
    BoomTom,
    BoomConga,
    BoomRim,
    BoomClave,
    BoomHat,
    BoomOpenHat,
    BoomCymbal,
    BoomCowbell,
    BoomMaracas,
    PunchKick,
    PunchSnare,
    PunchClap,
    PunchTom,
    PunchRim,
    PunchHat,
    PunchOpenHat,
    PunchCrash,
    PunchRide,
    TickKick,
    TickSnare,
    TickTom,
    TickHat,
    TickOpenHat,
    TickCymbal,
}

impl Voice {
    pub const ALL: [Voice; 38] = [
        Voice::Kick,
        Voice::Rim,
        Voice::Snare,
        Voice::Clap,
        Voice::Tom,
        Voice::Hat,
        Voice::OpenHat,
        Voice::Crash,
        Voice::Ride,
        Voice::Cowbell,
        Voice::Shaker,
        Voice::BoomKick,
        Voice::BoomSnare,
        Voice::BoomClap,
        Voice::BoomTom,
        Voice::BoomConga,
        Voice::BoomRim,
        Voice::BoomClave,
        Voice::BoomHat,
        Voice::BoomOpenHat,
        Voice::BoomCymbal,
        Voice::BoomCowbell,
        Voice::BoomMaracas,
        Voice::PunchKick,
        Voice::PunchSnare,
        Voice::PunchClap,
        Voice::PunchTom,
        Voice::PunchRim,
        Voice::PunchHat,
        Voice::PunchOpenHat,
        Voice::PunchCrash,
        Voice::PunchRide,
        Voice::TickKick,
        Voice::TickSnare,
        Voice::TickTom,
        Voice::TickHat,
        Voice::TickOpenHat,
        Voice::TickCymbal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Voice::Kick => "kick",
            Voice::Rim => "rim",
            Voice::Snare => "snare",
            Voice::Clap => "clap",
            Voice::Tom => "tom",
            Voice::Hat => "hat",
            Voice::OpenHat => "open_hat",
            Voice::Crash => "crash",
            Voice::Ride => "ride",
            Voice::Cowbell => "cowbell",
            Voice::Shaker => "shaker",
            Voice::BoomKick => "boom_kick",
            Voice::BoomSnare => "boom_snare",
            Voice::BoomClap => "boom_clap",
            Voice::BoomTom => "boom_tom",
            Voice::BoomConga => "boom_conga",
            Voice::BoomRim => "boom_rim",
            Voice::BoomClave => "boom_clave",
            Voice::BoomHat => "boom_hat",
            Voice::BoomOpenHat => "boom_open_hat",
            Voice::BoomCymbal => "boom_cymbal",
            Voice::BoomCowbell => "boom_cowbell",
            Voice::BoomMaracas => "boom_maracas",
            Voice::PunchKick => "punch_kick",
            Voice::PunchSnare => "punch_snare",
            Voice::PunchClap => "punch_clap",
            Voice::PunchTom => "punch_tom",
            Voice::PunchRim => "punch_rim",
            Voice::PunchHat => "punch_hat",
            Voice::PunchOpenHat => "punch_open_hat",
            Voice::PunchCrash => "punch_crash",
            Voice::PunchRide => "punch_ride",
            Voice::TickKick => "tick_kick",
            Voice::TickSnare => "tick_snare",
            Voice::TickTom => "tick_tom",
            Voice::TickHat => "tick_hat",
            Voice::TickOpenHat => "tick_open_hat",
            Voice::TickCymbal => "tick_cymbal",
        }
    }

    /// What it is called where people read it.
    pub fn title(self) -> &'static str {
        match self {
            Voice::Kick => "Kick",
            Voice::Rim => "Rim",
            Voice::Snare => "Snare",
            Voice::Clap => "Clap",
            Voice::Tom => "Tom",
            Voice::Hat => "Closed hat",
            Voice::OpenHat => "Open hat",
            Voice::Crash => "Crash",
            Voice::Ride => "Ride",
            Voice::Cowbell => "Cowbell",
            Voice::Shaker => "Shaker",
            Voice::BoomKick => "Boom kick",
            Voice::BoomSnare => "Boom snare",
            Voice::BoomClap => "Boom clap",
            Voice::BoomTom => "Boom tom",
            Voice::BoomConga => "Boom conga",
            Voice::BoomRim => "Boom rim",
            Voice::BoomClave => "Boom clave",
            Voice::BoomHat => "Boom closed hat",
            Voice::BoomOpenHat => "Boom open hat",
            Voice::BoomCymbal => "Boom cymbal",
            Voice::BoomCowbell => "Boom cowbell",
            Voice::BoomMaracas => "Boom maracas",
            Voice::PunchKick => "Punch kick",
            Voice::PunchSnare => "Punch snare",
            Voice::PunchClap => "Punch clap",
            Voice::PunchTom => "Punch tom",
            Voice::PunchRim => "Punch rim",
            Voice::PunchHat => "Punch closed hat",
            Voice::PunchOpenHat => "Punch open hat",
            Voice::PunchCrash => "Punch crash",
            Voice::PunchRide => "Punch ride",
            Voice::TickKick => "Tick kick",
            Voice::TickSnare => "Tick snare",
            Voice::TickTom => "Tick tom",
            Voice::TickHat => "Tick closed hat",
            Voice::TickOpenHat => "Tick open hat",
            Voice::TickCymbal => "Tick cymbal",
        }
    }

    pub fn of(name: &str) -> Option<Voice> {
        Voice::ALL.into_iter().find(|v| v.name() == name)
    }

    /// What its tone and its character do, as a pad's rows name them.
    pub fn knobs(self) -> (&'static str, &'static str) {
        match self {
            Voice::Kick => ("Click", "Drive"),
            Voice::Tom => ("Tone", "Skin"),
            Voice::Snare => ("Tone", "Snares"),
            Voice::Clap => ("Tone", "Spread"),
            Voice::Hat | Voice::OpenHat | Voice::Crash | Voice::Ride | Voice::Shaker => ("Tone", "Metal"),
            Voice::Cowbell | Voice::Rim => ("Tone", "Body"),
            Voice::BoomKick => ("Click", "Bend"),
            Voice::BoomSnare => ("Tone", "Snappy"),
            Voice::BoomClap => ("Tone", "Spread"),
            Voice::BoomTom => ("Tone", "Skin"),
            Voice::BoomConga => ("Tone", "Skin"),
            Voice::BoomRim => ("Tone", "Body"),
            Voice::BoomClave => ("Tone", "Body"),
            Voice::BoomHat => ("Tone", "Metal"),
            Voice::BoomOpenHat => ("Tone", "Metal"),
            Voice::BoomCymbal => ("Tone", "Metal"),
            Voice::BoomCowbell => ("Tone", "Body"),
            Voice::BoomMaracas => ("Tone", "Metal"),
            Voice::PunchKick => ("Attack", "Sweep"),
            Voice::PunchSnare => ("Tone", "Snappy"),
            Voice::PunchClap => ("Tone", "Spread"),
            Voice::PunchTom => ("Tone", "Skin"),
            Voice::PunchRim => ("Tone", "Body"),
            Voice::PunchHat => ("Tone", "Metal"),
            Voice::PunchOpenHat => ("Tone", "Metal"),
            Voice::PunchCrash => ("Tone", "Metal"),
            Voice::PunchRide => ("Tone", "Metal"),
            Voice::TickKick => ("Click", "Sweep"),
            Voice::TickSnare => ("Tone", "Snappy"),
            Voice::TickTom => ("Tone", "Skin"),
            Voice::TickHat => ("Tone", "Metal"),
            Voice::TickOpenHat => ("Tone", "Metal"),
            Voice::TickCymbal => ("Tone", "Metal"),
        }
    }

    /// Its natural length at 100 % decay, seconds.
    fn decay(self) -> f64 {
        match self {
            Voice::Kick => 0.32,
            Voice::Rim => 0.012,
            Voice::Snare => 0.13,
            Voice::Clap => 0.16,
            Voice::Tom => 0.28,
            Voice::Hat => 0.045,
            Voice::OpenHat => 0.42,
            Voice::Crash => 1.6,
            Voice::Ride => 1.3,
            Voice::Cowbell => 0.16,
            Voice::Shaker => 0.07,
            Voice::BoomKick => 0.55,
            Voice::BoomSnare => 0.11,
            Voice::BoomClap => 0.18,
            Voice::BoomTom => 0.35,
            Voice::BoomConga => 0.17,
            Voice::BoomRim => 0.009,
            Voice::BoomClave => 0.028,
            Voice::BoomHat => 0.05,
            Voice::BoomOpenHat => 0.4,
            Voice::BoomCymbal => 1.3,
            Voice::BoomCowbell => 0.18,
            Voice::BoomMaracas => 0.03,
            Voice::PunchKick => 0.36,
            Voice::PunchSnare => 0.12,
            Voice::PunchClap => 0.22,
            Voice::PunchTom => 0.3,
            Voice::PunchRim => 0.011,
            Voice::PunchHat => 0.06,
            Voice::PunchOpenHat => 0.45,
            Voice::PunchCrash => 1.2,
            Voice::PunchRide => 1.1,
            Voice::TickKick => 0.16,
            Voice::TickSnare => 0.1,
            Voice::TickTom => 0.22,
            Voice::TickHat => 0.035,
            Voice::TickOpenHat => 0.22,
            Voice::TickCymbal => 0.9,
        }
    }
}

/// The kit a new Drum machine starts with: (key, name, voice, choke group), in pad order.
pub const MOODY_KIT: [(u8, &str, Voice, u8); 13] = [
    (36, "Kick", Voice::Kick, 0),
    (37, "Rim", Voice::Rim, 0),
    (38, "Snare", Voice::Snare, 0),
    (39, "Clap", Voice::Clap, 0),
    (45, "Low tom", Voice::Tom, 0),
    (47, "Mid tom", Voice::Tom, 0),
    (50, "High tom", Voice::Tom, 0),
    (42, "Closed hat", Voice::Hat, 1),
    (46, "Open hat", Voice::OpenHat, 1),
    (49, "Crash", Voice::Crash, 0),
    (51, "Ride", Voice::Ride, 0),
    (56, "Cowbell", Voice::Cowbell, 0),
    (70, "Shaker", Voice::Shaker, 0),
];

/// The keys of the pads that are empty in the Moody kit, in pad order (13 to 16).
pub const SPARE_KEYS: [u8; 3] = [40, 41, 43];

/// The kits a Drum machine can be given whole: the Moody kit, and those made after the
/// classic analog machines (`classic.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Moody,
    Boom,
    Punch,
    Tick,
}

/// A kit's pads: (key, name, voice, choke group), in pad order; the rest empty.
type KitPads = &'static [(u8, &'static str, Voice, u8)];

const BOOM_KIT: KitPads = &[
    (36, "Kick", Voice::BoomKick, 0),
    (37, "Rim", Voice::BoomRim, 0),
    (38, "Snare", Voice::BoomSnare, 0),
    (39, "Clap", Voice::BoomClap, 0),
    (45, "Low tom", Voice::BoomTom, 0),
    (47, "Mid tom", Voice::BoomTom, 0),
    (50, "High tom", Voice::BoomTom, 0),
    (42, "Closed hat", Voice::BoomHat, 1),
    (46, "Open hat", Voice::BoomOpenHat, 1),
    (49, "Cymbal", Voice::BoomCymbal, 0),
    (56, "Cowbell", Voice::BoomCowbell, 0),
    (75, "Clave", Voice::BoomClave, 0),
    (70, "Maracas", Voice::BoomMaracas, 0),
    (64, "Low conga", Voice::BoomConga, 0),
    (63, "Mid conga", Voice::BoomConga, 0),
    (62, "High conga", Voice::BoomConga, 0),
];

const PUNCH_KIT: KitPads = &[
    (36, "Kick", Voice::PunchKick, 0),
    (37, "Rim", Voice::PunchRim, 0),
    (38, "Snare", Voice::PunchSnare, 0),
    (39, "Clap", Voice::PunchClap, 0),
    (45, "Low tom", Voice::PunchTom, 0),
    (47, "Mid tom", Voice::PunchTom, 0),
    (50, "High tom", Voice::PunchTom, 0),
    (42, "Closed hat", Voice::PunchHat, 1),
    (46, "Open hat", Voice::PunchOpenHat, 1),
    (49, "Crash", Voice::PunchCrash, 0),
    (51, "Ride", Voice::PunchRide, 0),
];

const TICK_KIT: KitPads = &[
    (36, "Kick", Voice::TickKick, 0),
    (38, "Snare", Voice::TickSnare, 0),
    (45, "Low tom", Voice::TickTom, 0),
    (50, "High tom", Voice::TickTom, 0),
    (42, "Closed hat", Voice::TickHat, 1),
    (46, "Open hat", Voice::TickOpenHat, 1),
    (49, "Cymbal", Voice::TickCymbal, 0),
];

impl Kit {
    pub const ALL: [Kit; 4] = [Kit::Moody, Kit::Boom, Kit::Punch, Kit::Tick];

    pub fn name(self) -> &'static str {
        match self {
            Kit::Moody => "moody",
            Kit::Boom => "boom",
            Kit::Punch => "punch",
            Kit::Tick => "tick",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kit::Moody => "Moody kit",
            Kit::Boom => "Boom kit",
            Kit::Punch => "Punch kit",
            Kit::Tick => "Tick kit",
        }
    }

    /// What it sounds like, for whoever chooses one.
    pub fn about(self) -> &'static str {
        match self {
            Kit::Moody => "Moody's own: tight, clean, all-round",
            Kit::Boom => "After the deep analog machine of the early eighties: long booming kick, congas, clave",
            Kit::Punch => "After its harder successor: swept, driven kick, bright snappy snare",
            Kit::Tick => "After the small, bright analog box: short kick, crisp hats",
        }
    }

    pub fn of(name: &str) -> Option<Kit> {
        Kit::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Its pads: (key, name, voice, choke group), in pad order; the pads after them empty.
    pub fn pads(self) -> Vec<(u8, &'static str, Voice, u8)> {
        match self {
            Kit::Moody => MOODY_KIT.to_vec(),
            Kit::Boom => BOOM_KIT.to_vec(),
            Kit::Punch => PUNCH_KIT.to_vec(),
            Kit::Tick => TICK_KIT.to_vec(),
        }
    }

    /// The keys its empty pads get: the first of the drum keys (35 up) no pad has.
    pub fn spare_keys(self) -> Vec<u8> {
        if self == Kit::Moody {
            return SPARE_KEYS.to_vec();
        }
        let pads = self.pads();
        (35..=81).filter(|k| !pads.iter().any(|p| p.0 == *k)).take(PADS.saturating_sub(pads.len())).collect()
    }
}

impl Voice {
    /// The kit it belongs to.
    pub fn kit(self) -> Kit {
        match self.name().split_once('_').map(|(head, _)| head) {
            Some("boom") => Kit::Boom,
            Some("punch") => Kit::Punch,
            Some("tick") => Kit::Tick,
            _ => Kit::Moody,
        }
    }
}

/// What a pad plays.
#[derive(Clone, Debug, Default)]
pub enum Sound {
    #[default]
    None,
    Voice(Voice),
    /// One vector a channel (one or two), at its own rate.
    Sample {
        channels: Vec<Vec<f32>>,
        rate: f64,
    },
}

/// A pad as the document has it.
#[derive(Clone, Debug, Default)]
pub struct PadSpec {
    pub key: u8,
    pub sound: Sound,
    /// 0 for none.
    pub choke: u8,
    /// Played on a track of its own: its notes go out (`Fx::midi_out`) to the track that
    /// hears this one, and are not played here.
    pub out: bool,
}

/// The pads of the Moody kit, the others empty.
pub fn moody_kit() -> Vec<PadSpec> {
    let mut pads: Vec<PadSpec> =
        MOODY_KIT.iter().map(|&(key, _, voice, choke)| PadSpec { key, sound: Sound::Voice(voice), choke, out: false }).collect();
    pads.extend(SPARE_KEYS.iter().map(|&key| PadSpec { key, ..PadSpec::default() }));
    pads
}

/// The ratios of the six square waves a metal sound is made of (as the classic analog
/// cymbal circuits have them), at 1 for the lowest.
const METAL: [f64; 6] = [1.0, 1.483, 1.800, 2.546, 2.630, 3.897];

/// Seconds over which a hit that is cut (a choke, the pad hit again) fades out.
const CUT_SECS: f64 = 0.004;

/// One sound playing.
#[derive(Clone, Copy, Debug, Default)]
struct Hit {
    on: bool,
    /// Seconds since it started, and the sample it reads (a sample's).
    t: f64,
    pos: f64,
    step: f64,
    /// Where it ends (a sample's), frames of the sample.
    end: f64,
    phases: [f64; 6],
    noise: u32,
    filters: [Tpt; 2],
    /// Its level each side, and the fade of a cut one.
    gain: (f32, f32),
    fade: f32,
    fading: bool,
    /// What it plays, made when it started from the pad's values.
    hz: f64,
    decay: f64,
    tone: f64,
    character: f64,
    /// The level the window shows, the latest.
    level: f32,
}

struct Pad {
    spec: PadSpec,
    hits: [Hit; 2],
    next: usize,
    values: [f64; PER_PAD as usize],
}

pub struct DrumMachine {
    rate: f64,
    pads: Vec<Pad>,
    velocity: f64,
    level: f32,
    events: Vec<MidiEvent>,
    /// The notes of the pads played on tracks of their own, this block.
    sent: Vec<MidiEvent>,
    seed: u32,
    readout: Arc<Readout>,
}

impl Default for DrumMachine {
    fn default() -> Self {
        Self::new(moody_kit())
    }
}

impl DrumMachine {
    pub fn new(mut specs: Vec<PadSpec>) -> Self {
        specs.resize_with(PADS, PadSpec::default);
        let pads = specs
            .into_iter()
            .enumerate()
            .map(|(i, spec)| {
                let mut values = [0.0; PER_PAD as usize];
                for (k, v) in values.iter_mut().enumerate() {
                    *v = PARAMS[i * PER_PAD as usize + k].default;
                }
                Pad { spec, hits: [Hit::default(); 2], next: 0, values }
            })
            .collect();
        Self {
            rate: 48_000.0,
            pads,
            velocity: 0.7,
            level: db_to_gain(PARAMS[KIT_LEVEL as usize].default),
            events: Vec::with_capacity(crate::midi::MOST_EVENTS),
            sent: Vec::with_capacity(crate::midi::MOST_EVENTS),
            seed: 0x9e37_79b9,
            readout: Arc::new(Readout::new(PADS, 0)),
        }
    }

    fn hit(&mut self, pad: usize, velocity: u8) {
        let rate = self.rate;
        let sens = self.velocity;
        let gain = self.level * (1.0 - sens * (1.0 - velocity as f64 / 127.0)) as f32;
        let choke = self.pads[pad].spec.choke;
        if choke > 0 {
            for (i, other) in self.pads.iter_mut().enumerate() {
                if i != pad && other.spec.choke == choke {
                    other.hits.iter_mut().for_each(|h| h.fading = true);
                }
            }
        }
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let p = &mut self.pads[pad];
        let v = p.values;
        let pan = (v[PAN as usize] / 100.0).clamp(-1.0, 1.0);
        let angle = (pan + 1.0) * std::f64::consts::FRAC_PI_4;
        let level = gain * db_to_gain(v[LEVEL as usize]);
        let side =
            (level * (angle.cos() * std::f64::consts::SQRT_2) as f32, level * (angle.sin() * std::f64::consts::SQRT_2) as f32);
        let tune = 2f64.powf(v[TUNE as usize] / 12.0);
        let mut hit = Hit {
            on: true,
            gain: side,
            fade: 1.0,
            noise: self.seed | 1,
            decay: v[DECAY as usize] / 100.0,
            tone: v[TONE as usize] / 100.0,
            character: v[CHARACTER as usize] / 100.0,
            ..Hit::default()
        };
        let start = v[START as usize] / 1000.0;
        match &p.spec.sound {
            Sound::None => return,
            Sound::Voice(voice) => {
                hit.hz = tune
                    * match voice {
                        Voice::Kick => 50.0,
                        Voice::Tom => 110.0 * 2f64.powf((p.spec.key as f64 - 45.0) / 12.0 * 1.6),
                        Voice::Snare => 180.0,
                        Voice::Rim => 1700.0,
                        Voice::Cowbell => 540.0,
                        Voice::Clap => 1.0,
                        v if v.kit() != Kit::Moody => classic::hz(*v, p.spec.key),
                        _ => 330.0,
                    };
                hit.decay *= voice.decay();
                hit.t = start;
            }
            Sound::Sample { channels, rate: from } => {
                let len = channels.first().map_or(0, Vec::len) as f64;
                hit.step = tune * from / rate;
                hit.pos = start * from;
                // Decay shortens what plays of it; at 100 % or more the whole sample.
                hit.end = (hit.pos + (len - hit.pos).max(0.0) * hit.decay.min(1.0)).min(len - 1.0);
                if hit.pos >= hit.end {
                    return;
                }
            }
        }
        // A pad hit again lets the one before fade rather than cutting it.
        p.hits.iter_mut().filter(|h| h.on).for_each(|h| h.fading = true);
        let slot = p.hits.iter().position(|h| !h.on).unwrap_or(p.next);
        p.hits[slot] = hit;
        p.next = (slot + 1) % 2;
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let rate = self.rate;
        let dt = 1.0 / rate;
        let cut = (1.0 / (CUT_SECS * rate)) as f32;
        for pad in &mut self.pads {
            for h in pad.hits.iter_mut().filter(|h| h.on) {
                let mut peak = 0.0f32;
                for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                    if h.fading {
                        h.fade -= cut;
                        if h.fade <= 0.0 {
                            h.on = false;
                            break;
                        }
                    }
                    let (x, y) = match &pad.spec.sound {
                        Sound::Voice(v) => {
                            let x = voice(*v, h, rate);
                            h.t += dt;
                            (x, x)
                        }
                        Sound::Sample { channels, .. } => {
                            if h.pos >= h.end {
                                h.on = false;
                                break;
                            }
                            let i = h.pos as usize;
                            let f = (h.pos - i as f64) as f32;
                            let read = |c: &Vec<f32>| c[i] + (c[(i + 1).min(c.len() - 1)] - c[i]) * f;
                            let x = read(&channels[0]);
                            let y = channels.get(1).map_or(x, read);
                            // A short fade at its end, so that a shortened one does not click.
                            let left = ((h.end - h.pos) / (0.005 * rate / h.step.max(1e-6))).min(1.0) as f32;
                            h.pos += h.step;
                            let (x, y) = sample_tone(h, x, y, rate);
                            (x * left, y * left)
                        }
                        Sound::None => (0.0, 0.0),
                    };
                    let (x, y) = (x * h.fade * h.gain.0, y * h.fade * h.gain.1);
                    peak = peak.max(x.abs().max(y.abs()));
                    *a += x;
                    *b += y;
                }
                h.level = peak;
                if matches!(pad.spec.sound, Sound::Voice(_)) && h.t > h.decay * 10.0 + 0.05 {
                    h.on = false;
                }
            }
        }
        for (i, pad) in self.pads.iter().enumerate() {
            let level = pad.hits.iter().filter(|h| h.on).map(|h| h.level).fold(0.0, f32::max);
            self.readout.set(i, level);
        }
    }
}

/// A sample's tone: as recorded at 50 %; below, a low pass closing to 200 Hz; above, a
/// high pass opening to 400 Hz that thins it.
fn sample_tone(h: &mut Hit, x: f32, y: f32, rate: f64) -> (f32, f32) {
    let off = h.tone - 0.5;
    if off.abs() < 0.01 {
        return (x, y);
    }
    let low = off < 0.0;
    let hz = if low { 200.0 * 100f64.powf(h.tone * 2.0) } else { 20.0 * 20f64.powf(off * 2.0) };
    let (lx, _, hx) = h.filters[0].tick(x, hz, 1.2, rate);
    let (ly, _, hy) = h.filters[1].tick(y, hz, 1.2, rate);
    if low { (lx, ly) } else { (hx, hy) }
}

fn white(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Six square waves at metal's ratios from `hz`, summed, one sample.
fn metal(h: &mut Hit, hz: f64, rate: f64) -> f32 {
    let mut sum = 0.0;
    for (phase, ratio) in h.phases.iter_mut().zip(METAL) {
        *phase = (*phase + hz * ratio / rate).fract();
        sum += if *phase < 0.5 { 1.0 } else { -1.0 };
    }
    sum / 6.0
}

/// One sample of a sound Moody makes, each about as loud as a kit's own would be beside
/// the kick.
fn voice(v: Voice, h: &mut Hit, rate: f64) -> f32 {
    let gain = match v {
        Voice::Kick => 1.0,
        Voice::Tom => 0.8,
        Voice::Snare | Voice::Clap => 0.75,
        Voice::Rim => 0.6,
        Voice::Cowbell => 0.3,
        Voice::Hat => 0.55,
        Voice::Shaker => 0.35,
        Voice::OpenHat | Voice::Crash | Voice::Ride => 0.5,
        Voice::BoomKick => 1.0,
        Voice::BoomSnare => 0.8,
        Voice::BoomClap => 0.75,
        Voice::BoomTom => 0.8,
        Voice::BoomConga => 0.7,
        Voice::BoomRim => 0.55,
        Voice::BoomClave => 0.5,
        Voice::BoomHat => 0.5,
        Voice::BoomOpenHat => 0.45,
        Voice::BoomCymbal => 0.45,
        Voice::BoomCowbell => 0.3,
        Voice::BoomMaracas => 0.35,
        Voice::PunchKick => 1.0,
        Voice::PunchSnare => 0.75,
        Voice::PunchClap => 0.75,
        Voice::PunchTom => 0.8,
        Voice::PunchRim => 0.55,
        Voice::PunchHat => 0.45,
        Voice::PunchOpenHat => 0.42,
        Voice::PunchCrash => 0.42,
        Voice::PunchRide => 0.4,
        Voice::TickKick => 1.0,
        Voice::TickSnare => 0.9,
        Voice::TickTom => 0.8,
        Voice::TickHat => 0.45,
        Voice::TickOpenHat => 0.42,
        Voice::TickCymbal => 0.42,
    };
    if v.kit() != Kit::Moody {
        return gain * classic::sound(v, h, rate);
    }
    gain * sound(v, h, rate)
}

fn sound(v: Voice, h: &mut Hit, rate: f64) -> f32 {
    let t = h.t;
    let dec = h.decay.max(1e-4);
    let env = (-t / dec).exp();
    let (tone, ch) = (h.tone, h.character);
    match v {
        Voice::Kick | Voice::Tom => {
            let (sweep, fall) = if v == Voice::Kick { (3.0, 0.035) } else { (0.45, 0.05) };
            let hz = h.hz * (1.0 + sweep * (-t / fall).exp());
            h.phases[0] = (h.phases[0] + hz / rate).fract();
            let body = (h.phases[0] * TAU).sin() as f32 * env as f32;
            let noise = white(&mut h.noise);
            if v == Voice::Kick {
                // Click: a burst of bright noise at the start; drive: soft clipping.
                let (_, _, high) = h.filters[0].tick(noise, 2500.0, 1.0, rate);
                let click = high * (-t / 0.004).exp() as f32 * tone as f32 * 0.8;
                let drive = 1.0 + 5.0 * ch as f32;
                0.9 * ((body + click) * drive).tanh() / drive.tanh()
            } else {
                let (low, ..) = h.filters[0].tick(noise, 1500.0 + 4000.0 * tone, 1.0, rate);
                0.85 * (body + low * (-t / (dec * 0.3)).exp() as f32 * ch as f32 * 0.6)
            }
        }
        Voice::Snare => {
            h.phases[0] = (h.phases[0] + h.hz / rate).fract();
            h.phases[1] = (h.phases[1] + h.hz * 1.83 / rate).fract();
            let body = ((h.phases[0] * TAU).sin() + 0.5 * (h.phases[1] * TAU).sin()) as f32 * (-t / (dec * 0.6)).exp() as f32;
            let noise = white(&mut h.noise);
            let (_, _, high) = h.filters[0].tick(noise, 900.0, 0.9, rate);
            let (low, ..) = h.filters[1].tick(high, 2000.0 * 6f64.powf(tone), 0.8, rate);
            let snares = low * (-t / (dec * 1.3)).exp() as f32;
            0.75 * ((1.0 - ch as f32) * body * 0.8 + ch as f32 * snares * 1.6 + 0.25 * body)
        }
        Voice::Clap => {
            let gap = 0.004 + 0.012 * ch;
            let mut e = 0.0;
            for k in 0..3 {
                let at = t - k as f64 * gap;
                if at >= 0.0 {
                    e += (-at / 0.005).exp();
                }
            }
            let last = t - 3.0 * gap;
            if last >= 0.0 {
                e += (-last / dec).exp();
            }
            let noise = white(&mut h.noise);
            let (_, band, _) = h.filters[0].tick(noise, 1100.0 * 2f64.powf(tone * 2.0 - 1.0), 0.6, rate);
            band * e.min(1.2) as f32 * 1.6
        }
        Voice::Rim => {
            h.phases[0] = (h.phases[0] + h.hz / rate).fract();
            let tick = (h.phases[0] * TAU).sin() as f32;
            let noise = white(&mut h.noise);
            let (_, _, high) = h.filters[0].tick(noise, 3000.0 + 4000.0 * tone, 1.0, rate);
            (tick * (0.4 + 0.6 * ch as f32) + high * 0.5) * env as f32 * 0.8
        }
        Voice::Cowbell => {
            h.phases[0] = (h.phases[0] + h.hz / rate).fract();
            h.phases[1] = (h.phases[1] + h.hz * 1.48 / rate).fract();
            let sq = |p: f64| if p < 0.5 { 1.0 } else { -1.0 };
            let x = (sq(h.phases[0]) + sq(h.phases[1])) as f32 * 0.5;
            let (_, band, _) = h.filters[0].tick(x, h.hz * 1.48 * 2f64.powf(tone - 0.5), 0.5, rate);
            let e = 0.6 * (-t / (dec * 0.3)).exp() + 0.4 * (-t / dec).exp();
            band * e as f32 * (1.0 + ch as f32) * 0.9
        }
        Voice::Hat | Voice::OpenHat | Voice::Crash | Voice::Ride | Voice::Shaker => {
            let m = metal(h, h.hz * if v == Voice::Ride { 1.4 } else { 1.0 }, rate);
            let noise = white(&mut h.noise);
            let mix = if v == Voice::Shaker { 0.1 * ch } else { ch };
            let x = mix as f32 * m + (1.0 - mix as f32) * noise;
            let centre = match v {
                Voice::Crash => 5000.0,
                Voice::Ride => 4200.0,
                Voice::Shaker => 7000.0,
                _ => 7500.0,
            } * 2f64.powf(tone - 0.5);
            let (_, band, _) = h.filters[0].tick(x, centre * 1.3, 0.9, rate);
            let (_, _, high) = h.filters[1].tick(band, centre, 1.2, rate);
            let attack = if v == Voice::Shaker { (t / 0.012).min(1.0) } else { 1.0 };
            high * (env * attack) as f32 * 2.2
        }
        _ => 0.0,
    }
}

/// What a pad's picture shows: the peaks of one hit at full velocity with the pad's values
/// (`values`, as `PARAMS` has them, `PER_PAD` of them), `points` of them over `secs`, the
/// loudest at 1. The tail under −50 dB of the loudest is left out. Empty for an empty pad.
pub struct Outline {
    pub peaks: Vec<f32>,
    pub secs: f64,
}

/// The outline of one hit of `sound` played with `values`; made offline, a few
/// milliseconds a pad, for the window.
pub fn outline(sound: Sound, values: &[f64], points: usize) -> Outline {
    const RATE: f64 = 24_000.0;
    const LONGEST: f64 = 4.0;
    const BLOCK: usize = 64;
    let mut fx = DrumMachine::new(vec![PadSpec { key: 60, sound, ..PadSpec::default() }]);
    fx.prepare(RATE, BLOCK);
    fx.set_param(VELOCITY, 0.0);
    fx.set_param(KIT_LEVEL, 0.0);
    for (k, v) in values.iter().take(PER_PAD as usize).enumerate() {
        fx.set_param(param(0, k as u32), *v);
    }
    // The picture is of the sound, wherever it is panned.
    fx.set_param(param(0, PAN), 0.0);
    fx.hit(0, 127);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut blocks = Vec::new();
    while blocks.len() < (LONGEST * RATE) as usize / BLOCK && fx.pads[0].hits.iter().any(|h| h.on) {
        l.fill(0.0);
        r.fill(0.0);
        fx.render(&mut l, &mut r);
        blocks.push(l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs())));
    }
    let loudest = blocks.iter().copied().fold(0.0f32, f32::max);
    if loudest <= 1e-6 {
        return Outline { peaks: Vec::new(), secs: 0.0 };
    }
    let heard = blocks.iter().rposition(|b| *b > loudest * 0.003).map_or(1, |i| i + 1);
    let peaks = (0..points)
        .map(|p| {
            let (from, to) = (p * heard / points, ((p + 1) * heard / points).max(p * heard / points + 1).min(heard));
            blocks[from.min(heard - 1)..to.max(from.min(heard - 1) + 1)].iter().copied().fold(0.0f32, f32::max) / loudest
        })
        .collect();
    Outline { peaks, secs: (heard * BLOCK) as f64 / RATE }
}

impl Fx for DrumMachine {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        // What comes in is not heard: an instrument makes the sound.
        l.fill(0.0);
        r.fill(0.0);
        let mut at = 0usize;
        let mut events = std::mem::take(&mut self.events);
        self.sent.clear();
        for ev in events.iter().filter(|e| (e.frame as usize) < n.max(1)) {
            let frame = (ev.frame as usize).min(n);
            if frame > at {
                self.render(&mut l[at..frame], &mut r[at..frame]);
                at = frame;
            }
            // A pad on a track of its own: its notes, on and off, go there.
            let pad = self.pads.iter().find(|p| p.spec.key == ev.bytes[1]);
            if (ev.is_note_on() || ev.is_note_off()) && pad.is_some_and(|p| p.spec.out) {
                if self.sent.len() < crate::midi::MOST_EVENTS {
                    self.sent.push(*ev);
                }
                continue;
            }
            if ev.is_note_on() {
                let key = ev.bytes[1];
                if let Some(pad) = self.pads.iter().position(|p| p.spec.key == key) {
                    self.hit(pad, ev.bytes[2]);
                }
            }
        }
        if at < n {
            self.render(&mut l[at..], &mut r[at..]);
        }
        events.clear();
        self.events = events;
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x = flush(*x);
        }
    }

    fn tail(&self) -> f64 {
        4.0
    }

    fn reset(&mut self) {
        for pad in &mut self.pads {
            pad.hits = [Hit::default(); 2];
        }
        self.events.clear();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            VELOCITY => self.velocity = (value / 100.0).clamp(0.0, 1.0),
            KIT_LEVEL => self.level = db_to_gain(value),
            id if (id as usize) < PADS * PER_PAD as usize => {
                let (pad, k) = ((id / PER_PAD) as usize, (id % PER_PAD) as usize);
                self.pads[pad].values[k] = value;
            }
            _ => {}
        }
    }

    fn takes_notes(&self) -> bool {
        true
    }

    fn notes(&mut self, events: &[MidiEvent], from: u32) {
        self.events.clear();
        for ev in events.iter().filter(|e| e.frame >= from) {
            if self.events.len() < crate::midi::MOST_EVENTS {
                self.events.push(MidiEvent { frame: ev.frame - from, bytes: ev.bytes });
            }
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }

    fn midi_out(&self) -> &[MidiEvent] {
        &self.sent
    }
}
