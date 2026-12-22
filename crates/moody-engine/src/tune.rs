//! Tuned items (16a): the plan of grains an item with pitch edits plays its source through
//! (TD-PSOLA, `moody_dsp::pitch::psola`), made when the plan is compiled from what is sung
//! in the source (`Media::sung`) and the item's edits, and kept between compiles.
//!
//! The plan covers the whole source and reads it in the source's own frames, so it is played
//! wherever the item reads its source: straight, reversed, through a resampler, at a
//! varispeed or through the stretcher's grains (`warp`), each read of the source becoming a
//! read of the shifted sound (`Taps::read`). Playing is stateless and allocates nothing, as
//! the stretcher's does. Where the curve is 0 the shifted sound is the source to the bit, so
//! an item whose notes are all as sung, or whose source's pitch is not found yet, plays as
//! it did.

use crate::media::{Audio, Media};
use moody_analysis::{Sung, curve, formant_curve};
use moody_dsp::pitch::{Grains, Input, Psola, Shifter, Taps, Voiced};
use moody_dsp::resample::{Kernel, Quality};
use moody_model::{Item, SourceId};
use std::collections::HashMap;
use std::sync::Arc;

/// The quality of the shifter's reads between a source's samples, in playback and renders
/// alike, so that a tuned item renders what playback plays to the bit (as `STRETCHER` is
/// one setting). Sixteen zero crossings each side: a grain's read is of the voice itself,
/// which has little near the top of the band, and there are a few grains to every frame.
pub(crate) const READS: Quality = Quality::Realtime;

/// How a tuned item is played: its grains over the whole source, and the kernel that reads
/// between the source's samples where no resampler does.
pub(crate) struct Tune {
    pub grains: Grains,
    pub kernel: Arc<Kernel>,
    /// What it was made from, as numbers: part of the key of a stretch planned over it.
    pub key: Vec<u64>,
}

impl Tune {
    /// The shifted sound at frame `q` of `data` (a channel of the source), through `resample`
    /// when the source is at another rate than the engine: whole frames are read as they are,
    /// others with the tune's own kernel.
    #[inline]
    pub fn read(&self, taps: &Taps, q: f64, data: &[f32], resample: Option<&Kernel>) -> f32 {
        taps.read(q, |at| match resample {
            Some(k) => k.sample(data, at),
            None if at.fract() == 0.0 => direct(data, at),
            None => self.kernel.sample(data, at),
        })
    }
}

fn direct(data: &[f32], at: f64) -> f32 {
    if at >= 0.0 && (at as usize) < data.len() { data[at as usize] } else { 0.0 }
}

/// What is known of a source for tuning it: the audio and what is sung in it that the
/// marks were found from (held, so that neither is dropped and its address taken again
/// while the entry stands), the marks, and a number of its own.
struct Marks {
    audio: Arc<Audio>,
    sung: Arc<Sung>,
    voiced: Arc<Vec<Voiced>>,
    serial: u64,
}

/// Plans kept between compiles: a source's marks take a while to find, and a plan depends
/// only on them, the notes and the item's edits.
#[derive(Default)]
pub(crate) struct TuneCache {
    marks: HashMap<SourceId, Marks>,
    plans: HashMap<Vec<u64>, Option<Arc<Tune>>>,
    kernels: HashMap<u32, Arc<Kernel>>,
    serials: u64,
}

/// How `item` (with `audio`) is tuned; none when it has no pitch edits, the source's pitch
/// is not found yet, or the edits move neither the pitch nor the formants.
pub(crate) fn plan(cache: &mut TuneCache, media: &Media, item: &Item, audio: &Arc<Audio>) -> Option<Arc<Tune>> {
    if item.pitch.is_empty() {
        return None;
    }
    let source = item.source()?;
    let sung = media.sung(source)?;
    if sung.pitch.track.rate() != audio.rate as f64 || audio.channels.is_empty() {
        return None;
    }
    let fresh = |m: &Marks| Arc::ptr_eq(&m.audio, audio) && Arc::ptr_eq(&m.sung, sung);
    if !cache.marks.get(&source).is_some_and(fresh) {
        cache.serials += 1;
        let voiced = Arc::new(sung.marks(&audio.channels));
        let marks = Marks { audio: audio.clone(), sung: sung.clone(), voiced, serial: cache.serials };
        cache.marks.insert(source, marks);
    }
    let marks = &cache.marks[&source];
    let mut key = vec![marks.serial, item.pitch.notes.len() as u64];
    for e in &item.pitch.notes {
        let v = &e.values;
        let len = |l: Option<f64>| l.unwrap_or(-1.0);
        let numbers = [
            e.at,
            v.shift,
            v.centre,
            v.vibrato,
            v.drift,
            v.into.amount,
            len(v.into.len),
            v.out.amount,
            len(v.out.len),
            v.formant,
        ];
        key.extend(numbers.map(f64::to_bits));
    }
    // The cuts change which notes the values land on.
    for cuts in [&item.pitch.cuts, &item.pitch.joins] {
        key.push(cuts.len() as u64);
        key.extend(cuts.iter().map(|c| c.to_bits()));
    }
    if let Some(tune) = cache.plans.get(&key) {
        return tune.clone();
    }
    let shift = curve(sung, &item.pitch);
    let formant = formant_curve(sung, &item.pitch);
    let tune = !(shift.is_flat() && formant.is_flat());
    let tune = tune.then(|| {
        let rate = audio.rate;
        let kernel = cache.kernels.entry(rate).or_insert_with(|| Arc::new(Kernel::new(rate as f64, rate as f64, READS)));
        let at = |secs: f64| shift.at(secs);
        let formant_at = |secs: f64| formant.at(secs);
        let formant = (!formant.is_flat()).then_some(&formant_at as &dyn Fn(f64) -> f64);
        let input = Input { track: &sung.pitch.track, voiced: &marks.voiced, len: audio.frames(), curve: &at, formant };
        Arc::new(Tune { grains: Psola.plan(&input), kernel: kernel.clone(), key: key.clone() })
    });
    if cache.plans.len() > 256 {
        cache.plans.clear();
    }
    cache.plans.insert(key, tune.clone());
    tune
}

/// The shifted sound of each channel of `audio` through `tune` over source frames `from..to`,
/// as it is played: what a stretch that makes sound of its own (`Vocoder`) is made from.
pub(crate) fn shifted(tune: &Tune, audio: &Audio, from: usize, to: usize) -> Vec<Vec<f32>> {
    let channel = |data: &[f32]| {
        let mut hint = 0;
        let read = |n: usize| tune.read(&tune.grains.taps(n as f64, &mut hint), n as f64, data, None);
        (from..to.max(from)).map(read).collect()
    };
    audio.channels.iter().map(|c| channel(c)).collect()
}

/// The shifted sound of `audio` through `tune`, its channels summed, over source frames
/// `from..to`: what the stretcher lines its grains up on when the item is warped too. Read
/// between samples on a line: it only guides, and is not heard.
pub(crate) fn guide(tune: &Tune, audio: &Audio, from: usize, to: usize) -> Vec<f32> {
    let sum = |q: f64| {
        let (i, f) = (q.floor(), (q - q.floor()) as f32);
        audio.channels.iter().map(|c| direct(c, i) + if f == 0.0 { 0.0 } else { f * (direct(c, i + 1.0) - direct(c, i)) }).sum()
    };
    let mut hint = 0;
    (from..to.max(from)).map(|n| tune.grains.taps(n as f64, &mut hint).read(n as f64, sum)).collect()
}
