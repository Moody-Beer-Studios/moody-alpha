//! The pitch of a file over time and the level of each of its frames, found once with
//! Moody's own detector (D-15) and cached beside the file's other analysis by its content
//! hash: finding it takes about 20 ms a second of sound, which is worth doing only once.

use crate::cache::CacheFiles;
use crate::onsets::mix;
use moody_dsp::pitch::{Settings, Track, detect_reporting};
use std::io;
use std::path::Path;

/// The version is in the magic: a cache of another detector does not match it, counts as
/// not cached, and is made again.
const MAGIC: &[u8; 8] = b"MDPITCH1";
/// The level of a frame of digital silence, dB: under anything a file holds.
const SILENT_DB: f32 = -200.0;
/// A frame's level is measured over this long around it, seconds: a period of the lowest
/// pitch looked for (50 Hz), so that it does not swing with where a frame falls in a period.
const LEVEL_SPAN: f64 = 0.02;

#[derive(Clone, Debug, PartialEq)]
pub struct Pitch {
    pub track: Track,
    /// The level of each frame of the track, dB (RMS of the mono mix over the 20 ms around it).
    pub level_db: Vec<f32>,
}

impl Pitch {
    /// The pitch of a file's channels (mixed to mono), with the default settings.
    pub fn of(rate: u32, channels: &[impl AsRef<[f32]>], report: &mut dyn FnMut(f64)) -> Self {
        let mono = mix(channels);
        let settings = Settings::default();
        if rate == 0 || mono.is_empty() {
            report(1.0);
            return Self { track: Track::new(rate as f64, 1, Vec::new(), Vec::new()), level_db: Vec::new() };
        }
        let track = detect_reporting(&mono, rate as f64, &settings, report);
        let hop = track.hop();
        let half = ((LEVEL_SPAN * rate as f64 / 2.0).round() as usize).max(hop.div_ceil(2));
        let mut sums = Vec::with_capacity(mono.len() + 1);
        sums.push(0.0f64);
        for s in &mono {
            sums.push(sums.last().unwrap() + (*s as f64).powi(2));
        }
        let level_db = (0..track.len())
            .map(|i| {
                let (a, b) = ((i * hop).saturating_sub(half), (i * hop + half).min(mono.len()));
                let square = if b > a { (sums[b] - sums[a]) / (b - a) as f64 } else { 0.0 };
                // A sum of squares less what came before can be off by a rounding under zero.
                if square > 1e-20 { (10.0 * square.log10()) as f32 } else { SILENT_DB }
            })
            .collect();
        Self { track, level_db }
    }

    /// Where frame `i` is, seconds.
    pub fn time(&self, i: usize) -> f64 {
        self.track.time(i)
    }

    /// Seconds between frames.
    pub fn hop_secs(&self) -> f64 {
        self.track.hop() as f64 / self.track.rate()
    }

    fn to_bytes(&self) -> Vec<u8> {
        let n = self.track.len();
        let mut bytes = Vec::with_capacity(32 + n * 12);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.track.rate().to_le_bytes());
        bytes.extend_from_slice(&(self.track.hop() as u64).to_le_bytes());
        bytes.extend_from_slice(&(n as u64).to_le_bytes());
        for i in 0..n {
            bytes.extend_from_slice(&(self.track.hz(i).unwrap_or(0.0) as f32).to_le_bytes());
            bytes.extend_from_slice(&self.track.confidence(i).to_le_bytes());
            bytes.extend_from_slice(&self.level_db.get(i).copied().unwrap_or(SILENT_DB).to_le_bytes());
        }
        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(MAGIC)?;
        let mut take = |n: usize| -> Option<&[u8]> {
            let (head, tail) = rest.split_at_checked(n)?;
            rest = tail;
            Some(head)
        };
        let rate = f64::from_le_bytes(take(8)?.try_into().ok()?);
        let hop = usize::try_from(u64::from_le_bytes(take(8)?.try_into().ok()?)).ok()?;
        let count = usize::try_from(u64::from_le_bytes(take(8)?.try_into().ok()?)).ok()?;
        let capacity = count.min(1 << 24);
        let (mut hz, mut confidence, mut level_db) =
            (Vec::with_capacity(capacity), Vec::with_capacity(capacity), Vec::with_capacity(capacity));
        for _ in 0..count {
            hz.push(f32::from_le_bytes(take(4)?.try_into().ok()?));
            confidence.push(f32::from_le_bytes(take(4)?.try_into().ok()?));
            level_db.push(f32::from_le_bytes(take(4)?.try_into().ok()?));
        }
        (rest.is_empty() && hop > 0).then(|| Self { track: Track::new(rate, hop, hz, confidence), level_db })
    }
}

#[derive(Clone, Debug)]
pub struct PitchCache {
    files: CacheFiles,
}

impl PitchCache {
    /// A cache inside `cache_dir`, beside the other analysis; nothing is created until
    /// something is stored.
    pub fn new(cache_dir: &Path) -> Self {
        Self { files: CacheFiles::new(cache_dir.join("analysis"), "pitch") }
    }

    /// The cached pitch of the file with this content hash; anything unreadable counts as
    /// not cached.
    pub fn load(&self, hash: &str) -> Option<Pitch> {
        Pitch::from_bytes(&self.files.read(hash)?)
    }

    pub fn store(&self, hash: &str, pitch: &Pitch) -> io::Result<()> {
        self.files.write(hash, || pitch.to_bytes())
    }

    /// From the cache when it has it (and its rate matches); returns whether it came from
    /// there. A cache that cannot be written is not an error.
    pub fn get(&self, hash: &str, rate: u32, channels: &[impl AsRef<[f32]>], report: &mut dyn FnMut(f64)) -> (Pitch, bool) {
        if let Some(pitch) = self.load(hash).filter(|p| p.track.rate() == rate as f64) {
            report(1.0);
            return (pitch, true);
        }
        let pitch = Pitch::of(rate, channels, report);
        let _ = self.store(hash, &pitch);
        (pitch, false)
    }
}
