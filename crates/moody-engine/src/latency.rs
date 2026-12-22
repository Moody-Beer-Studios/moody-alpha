//! Measuring the round trip from output to input (B-7): play a known signal, record it
//! with no compensation, and find how late it comes back. Until then
//! a recording is placed by what the devices report, which a driver may have wrong.

use crate::media::{Audio, Media};
use moody_model::{Item, Op, Parent, Project, Source, SourceId, Track, TrackSlot};

/// A project that plays the test signal, to hand to the engine while measuring.
pub struct Probe {
    pub project: Project,
    pub media: Media,
    /// The signal: mono, at `rate`, starting at zero on the timeline.
    pub reference: Vec<f32>,
    pub rate: u32,
    /// How long to play and record.
    pub secs: f64,
}

/// A 10 ms burst of noise every half second, four of them, each different, so that a
/// match cannot be off by a whole burst. Made at `rate`, the input's, so that what was
/// recorded can be compared with it sample by sample.
pub fn probe(rate: u32) -> Probe {
    let secs = 2.5;
    let mut reference = vec![0.0f32; (secs * rate as f64) as usize];
    let mut seed = 0xfeed_beef_cafe_0001u64;
    let burst = rate as usize / 100;
    for n in 1..=4 {
        let at = n * rate as usize / 2;
        for s in &mut reference[at..at + burst] {
            // A linear congruential generator: the same noise every time.
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            *s = 0.25 * ((seed >> 40) as f32 / (1u64 << 23) as f32 - 1.0);
        }
    }
    let mut project = Project::new();
    let source = Source {
        id: SourceId::new(),
        path: String::new(),
        hash: String::new(),
        rate,
        channels: 1,
        frames: reference.len() as u64,
    };
    let track = Track::new("Latency");
    let lane = track.lanes[0].id;
    let item = Item::new(source.id, 0.0, source.secs(), 0.0);
    let mut media = Media::new();
    media.insert(source.id, Audio::new(rate, vec![reference.clone()]));
    let ops = [
        Op::AddSource(source),
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track },
        Op::InsertItem { lane, item },
    ];
    for op in ops {
        op.apply(&mut project).expect("the probe project is well formed");
    }
    Probe { project, media, reference, rate, secs }
}

/// How much later than played the reference shows up in `recorded`, in seconds, when the
/// first frame of `recorded` was placed at `start` on the timeline with no compensation.
/// Both are mono at `rate`. The second number says how clear the match is: the peak of the
/// correlation over the next best one. Below about 3 the input did not hear the output.
pub fn round_trip(reference: &[f32], recorded: &[f32], rate: u32, start: f64) -> Option<(f64, f64)> {
    // Only the bursts are multiplied, which keeps the search cheap.
    let active: Vec<(isize, f32)> =
        reference.iter().copied().enumerate().filter(|(_, v)| v.abs() > 1e-4).map(|(i, v)| (i as isize, v)).collect();
    if active.is_empty() || recorded.is_empty() {
        return None;
    }
    // Reference sample i is recorded sample i − first + lag.
    let first = start * rate as f64;
    let whole = first.floor();
    let (lo, hi) = (-(rate as isize) / 100, rate as isize * 45 / 100);
    let corr: Vec<f64> = (lo..=hi)
        .map(|lag| {
            let at = |i: isize| usize::try_from(i - whole as isize + lag).ok().and_then(|j| recorded.get(j));
            active.iter().map(|&(i, v)| at(i).map_or(0.0, |r| (v * r) as f64)).sum::<f64>().abs()
        })
        .collect();
    let best = (0..corr.len()).max_by(|&a, &b| corr[a].total_cmp(&corr[b]))?;
    let peak = corr[best];
    if peak <= 0.0 {
        return None;
    }
    let guard = (rate / 1000) as usize;
    let next = corr.iter().enumerate().filter(|(i, _)| i.abs_diff(best) > guard).map(|(_, v)| *v).fold(1e-12, f64::max);
    let mut fine = 0.0;
    if best > 0 && best + 1 < corr.len() {
        let (a, c) = (corr[best - 1], corr[best + 1]);
        let bend = a - 2.0 * peak + c;
        if bend.abs() > 1e-12 {
            fine = 0.5 * (a - c) / bend;
        }
    }
    let lag = lo as f64 + best as f64 + fine + (first - whole);
    Some((lag / rate as f64, peak / next))
}
