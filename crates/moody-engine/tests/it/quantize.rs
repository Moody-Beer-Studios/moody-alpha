//! Quantize transients (D-9) as heard: a drum pattern played off the grid, quantized,
//! renders with its hits on the grid; and two grouped tracks of one file in opposite
//! polarity still cancel to silence after a quantize, the stretch and all. Renders run the
//! processor, which aborts on any allocation (B-5).

use moody_core::{Analysis, Session};
use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A kick-like hit (a falling tone with a click on top) at each of `at`, `secs` long.
fn drums(secs: f64, at: &[f64]) -> Vec<f32> {
    let mut x = vec![0.0f32; (secs * RATE as f64) as usize];
    for t in at {
        let start = (t * RATE as f64).round() as usize;
        let mut phase = 0.0f64;
        for (i, s) in x[start..].iter_mut().take(RATE as usize / 6).enumerate() {
            let k = i as f64 / RATE as f64;
            phase += std::f64::consts::TAU * (60.0 + 140.0 * (-k * 40.0).exp()) / RATE as f64;
            *s += (0.8 * phase.sin() * (-k * 18.0).exp()) as f32;
        }
    }
    x
}

/// The grid lines at 120 bpm are 0.125 s apart: hits off them by up to 30 ms.
const PLAYED: [f64; 6] = [0.52, 0.985, 1.53, 1.995, 2.51, 2.99];
const GRID: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 2.5, 3.0];

struct Kit {
    s: Session,
    media: Media,
    tracks: Vec<TrackId>,
    items: Vec<ItemId>,
}

/// `n` tracks each playing `audio` from 0, the second polarity-inverted when `invert`.
fn kit(n: usize, audio: &[f32], invert: bool) -> Kit {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let id = SourceId::new();
    let frames = audio.len() as u64;
    let source = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames };
    s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio.to_vec()])));
    let mut media = Media::new();
    media.insert(id, Audio::new(RATE, vec![audio.to_vec()]));
    let (mut tracks, mut items) = (Vec::new(), Vec::new());
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        for index in 0..n {
            let mut track = Track::new(format!("T{index}"));
            track.props.phase = invert && index == 1;
            let item = Item::new(id, 0.0, frames as f64 / RATE as f64, 0.0);
            (tracks, items) = ([tracks.clone(), vec![track.id]].concat(), [items.clone(), vec![item.id]].concat());
            let lane = track.lanes[0].id;
            t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index }, track })?;
            t.apply(Op::InsertItem { lane, item })?;
        }
        Ok(())
    })
    .unwrap();
    Kit { s, media, tracks, items }
}

impl Kit {
    fn render(&self) -> Vec<f32> {
        let project = self.s.project();
        let plan = compile(project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, 3.5).into_iter().step_by(2).collect()
    }
}

/// Where the hits of `out` begin: the first sample above a tenth of the peak after 100 ms
/// below it.
fn onsets(out: &[f32]) -> Vec<f64> {
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let (mut found, mut last) = (Vec::new(), None::<usize>);
    for (i, v) in out.iter().enumerate() {
        if v.abs() >= peak * 0.1 {
            if last.is_none_or(|l| i - l > RATE as usize / 10) {
                found.push(i as f64 / RATE as f64);
            }
            last = Some(i);
        }
    }
    found
}

#[test]
fn a_quantized_drum_pattern_renders_with_its_hits_on_the_grid() {
    let mut k = kit(1, &drums(3.5, &PLAYED), false);
    let before = onsets(&k.render());
    for (o, p) in before.iter().zip(PLAYED) {
        assert!((o - p).abs() < 0.0005, "{o} played for {p}");
    }
    k.s.view_mut().selection.items = [k.items[0]].into();
    k.s.run("item.quantize_transients", json!({ "strength": 100, "max_shift": 50 })).unwrap();
    let after = onsets(&k.render());
    assert_eq!(after.len(), GRID.len(), "{after:?}");
    for (o, g) in after.iter().zip(GRID) {
        assert!((o - g).abs() < 0.0005, "{o} heard for {g}: {after:?}");
    }
}

#[test]
fn two_grouped_tracks_in_opposite_polarity_still_cancel_after_a_quantize() {
    let mut k = kit(2, &drums(3.5, &PLAYED), true);
    k.s.view_mut().selection.tracks = k.tracks.iter().copied().collect();
    k.s.run("group.toggle", Value::Null).unwrap();
    k.s.view_mut().selection.items = [k.items[0]].into();
    k.s.run("item.quantize_transients", json!({})).unwrap();
    let project = k.s.project();
    let warps: Vec<&Warp> = k.items.iter().map(|id| &project.item(*id).unwrap().item.warp).collect();
    assert!(!warps[0].is_empty() && warps[0] == warps[1]);
    let loudest = k.render().iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(loudest, 0.0);
}
