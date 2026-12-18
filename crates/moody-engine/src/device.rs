//! Real device streams, on the device thread (`devices`): the output owns the processor
//! while it runs and hands it back when it stops.

use crate::Error;
use crate::devices::MakeFeed;
use crate::monitor::MonitorIn;
use crate::processor::Processor;
use assert_no_alloc::assert_no_alloc;
use cpal::traits::{DeviceTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// When a callback ran, in nanoseconds on the clock the input, the output and MIDI share:
/// the recorder places what was heard by what was playing then. CoreAudio stamps every
/// stream with the host clock, as CoreMIDI does; ALSA counts from each stream's own start,
/// and midir's ALSA and WinMM stamps from the port's, so elsewhere all are stamped here.
fn callback_ns(callback: cpal::StreamInstant) -> u64 {
    #[cfg(target_os = "macos")]
    return callback.as_nanos() as u64;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = callback;
        shared_ns()
    }
}

/// Now, on the clock of `callback_ns` off macOS. Real-time safe.
#[cfg(not(target_os = "macos"))]
pub(crate) fn shared_ns() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Counters written by the audio callback.
#[derive(Default)]
pub struct Stats {
    calls: AtomicU64,
    frames: AtomicU64,
    busy_ns: AtomicU64,
    max_ns: AtomicU64,
    max_frames: AtomicU32,
    xruns: AtomicU32,
    lost: AtomicBool,
}

/// A reading of the counters since the stream started.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    pub callbacks: u64,
    /// The largest buffer the device asked for, in frames.
    pub buffer: u32,
    /// Share of real time spent in the callback, 0 to 1.
    pub average: f64,
    /// Seconds spent in the callback, and seconds of sound it was asked for: two readings
    /// give the share of the time between them.
    pub busy: f64,
    pub played: f64,
    /// The slowest callback, seconds.
    pub worst: f64,
    pub xruns: u32,
    /// How often the playhead was found past what the reader had in memory of the sources
    /// (`reader.rs`), since the engine was made: each may have been heard as an xrun is.
    pub late_reads: u32,
    /// Blocks in which a track rendered ahead had nothing in its ring and was silent
    /// (`ahead.rs`), since the engine was made.
    pub misses: u64,
    /// Seconds spent rendering tracks ahead (`ahead.rs`): on a thread of its own, or in
    /// the callback (and in `busy`) on a stepped simulated device.
    pub ahead: f64,
}

impl Stats {
    pub(crate) fn reset(&self) {
        for a in [&self.calls, &self.frames, &self.busy_ns, &self.max_ns] {
            a.store(0, Relaxed);
        }
        self.max_frames.store(0, Relaxed);
        self.xruns.store(0, Relaxed);
        self.lost.store(false, Relaxed);
    }

    pub(crate) fn lost(&self) -> bool {
        self.lost.load(Relaxed)
    }

    /// What a device error does: the stream is gone.
    pub(crate) fn lose(&self) {
        self.lost.store(true, Relaxed);
    }

    /// Counts a dropout the device reported.
    pub(crate) fn xrun(&self) {
        self.xruns.fetch_add(1, Relaxed);
    }

    /// Counts one callback of `frames` that took `ns`.
    pub(crate) fn count(&self, frames: u64, ns: u64) {
        self.calls.fetch_add(1, Relaxed);
        self.frames.fetch_add(frames, Relaxed);
        self.busy_ns.fetch_add(ns, Relaxed);
        self.max_ns.fetch_max(ns, Relaxed);
        self.max_frames.fetch_max(frames as u32, Relaxed);
    }

    pub fn load(&self, rate: u32) -> Load {
        let audio_ns = self.frames.load(Relaxed) as f64 / rate.max(1) as f64 * 1e9;
        Load {
            callbacks: self.calls.load(Relaxed),
            buffer: self.max_frames.load(Relaxed),
            average: self.busy_ns.load(Relaxed) as f64 / audio_ns.max(1.0),
            busy: self.busy_ns.load(Relaxed) as f64 / 1e9,
            played: audio_ns / 1e9,
            worst: self.max_ns.load(Relaxed) as f64 / 1e9,
            xruns: self.xruns.load(Relaxed),
            late_reads: 0,
            misses: 0,
            ahead: 0.0,
        }
    }
}

