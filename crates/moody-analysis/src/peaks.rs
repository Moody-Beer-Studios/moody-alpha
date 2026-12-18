//! Waveform overviews: a min/max pyramid per channel of a source, so a screen column
//! costs a few lookups at any zoom.

/// Peaks per second at level 0.
const BASE_RATE: f64 = 1000.0;

type Level = Vec<(f32, f32)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Peaks {
    /// Per channel, the levels: level n has BASE_RATE / 2^n peaks per second, each (min, max)
    /// of that channel. Kept per channel so that a stereo item can be drawn as two bands;
    /// the merged range over all channels is folded from them when asked for.
    mips: Vec<Vec<Level>>,
}

impl Peaks {
    /// Builds the overview of an audio file given as one vector of samples per channel.
    pub fn build(rate: u32, channels: &[impl AsRef<[f32]>]) -> Self {
        let frames = channels.first().map_or(0, |c| c.as_ref().len());
        let per_peak = rate as f64 / BASE_RATE;
        let count = (frames as f64 / per_peak).ceil() as usize;
        let mut channels: Vec<&[f32]> = channels.iter().map(AsRef::as_ref).collect();
        if channels.is_empty() {
            channels.push(&[]);
        }
        let bases = channels
            .iter()
            .map(|channel| {
                (0..count)
                    .map(|i| {
                        let a = (i as f64 * per_peak) as usize;
                        let b = (((i + 1) as f64 * per_peak) as usize).clamp(a + 1, frames.max(a + 1));
                        extent(channel, a, b.min(frames))
                    })
                    .collect()
            })
            .collect();
        Self::from_bases(bases)
    }

    /// How many channels the source has (at least one).
    pub fn channel_count(&self) -> usize {
        self.mips.len()
    }

    /// The finest level of every channel, which is what the cache stores.
    pub(crate) fn bases(&self) -> impl Iterator<Item = &[(f32, f32)]> {
        self.mips.iter().map(|levels| levels[0].as_slice())
    }

    pub(crate) fn from_bases(bases: Vec<Level>) -> Self {
        let mips = bases
            .into_iter()
            .map(|base| {
                let mut levels = vec![base];
                while levels.last().is_some_and(|m| m.len() > 8) {
                    let prev = &levels[levels.len() - 1];
                    let next = prev
                        .chunks(2)
                        .map(|c| c.iter().fold((0.0f32, 0.0f32), |(lo, hi), p| (lo.min(p.0), hi.max(p.1))))
                        .collect();
                    levels.push(next);
                }
                levels
            })
            .collect();
        Self { mips }
    }

    /// The lowest and highest sample value of the source over all channels between two
    /// times. Spans shorter than a peak are read from the samples themselves, so zooming in
    /// shows the real wave. `rate` and `channels` are the file the peaks were built from.
    pub fn range(&self, rate: u32, channels: &[impl AsRef<[f32]>], t0: f64, t1: f64) -> (f32, f32) {
        (0..self.mips.len()).fold((0.0, 0.0), |(lo, hi), c| {
            let (l, h) = self.range_channel(c, rate, channels, t0, t1);
            (lo.min(l), hi.max(h))
        })
    }

    /// As `range`, for one channel only.
    pub fn range_channel(&self, channel: usize, rate: u32, channels: &[impl AsRef<[f32]>], t0: f64, t1: f64) -> (f32, f32) {
        let t0 = t0.max(0.0);
        let Some(samples) = channels.get(channel).map(AsRef::as_ref) else { return (0.0, 0.0) };
        if rate == 0 || t0 >= samples.len() as f64 / rate as f64 {
            return (0.0, 0.0);
        }
        let span = (t1 - t0).max(1e-9);
        if span * BASE_RATE < 1.0 {
            let a = (t0 * rate as f64) as usize;
            let b = ((t1 * rate as f64).ceil() as usize).max(a + 1);
            return extent(samples, a, b);
        }
        let levels = &self.mips[channel.min(self.mips.len() - 1)];
        let level = ((span * BASE_RATE).log2().floor() as usize).min(levels.len() - 1);
        let rate = BASE_RATE / (1u64 << level) as f64;
        let peaks = &levels[level];
        if peaks.is_empty() {
            return (0.0, 0.0);
        }
        let i0 = ((t0 * rate) as usize).min(peaks.len() - 1);
        let i1 = ((t1 * rate) as usize).min(peaks.len() - 1).max(i0);
        peaks[i0..=i1].iter().fold((0.0, 0.0), |(lo, hi), p| (lo.min(p.0), hi.max(p.1)))
    }
}

