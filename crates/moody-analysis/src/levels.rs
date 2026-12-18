//! The loudness of a file in 10 ms steps (D-11): the K-weighted mean square of each step,
//! summed over the channels as they are heard (a mono file plays in both), so that the
//! loudness of any stretch of it, an item's, is a sum away and needs no audio.

use moody_dsp::loudness::{KWeight, gated, lufs};

/// Steps per 400 ms block, and per 100 ms that blocks start apart (BS.1770-4).
const BLOCK: usize = 40;
const BLOCK_HOP: usize = 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    /// Frames of the file per step: 10 ms.
    pub step: u32,
    /// The mean square of each step, K-weighted and summed over the channels.
    pub energies: Vec<f32>,
}

impl Levels {
    pub fn measure(rate: u32, channels: &[impl AsRef<[f32]>]) -> Self {
        let step = ((rate as f64 * 0.01).round() as usize).max(1);
        let frames = channels.first().map_or(0, |c| c.as_ref().len());
        let mut energies = vec![0.0f64; frames.div_ceil(step)];
        // A mono file is heard in both channels.
        let weight = if channels.len() == 1 { 2.0 } else { 1.0 };
        for channel in channels.iter().take(2) {
            let mut k = KWeight::new(rate as f64);
            for (i, x) in channel.as_ref().iter().enumerate() {
                let w = k.tick(*x as f64);
                energies[i / step] += w * w * weight;
            }
        }
        let energies = energies.iter().map(|e| (e / step as f64) as f32).collect();
        Self { step: step as u32, energies }
    }

    /// The loudness, LUFS, of the steps from `from` to `to` (frames of the file), each
    /// weighed by `gain` (linear, of the step's frame) as it is heard: gated as BS.1770-4
    /// gates a programme, or, under 400 ms, the mean of all of it. `lufs(0)` when silent.
    pub fn loudness(&self, from: f64, to: f64, gain: impl Fn(f64) -> f64) -> f64 {
        let step = self.step as f64;
        let first = (from / step).round().max(0.0) as usize;
        let last = ((to / step).round().max(0.0) as usize).min(self.energies.len());
        if last <= first {
            return lufs(0.0);
        }
        let steps: Vec<f64> = (first..last)
            .map(|i| {
                let g = gain((i as f64 + 0.5) * step);
                self.energies[i] as f64 * g * g
            })
            .collect();
        if steps.len() < BLOCK {
            return lufs(steps.iter().sum::<f64>() / steps.len() as f64);
        }
        let blocks: Vec<f64> = (0..=steps.len() - BLOCK)
            .step_by(BLOCK_HOP)
            .map(|i| steps[i..i + BLOCK].iter().sum::<f64>() / BLOCK as f64)
            .collect();
        gated(&blocks)
    }
}
