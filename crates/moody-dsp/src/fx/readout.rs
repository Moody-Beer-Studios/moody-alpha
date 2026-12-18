//! The way out of a processor to the window (ARCHITECTURE §7): a few numbers and a ring
//! of the latest samples, all atomics, made off the audio thread with the instance. The
//! audio thread only stores, so it never waits nor allocates; the window loads when it
//! draws, and nobody need read at all (an offline render). A value read while it is being
//! written is the old one or the new one; samples read from the ring as it is written
//! may mix two moments, which a picture does not show.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

pub struct Readout {
    values: Box<[AtomicU32]>,
    ring: Box<[AtomicU32]>,
    /// Samples pushed into the ring since it was made.
    written: AtomicU64,
    /// Raised by the window to ask for the measurement to start again.
    resets: AtomicU32,
}

impl Readout {
    /// `values` numbers, all 0, and a ring of `ring` samples (a power of two, or 0).
    pub fn new(values: usize, ring: usize) -> Self {
        assert!(ring == 0 || ring.is_power_of_two());
        let zeros = |n: usize| (0..n).map(|_| AtomicU32::new(0)).collect::<Box<[AtomicU32]>>();
        Self { values: zeros(values), ring: zeros(ring), written: AtomicU64::new(0), resets: AtomicU32::new(0) }
    }

    pub fn set(&self, at: usize, value: f32) {
        self.values[at].store(value.to_bits(), Relaxed);
    }

    /// How many numbers it holds.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn get(&self, at: usize) -> f32 {
        f32::from_bits(self.values[at].load(Relaxed))
    }

    /// Audio thread: appends samples to the ring.
    pub fn push(&self, samples: impl Iterator<Item = f32>) {
        let mask = self.ring.len() - 1;
        let mut at = self.written.load(Relaxed);
        for x in samples {
            self.ring[at as usize & mask].store(x.to_bits(), Relaxed);
            at += 1;
        }
        self.written.store(at, Relaxed);
    }

    /// How many samples have been pushed so far: unchanged while nothing plays.
    pub fn written(&self) -> u64 {
        self.written.load(Relaxed)
    }

    /// The latest `out.len()` samples, oldest first (zeros before any were pushed); at most
    /// the ring's length.
    pub fn latest(&self, out: &mut [f32]) {
        let mask = self.ring.len() - 1;
        let end = self.written.load(Relaxed);
        let n = out.len().min(self.ring.len());
        for (k, slot) in out[..n].iter_mut().enumerate() {
            let at = end as i64 - n as i64 + k as i64;
            *slot = if at < 0 { 0.0 } else { f32::from_bits(self.ring[at as usize & mask].load(Relaxed)) };
        }
    }

    pub fn ring_len(&self) -> usize {
        self.ring.len()
    }

    /// Window: asks the processor to start its measurement again.
    pub fn request_reset(&self) {
        self.resets.fetch_add(1, Relaxed);
    }

    /// Audio thread: whether a reset was asked for since `seen`, which it then updates.
    pub fn reset_requested(&self, seen: &mut u32) -> bool {
        let now = self.resets.load(Relaxed);
        let asked = now != *seen;
        *seen = now;
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_gives_the_latest_samples_oldest_first() {
        let readout = Readout::new(1, 8);
        let mut out = [9.0; 4];
        readout.latest(&mut out);
        assert_eq!(out, [0.0; 4]);
        readout.push((0..11).map(|x| x as f32));
        readout.latest(&mut out);
        assert_eq!(out, [7.0, 8.0, 9.0, 10.0]);
        assert_eq!(readout.written(), 11);
        readout.set(0, -3.5);
        assert_eq!(readout.get(0), -3.5);
        let mut seen = 0;
        assert!(!readout.reset_requested(&mut seen));
        readout.request_reset();
        assert!(readout.reset_requested(&mut seen) && !readout.reset_requested(&mut seen));
    }
}