/// Min and max of frames `a..b` of one channel; always includes zero.
fn extent(channel: &[f32], a: usize, b: usize) -> (f32, f32) {
    let b = b.min(channel.len());
    let mut out = (0.0f32, 0.0f32);
    if a < b {
        for v in &channel[a..b] {
            out = (out.0.min(*v), out.1.max(*v));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_bound_the_samples_at_every_zoom() {
        // One second at 48 kHz: silence with a spike of +0.8 at 0.25 s and −0.6 at 0.75 s.
        let mut samples = vec![0.0f32; 48_000];
        samples[12_000] = 0.8;
        samples[36_000] = -0.6;
        let channels = vec![samples, vec![0.1; 48_000]];
        let peaks = Peaks::build(48_000, &channels);
        let range = |t0, t1| peaks.range(48_000, &channels, t0, t1);
        assert_eq!(range(0.0, 1.0), (-0.6, 0.8));
        assert_eq!(range(0.0, 0.5), (0.0, 0.8));
        assert_eq!(range(0.4, 0.6), (0.0, 0.1));
        // Finer than a peak: straight from the samples.
        assert_eq!(range(0.25, 0.25 + 1.0 / 48_000.0), (0.0, 0.8));
        assert_eq!(range(0.2501, 0.2502), (0.0, 0.1));
        // Past the end is silence, not a panic.
        for span in [0.0005, 0.01, 1.0] {
            assert_eq!(range(1.0, 1.0 + span), (0.0, 0.0));
            assert_eq!(range(5.0, 5.0 + span), (0.0, 0.0));
        }
        assert_eq!(Peaks::build(48_000, &[vec![]]).range(48_000, &[vec![]], 0.0, 1.0), (0.0, 0.0));
        assert_eq!(Peaks::build(48_000, &[] as &[Vec<f32>]).channel_count(), 1);
    }

    #[test]
    fn each_channel_keeps_its_own_range_and_the_merge_is_their_envelope() {
        let left: Vec<f32> = (0..48_000).map(|i| if i < 24_000 { 0.5 * (i as f32 * 0.05).sin() } else { 0.0 }).collect();
        let right: Vec<f32> = (0..48_000).map(|i| if i >= 24_000 { -0.9 * (i as f32 * 0.05).sin().abs() } else { 0.0 }).collect();
        let channels = vec![left, right];
        let peaks = Peaks::build(48_000, &channels);
        assert_eq!(peaks.channel_count(), 2);
        for (t0, t1) in [(0.0, 0.5), (0.5, 1.0), (0.0, 1.0), (0.1, 0.1004), (0.3, 0.7)] {
            let l = peaks.range_channel(0, 48_000, &channels, t0, t1);
            let r = peaks.range_channel(1, 48_000, &channels, t0, t1);
            assert_eq!(peaks.range(48_000, &channels, t0, t1), (l.0.min(r.0), l.1.max(r.1)));
        }
        let (l, r) = (peaks.range_channel(0, 48_000, &channels, 0.0, 0.2), peaks.range_channel(1, 48_000, &channels, 0.0, 0.2));
        assert!(l.1 > 0.4 && r == (0.0, 0.0), "left sounds in the first half, right does not: {l:?} {r:?}");
        let r = peaks.range_channel(1, 48_000, &channels, 0.8, 1.0);
        assert!(r.0 < -0.8 && peaks.range_channel(0, 48_000, &channels, 0.8, 1.0) == (0.0, 0.0));
    }
}
