//! Level meters on the track headers: what the engine reports as peaks each frame, given
//! the ballistics of a meter (it jumps up, falls slowly, holds its highest level for a
//! while and lights a mark for a sample at full scale). The engine knows nothing of this;
//! it only hands over the peak since it was last asked.

/// The level of an empty meter, in dB; the scale runs from here to 0.
pub(crate) const FLOOR: f32 = -60.0;
/// From this level up a bar is drawn in the hot colour.
pub(crate) const HOT: f32 = -6.0;
/// How fast a bar falls, in dB per second.
const FALL: f32 = 20.0;
/// How long the peak-hold line stays at the highest level before it falls, and the clip
/// mark stays lit, in seconds.
const HOLD: f64 = 1.5;
const CLIP: f64 = 2.0;
/// A peak this close to full scale counts as a sample at 0 dBFS, whatever rounding the
/// signal went through.
const FULL: f32 = 1.0 - 1e-4;

/// What a track's meter shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterReading {
    /// The bar of each channel, in dB from -60 (empty) to 0. A mono meter has one bar,
    /// and gives it twice.
    pub db: [f32; 2],
    /// The peak-hold line of each channel.
    pub hold: [f32; 2],
    /// Whether the clip mark is lit.
    pub clip: bool,
    /// Whether it is the level of the input (the track is armed) and not of the output.
    pub input: bool,
    /// How many bars are drawn: 1 for a mono input, else 2.
    pub channels: usize,
}

impl MeterReading {
    /// Whether anything is showing: a bar, a hold line or the clip mark.
    pub fn lit(&self) -> bool {
        self.db.iter().chain(&self.hold).any(|db| *db > FLOOR) || self.clip
    }
}

/// The ballistics of one track's meter, in the window's time.
pub(crate) struct Meter {
    reading: MeterReading,
    /// When each hold line was last raised, and until when the clip mark is lit.
    raised: [f64; 2],
    clip_until: f64,
    at: f64,
}

/// A linear peak as dB, from -60 up.
pub(crate) fn to_db(peak: f32) -> f32 {
    (20.0 * peak.max(1e-6).log10()).max(FLOOR)
}

impl Meter {
    pub fn new(input: bool, channels: usize, now: f64) -> Self {
        let reading = MeterReading { db: [FLOOR; 2], hold: [FLOOR; 2], clip: false, input, channels };
        Self { reading, raised: [now; 2], clip_until: 0.0, at: now }
    }

    pub fn reading(&self, now: f64) -> MeterReading {
        MeterReading { clip: self.clip_until > now, ..self.reading }
    }

    /// Whether this meter is for the same thing as `input` and `channels` say.
    pub fn is(&self, input: bool, channels: usize) -> bool {
        self.reading.input == input && self.reading.channels == channels
    }

    /// Takes in the peaks (linear) since the last call, at window time `now`.
    pub fn feed(&mut self, peaks: [f32; 2], now: f64) {
        let fall = FALL * (now - self.at).clamp(0.0, 1.0) as f32;
        self.at = now;
        for (n, peak) in peaks.into_iter().enumerate() {
            let db = to_db(peak);
            let r = &mut self.reading;
            r.db[n] = db.max(r.db[n] - fall);
            if db >= r.hold[n] {
                r.hold[n] = db;
                self.raised[n] = now;
            } else if now - self.raised[n] > HOLD {
                r.hold[n] = (r.hold[n] - fall).max(r.db[n]);
            }
            if peak >= FULL {
                self.clip_until = now + CLIP;
            }
        }
    }

    /// Whether there is anything to redraw as time goes on.
    pub fn lit(&self, now: f64) -> bool {
        self.reading(now).lit()
    }
}