/// How long a buffer of `frames` lasts. cpal's capture and playback times are the callback
/// time with one buffer and the device latency added; taking the buffer off again leaves
/// the latency, which does not change with the buffer size (see the M0 sound spike).
fn buffer_ns(frames: usize, rate: u32) -> u64 {
    frames as u64 * 1_000_000_000 / rate.max(1) as u64
}

/// Hands the processor back to the main thread when the stream that owned it is dropped.
struct Returner {
    processor: Option<Processor>,
    home: mpsc::Sender<Processor>,
}

impl Drop for Returner {
    fn drop(&mut self) {
        if let Some(p) = self.processor.take() {
            let _ = self.home.send(p);
        }
    }
}

pub(crate) struct Output {
    stream: cpal::Stream,
    home: mpsc::Receiver<Processor>,
    pub rate: u32,
    pub channels: u16,
}

impl Output {
    /// Starts the stream. The processor lives in the callback until `close`. If the
    /// stream cannot be built the processor comes back with the error.
    #[allow(clippy::result_large_err)]
    pub fn start(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        processor: Processor,
        stats: Arc<Stats>,
    ) -> Result<Self, (Option<Processor>, Error)> {
        let (home_tx, home) = mpsc::channel();
        let mut owned = Returner { processor: Some(processor), home: home_tx };
        // A device that says it has no channels must not divide the callback by zero.
        let channels = (config.channels as usize).max(1);
        let cb_stats = stats.clone();
        let rate = config.sample_rate;
        let data = move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let started = Instant::now();
            if let Some(p) = owned.processor.as_mut() {
                let ts = info.timestamp();
                let ahead = ts.playback.duration_since(ts.callback).as_nanos() as u64;
                p.stamp(callback_ns(ts.callback), ahead.saturating_sub(buffer_ns(out.len() / channels, rate)));
                p.process(out, channels);
            }
            cb_stats.count((out.len() / channels) as u64, started.elapsed().as_nanos() as u64);
        };
        let on_error = move |e: cpal::Error| {
            if e.kind() == cpal::ErrorKind::Xrun {
                stats.xrun();
            } else {
                // Anything else means the stream is gone or about to be.
                stats.lose();
            }
        };
        let built = device.build_output_stream(config, data, on_error, None).and_then(|s| s.play().map(|_| s));
        match built {
            Ok(stream) => Ok(Self { stream, home, rate: config.sample_rate, channels: config.channels }),
            Err(e) => Err((home.recv_timeout(Duration::from_secs(2)).ok(), Error::from_display(e))),
        }
    }

    /// Stops the stream and returns the processor to the caller.
    pub fn close(self) -> Option<Processor> {
        drop(self.stream);
        self.home.recv_timeout(Duration::from_secs(2)).ok()
    }
}

/// An input device, feeding the recorder while it is open.
pub(crate) struct Input {
    _stream: cpal::Stream,
    pub lost: Arc<AtomicBool>,
    pub rate: u32,
    pub channels: u16,
}

impl Input {
    /// Starts `device`. `make` makes the feed for its rate and channel count: the
    /// recorder's, tapped for monitoring as on the simulated device, and the monitor's end.
    pub fn start(device: &cpal::Device, make: MakeFeed) -> Result<(Self, Box<MonitorIn>), Error> {
        let default = device.default_input_config().map_err(Error::from_display)?;
        if default.sample_format() != cpal::SampleFormat::F32 {
            return Err(Error(format!(
                "only 32-bit float devices are supported so far; this one is {}",
                default.sample_format()
            )));
        }
        let config = default.config();
        let (rate, channels) = (config.sample_rate, config.channels);
        let (mut feed, monitor) = make(rate, channels);
        let data = move |input: &[f32], info: &cpal::InputCallbackInfo| {
            let ts = info.timestamp();
            let behind = ts.callback.duration_since(ts.capture).as_nanos() as u64;
            let latency = behind.saturating_sub(buffer_ns(input.len() / channels as usize, rate));
            assert_no_alloc(|| feed.push(input, callback_ns(ts.callback), latency));
        };
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        let on_error = move |e: cpal::Error| {
            if e.kind() != cpal::ErrorKind::Xrun {
                flag.store(true, Relaxed);
            }
        };
        let stream = device.build_input_stream(config, data, on_error, None).and_then(|s| s.play().map(|_| s));
        let stream = stream.map_err(Error::from_display)?;
        Ok((Self { _stream: stream, lost, rate, channels }, monitor))
    }
}
