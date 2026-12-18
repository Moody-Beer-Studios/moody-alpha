//! Input monitoring (R-8): the input callback hands its frames to the output callback
//! through a lock-free ring, and the processor mixes them into the tracks that monitor.
//!
//! Input and output run on callbacks of their own, possibly on clocks that drift apart.
//! The output keeps the ring's fill near a small target, a few ms above one of its
//! buffers: it waits until the target is there before it starts, drops the oldest frames
//! when the fill grows far past it (a faster input clock), and goes silent and waits again
//! when it runs dry (a slower one, or an input that stalled). Every start, drop and stop
//! is ramped over a few ms, so none of them clicks loudly. Each time it runs dry the margin
//! doubles, up to a cap, so that unevenly sized input buffers settle into a fill that
//! holds.
//!
//! The two sides may run at different rates (a USB interface at 44.1 kHz beside speakers
//! at 48 kHz): the output then reads the ring between its frames, by linear interpolation.
//! That is cheap and adds no latency, and dulls the very top a little, which a monitor
//! path can bear; what is recorded is the input's own frames, untouched. The fill is kept
//! as it is at equal rates, counted in the input's frames.

use moody_model::{Input, TrackId};

/// The ramp at a start, a drop or a stop, in frames.
const RAMP: usize = 64;
/// The margin above one output buffer at first, and the most it grows to, in seconds.
const MARGIN: f64 = 0.003;
const MARGIN_MAX: f64 = 0.05;
/// How far past the target the fill may grow before the oldest frames are dropped.
const SLACK: f64 = 0.02;
/// How much the ring holds, in seconds.
const ROOM: f64 = 0.25;
/// The most input frames to an output frame: 192 kHz into 44.1 kHz is 4.4.
const MOST_RATIO: usize = 8;

/// When a monitoring track hears its input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hear {
    /// Always, playing or stopped.
    Always,
    /// Only while the transport is stopped.
    Stopped,
    /// While the transport plays from `from` up to `until` (to the end when `None`): the
    /// stretch a recording punches in over, sample-accurately.
    Between { from: f64, until: Option<f64> },
}

/// A track that hears the input: channels `input` (counted from 1, as a track's input
/// is), through its fader, pan and mute and those of its folders, at the times `when`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub track: TrackId,
    pub input: Input,
    pub when: Hear,
}

/// The input callback's end of the ring.
pub(crate) struct MonitorOut {
    samples: rtrb::Producer<f32>,
}

impl MonitorOut {
    /// Adds a buffer of interleaved frames, or nothing when there is no room for all of it:
    /// the output drops what is old when it reads. Real-time safe.
    pub fn push(&mut self, interleaved: &[f32]) {
        if self.samples.slots() < interleaved.len() {
            return;
        }
        if let Ok(chunk) = self.samples.write_chunk_uninit(interleaved.len()) {
            chunk.fill_from_iter(interleaved.iter().copied());
        }
    }
}

/// The output callback's end of the ring, with what it needs to read it evenly. Opaque:
/// the engine hands it to the processor when the input opens.
pub struct MonitorIn {
    samples: rtrb::Consumer<f32>,
    channels: usize,
    rate: u32,
    /// Frames above one output buffer to keep, grown when the ring runs dry.
    margin: usize,
    margin_max: usize,
    slack: usize,
    /// Whether frames are being read, or the fill is building up to the target.
    flowing: bool,
    /// The ramp's gain, 0 to 1.
    gain: f32,
    /// At unequal rates: how far the next output frame lies past the ring's first, in
    /// input frames, 0 up to 1.
    phase: f64,
    /// The input frames an output block is made from, at unequal rates.
    raw: Vec<f32>,
    /// The frames of the block being processed, interleaved, after the ramp.
    pub(crate) buf: Vec<f32>,
    /// How many frames of `buf` hold input; the rest of the block is silent.
    pub(crate) frames: usize,
}

/// A ring for an input of `channels` at `rate`. Allocates: call it off the audio thread.
pub(crate) fn ring(rate: u32, channels: u16) -> (MonitorOut, MonitorIn) {
    let channels = channels.max(1) as usize;
    let secs = |s: f64| (s * rate as f64).round() as usize;
    let (producer, consumer) = rtrb::RingBuffer::new(secs(ROOM).max(4 * crate::processor::MAX_BLOCK) * channels);
    let input = MonitorIn {
        samples: consumer,
        channels,
        rate,
        margin: secs(MARGIN),
        margin_max: secs(MARGIN_MAX),
        slack: secs(SLACK),
        flowing: false,
        gain: 0.0,
        phase: 0.0,
        raw: vec![0.0; (MOST_RATIO * crate::processor::MAX_BLOCK + 2) * channels],
        buf: vec![0.0; crate::processor::MAX_BLOCK * channels],
        frames: 0,
    };
    (MonitorOut { samples: producer }, input)
}

impl MonitorIn {
    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames waiting in the ring.
    fn fill(&self) -> usize {
        self.samples.slots() / self.channels
    }

    /// Takes the next `n` frames (at most `MAX_BLOCK`) of an output at `rate` into `buf`.
    /// Real-time safe.
    pub(crate) fn read(&mut self, n: usize, rate: f64) {
        let fill = self.fill();
        // Input frames to an output frame; exactly 1 at equal rates, which copies.
        let ratio = self.rate as f64 / rate;
        let same = self.rate as f64 == rate;
        self.frames = 0;
        if !(ratio > 0.0 && ratio <= MOST_RATIO as f64) {
            return;
        }
        // What `m` output frames read of the ring, and what they use up of it: between
        // frames, the last one needs the frame after it too, which stays for the next block.
        let phase = self.phase;
        let uses = |m: usize| if same { m } else { (phase + m as f64 * ratio) as usize };
        let reads = |m: usize| if same || m == 0 { m } else { ((phase + (m - 1) as f64 * ratio) as usize + 2).max(uses(m)) };
        let target = reads(n) + self.margin;
        if !self.flowing {
            if fill < target {
                return;
            }
            self.flowing = true;
            self.gain = 0.0;
        }
        let (take, fade_out, drop) = if fill < reads(n) {
            // Run dry: what is there fades out, then silence until the target is back.
            self.flowing = false;
            self.margin = (self.margin * 2).min(self.margin_max);
            let mut m = if same { fill } else { ((fill as f64 / ratio) as usize).min(n) };
            while m > 0 && reads(m) > fill {
                m -= 1;
            }
            (m, true, 0)
        } else {
            let left = fill - uses(n);
            let high = self.margin + self.slack + reads(n);
            if left > high { (n, true, left - self.margin) } else { (n, false, 0) }
        };
        let ch = self.channels;
        let (read, used) = (reads(take), if fade_out && drop == 0 { fill } else { uses(take) });
        if let Ok(chunk) = self.samples.read_chunk(read * ch) {
            let (a, b) = chunk.as_slices();
            let to = if same { &mut self.buf } else { &mut self.raw };
            to[..a.len()].copy_from_slice(a);
            to[a.len()..a.len() + b.len()].copy_from_slice(b);
            // Run dry, the rest goes too: the next start is from fresh input.
            chunk.commit((used.min(read)) * ch);
        }
        if !same {
            for i in 0..take {
                let at = phase + i as f64 * ratio;
                let (k, t) = (at as usize, at.fract() as f32);
                for c in 0..ch {
                    let (x, y) = (self.raw[k * ch + c], self.raw[(k + 1) * ch + c]);
                    self.buf[i * ch + c] = x + (y - x) * t;
                }
            }
            self.phase = if self.flowing { (phase + take as f64 * ratio).fract() } else { 0.0 };
        }
        let step = 1.0 / RAMP as f32;
        let fade_from = if fade_out { take.saturating_sub(RAMP) } else { take };
        for i in 0..take {
            if i >= fade_from {
                // Down to 0 over what is left, from wherever the ramp in had got to.
                let left = (take - i) as f32;
                self.gain = self.gain.min(left / (take - fade_from) as f32);
            } else {
                self.gain = (self.gain + step).min(1.0);
            }
            for s in &mut self.buf[i * ch..(i + 1) * ch] {
                *s *= self.gain;
            }
        }
        if fade_out {
            self.gain = 0.0;
        }
        let rest = if self.flowing { drop } else { fill.saturating_sub(used.min(read)) };
        if rest > 0
            && let Ok(chunk) = self.samples.read_chunk(rest * ch)
        {
            chunk.commit_all();
        }
        self.frames = take;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(out: &mut MonitorOut, frames: usize, value: f32) {
        out.push(&vec![value; frames]);
    }

    #[test]
    fn it_waits_for_the_target_then_ramps_in_and_holds_its_fill() {
        let (mut out, mut input) = ring(48_000, 1);
        feed(&mut out, 256, 1.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 0, "below the target it waits");
        feed(&mut out, 256, 1.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 256);
        assert_eq!(input.buf[0], 1.0 / RAMP as f32, "it ramps in");
        assert_eq!(input.buf[255], 1.0);
        for _ in 0..100 {
            feed(&mut out, 256, 1.0);
            input.read(256, 48_000.0);
            assert_eq!(input.frames, 256);
            assert!(input.buf[..256].iter().all(|s| *s == 1.0));
        }
    }

    #[test]
    fn running_dry_fades_out_and_too_much_is_dropped_with_a_ramp() {
        let (mut out, mut input) = ring(48_000, 1);
        feed(&mut out, 512, 1.0);
        input.read(256, 48_000.0);
        input.read(256, 48_000.0);
        // Only 100 frames are left for a buffer of 256.
        feed(&mut out, 100, 1.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 100);
        assert!(input.buf[99] < 0.05 && input.buf[0] > 0.5, "it fades out over what there is");
        assert_eq!(input.margin, 2 * 144, "the margin grows");

        // A flood: the oldest goes, and the read before it fades out.
        feed(&mut out, 4000, 1.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 256);
        assert!(input.buf[255] < 0.05);
        assert_eq!(input.fill(), input.margin);
    }

    /// A slope of 1 a frame goes in at `from` Hz in buffers of 256 and is read at `to` Hz:
    /// between frames a straight line stays one, so every frame that comes out lies on it.
    fn slope_through(from: u32, to: u32) {
        let (mut out, mut input) = ring(from, 1);
        let ratio = from as f64 / to as f64;
        let (mut fed, mut last, mut heard) = (0usize, None::<f32>, 0usize);
        for block in 0..2000 {
            // The input has given what the output's clock says it has.
            let due = ((block + 1) as f64 * 256.0 * ratio) as usize;
            let buffer: Vec<f32> = (fed..due).map(|k| (k % 4096) as f32).collect();
            out.push(&buffer);
            fed = due;
            input.read(256, to as f64);
            if block < 8 {
                continue;
            }
            assert_eq!(input.frames, 256, "{from} to {to}: block {block} ran dry or waited");
            for x in &input.buf[..256] {
                if let Some(last) = last.filter(|last| x > last) {
                    assert!((x - last - ratio as f32).abs() < 0.002, "{from} to {to}: block {block}: {last} then {x}");
                }
                last = Some(*x);
                heard += 1;
            }
        }
        assert!(heard > 500_000 && input.fill() < from as usize / 20, "the fill holds: {}", input.fill());
    }

    #[test]
    fn an_input_at_another_rate_is_read_between_its_frames_and_the_fill_holds() {
        slope_through(44_100, 48_000);
        slope_through(48_000, 44_100);
        slope_through(96_000, 44_100);
        slope_through(44_100, 192_000);
    }

    #[test]
    fn at_another_rate_running_dry_fades_out_and_starts_again() {
        let (mut out, mut input) = ring(44_100, 1);
        feed(&mut out, 600, 1.0);
        input.read(256, 48_000.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 256);
        // 129 frames are left: less than a buffer of 256 at 48 kHz takes of 44.1 kHz.
        input.read(256, 48_000.0);
        assert!(input.frames > 100 && input.frames < 256, "{}", input.frames);
        assert!(input.buf[input.frames - 1] < 0.05 && input.buf[0] > 0.5, "it fades out over what there is");
        assert_eq!(input.fill(), 0);
        feed(&mut out, 700, 1.0);
        input.read(256, 48_000.0);
        assert_eq!(input.frames, 256);
        assert!(input.buf[0] < 0.05 && input.buf[255] == 1.0, "and ramps in again");
    }
}
