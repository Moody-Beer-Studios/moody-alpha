//! Headless checks of the engine: no audio device is opened.

use moody_engine::{Audio, Cmd, KernelCache, Media, Plan, Processor, Quality, Route, compile, compile_auditioning, render};
use moody_model::*;
use std::f64::consts::TAU;
use std::sync::Arc;

/// A project under construction, with the audio of its sources.
struct Rig {
    project: Project,
    media: Media,
    kernels: KernelCache,
}

impl Rig {
    fn new() -> Self {
        Self { project: Project::new(), media: Media::new(), kernels: KernelCache::default() }
    }

    fn apply(&mut self, op: Op) {
        op.apply(&mut self.project).unwrap();
    }

    fn root(&self) -> Parent {
        Parent::Root
    }

    fn source(&mut self, rate: u32, channels: Vec<Vec<f32>>) -> SourceId {
        let id = SourceId::new();
        let frames = channels[0].len() as u64;
        self.apply(Op::AddSource(Source {
            id,
            path: String::new(),
            hash: String::new(),
            rate,
            channels: channels.len() as u16,
            frames,
        }));
        self.media.insert(id, Audio::new(rate, channels));
        id
    }

    /// Adds a track under `parent` and returns its id and the id of its lane.
    fn track(&mut self, parent: Parent, change: impl FnOnce(&mut TrackProps)) -> (TrackId, LaneId) {
        let mut track = Track::new("Track");
        change(&mut track.props);
        let ids = (track.id, track.lanes[0].id);
        let index = match parent {
            Parent::Root => self.project.tracks.len(),
            Parent::Track(id) => self.project.track(id).unwrap().children.len(),
        };
        self.apply(Op::InsertTrack { slot: TrackSlot { parent, index }, track });
        ids
    }

    fn item(&mut self, lane: LaneId, item: Item) -> ItemId {
        let id = item.id;
        self.apply(Op::InsertItem { lane, item });
        id
    }

    fn plan(&mut self, rate: u32, quality: Quality) -> Arc<Plan> {
        Arc::new(compile(&self.project, &self.media, rate as f64, quality, &mut self.kernels))
    }

    /// Offline render, split into left and right.
    fn render(&mut self, rate: u32, from: f64, to: f64) -> (Vec<f32>, Vec<f32>) {
        let out = render(self.plan(rate, Quality::Offline), from, to);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }
}

fn tone(rate: u32, hz: f64, secs: f64) -> Vec<f32> {
    (0..(rate as f64 * secs).round() as usize).map(|i| (TAU * hz * i as f64 / rate as f64).cos() as f32).collect()
}

fn dc(rate: u32, secs: f64) -> Vec<f32> {
    vec![1.0; (rate as f64 * secs) as usize]
}

/// Frequency from upward zero crossings, interpolated between samples.
fn frequency(x: &[f32], rate: u32) -> f64 {
    let crossings: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| i as f64 - 1.0 + (x[i - 1] / (x[i - 1] - x[i])) as f64)
        .collect();
    (crossings.len() - 1) as f64 / (crossings[crossings.len() - 1] - crossings[0]) * rate as f64
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// The acceptance test for E-1 and E-2 in SPEC §2.
#[test]
fn a_44k1_tone_has_the_same_length_and_pitch_on_every_engine_rate() {
    let mut rig = Rig::new();
    let source = rig.source(44_100, vec![tone(44_100, 440.0, 10.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 10.0, 0.0));
    for rate in [44_100, 48_000, 96_000] {
        let (left, _) = rig.render(rate, 0.0, 10.5);
        assert_eq!(left.len(), (10.5 * rate as f64) as usize);
        // The end ramp (1.5 ms) is not counted as sounding: the tone stops at 10 s to a sample.
        let ramp = rate as usize / 500;
        let end = 10 * rate as usize;
        assert!(left[end..].iter().all(|v| v.abs() < 1e-6), "{rate} Hz: the tone runs past 10 s");
        assert!(left[end - ramp - 4..end - ramp].iter().any(|v| v.abs() > 0.5), "{rate} Hz: the tone ends early");
        // The first 2 ms are the anti-click ramp (DESIGN §8, rule 4).
        assert!(left[ramp..ramp + 4].iter().all(|v| v.abs() > 0.5), "{rate} Hz: the tone starts at zero");
        let hz = frequency(&left[rate as usize / 2..rate as usize * 19 / 2], rate);
        assert!((hz - 440.0).abs() < 0.01, "{rate} Hz: measured {hz} Hz");
    }
}

#[test]
fn a_click_lands_at_the_same_time_on_every_engine_rate() {
    let mut rig = Rig::new();
    // A 1 ms wide pulse centred 3 s into a 44.1 kHz file, placed 2 s into the timeline
    // with the first second of the file trimmed off: it belongs at 4 s.
    let pulse = (0..44_100 * 4).map(|i| (-((i as f64 / 44_100.0 - 3.0) / 0.0005).powi(2)).exp() as f32).collect();
    let source = rig.source(44_100, vec![pulse]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 2.0, 3.0, 1.0));
    for rate in [44_100, 48_000, 88_200, 96_000] {
        let (left, _) = rig.render(rate, 0.0, 5.0);
        let energy: f64 = left.iter().map(|v| (*v as f64).powi(2)).sum();
        let centre: f64 = left.iter().enumerate().map(|(i, v)| i as f64 * (*v as f64).powi(2)).sum::<f64>() / energy;
        let off = centre - 4.0 * rate as f64;
        assert!(off.abs() < 0.1, "{rate} Hz: the click is {off} samples from 4 s");
    }
}

#[test]
fn faders_pans_mutes_and_solos_follow_the_track_tree() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (folder, _) = rig.track(rig.root(), |p| p.gain_db = -6.0);
    let (child, lane) = rig.track(Parent::Track(folder), |p| {
        p.gain_db = -6.0;
        p.pan = -1.0;
    });
    let (other, other_lane) = rig.track(rig.root(), |p| p.pan = 0.5);
    let mut item = Item::new(source, 0.0, 1.0, 0.0);
    item.gain_db = -20.0;
    rig.item(lane, item);
    rig.item(other_lane, Item::new(source, 0.0, 1.0, 0.0));
    let level = |rig: &mut Rig| {
        let (l, r) = rig.render(48_000, 0.0, 1.0);
        (l[24_000], r[24_000])
    };
    // Child: −6 −6 −20 dB hard left. Other: unity, half right lowers the left to 0.5.
    let (child_level, expect) = (10f32.powf(-32.0 / 20.0), |l: f32, r: f32, got: (f32, f32)| {
        assert!(approx(got.0, l) && approx(got.1, r), "expected ({l}, {r}), got {got:?}")
    });
    expect(child_level + 0.5, 1.0, level(&mut rig));

    let set = |rig: &mut Rig, id: TrackId, change: fn(&mut TrackProps)| {
        let mut props = rig.project.track(id).unwrap().props.clone();
        change(&mut props);
        rig.apply(Op::SetTrack { id, props });
    };
    set(&mut rig, child, |p| p.solo = true);
    expect(child_level, 0.0, level(&mut rig));
    set(&mut rig, child, |p| p.solo = false);
    set(&mut rig, folder, |p| p.solo = true);
    expect(child_level, 0.0, level(&mut rig));
    // Solo wins over mute; taking the solo off brings the mute back.
    set(&mut rig, folder, |p| p.mute = true);
    expect(child_level, 0.0, level(&mut rig));
    set(&mut rig, folder, |p| p.solo = false);
    expect(0.5, 1.0, level(&mut rig));
    // A soloed track inside a muted folder plays; a muted track inside a soloed folder
    // does not.
    set(&mut rig, child, |p| p.solo = true);
    expect(child_level, 0.0, level(&mut rig));
    set(&mut rig, child, |p| p.solo = false);
    set(&mut rig, folder, |p| p.mute = false);
    set(&mut rig, folder, |p| p.solo = true);
    set(&mut rig, child, |p| p.mute = true);
    expect(0.0, 0.0, level(&mut rig));
    set(&mut rig, folder, |p| p.solo = false);
    set(&mut rig, folder, |p| p.mute = true);
    expect(0.5, 1.0, level(&mut rig));
    set(&mut rig, other, |p| p.gain_db = f64::NEG_INFINITY);
    expect(0.0, 0.0, level(&mut rig));
}

#[test]
fn stereo_sources_keep_their_sides_and_muted_items_are_silent() {
    let mut rig = Rig::new();
    let half: Vec<f32> = dc(48_000, 1.0).iter().map(|v| v * 0.5).collect();
    let source = rig.source(48_000, vec![dc(48_000, 1.0), half]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    let id = rig.item(lane, Item::new(source, 0.0, 1.0, 0.0));
    let (l, r) = rig.render(48_000, 0.0, 1.0);
    assert!(approx(l[100], 1.0) && approx(r[100], 0.5));
    let mut muted = rig.project.item(id).unwrap().item.clone();
    muted.mute = true;
    rig.apply(Op::SetItem(muted));
    let (l, r) = rig.render(48_000, 0.0, 1.0);
    assert!(l.iter().chain(&r).all(|v| *v == 0.0));
}

#[test]
fn fades_follow_their_shape() {
    for rate in [48_000, 44_100] {
        let mut rig = Rig::new();
        let source = rig.source(48_000, vec![dc(48_000, 3.0)]);
        let (_, lane) = rig.track(rig.root(), |_| {});
        let mut item = Item::new(source, 1.0, 2.0, 0.5);
        item.fade_in = Fade { len: 1.0, shape: FadeShape::Linear, ..Default::default() };
        item.fade_out = Fade { len: 0.5, shape: FadeShape::EqualPower, ..Default::default() };
        rig.item(lane, item);
        let (l, _) = rig.render(rate, 0.0, 3.5);
        let at = |secs: f64| l[(secs * rate as f64).round() as usize];
        let close = |got: f32, want: f32| assert!((got - want).abs() < 2e-3, "{rate} Hz: expected {want}, got {got}");
        close(at(0.9), 0.0);
        close(at(1.25), 0.25);
        close(at(1.5), 0.5);
        close(at(2.2), 1.0);
        close(at(2.75), std::f32::consts::FRAC_1_SQRT_2);
        close(at(3.1), 0.0);
    }
}

#[test]
fn a_logarithmic_fade_is_applied_by_the_engine_with_the_curve_of_the_model() {
    for rate in [48_000, 44_100] {
        let mut rig = Rig::new();
        let source = rig.source(48_000, vec![dc(48_000, 3.0)]);
        let (_, lane) = rig.track(rig.root(), |_| {});
        let mut item = Item::new(source, 1.0, 2.0, 0.5);
        item.fade_in = Fade { len: 1.0, shape: FadeShape::Logarithmic, ..Default::default() };
        item.fade_out = Fade { len: 0.5, shape: FadeShape::Logarithmic, ..Default::default() };
        rig.item(lane, item);
        let (l, _) = rig.render(rate, 0.0, 3.5);
        let at = |secs: f64| l[(secs * rate as f64).round() as usize];
        let close = |got: f32, want: f64| assert!((got as f64 - want).abs() < 2e-3, "{rate} Hz: expected {want}, got {got}");
        close(at(0.9), 0.0);
        close(at(1.5), FadeShape::Logarithmic.gain(0.5));
        close(at(1.9), FadeShape::Logarithmic.gain(0.9));
        close(at(2.2), 1.0);
        close(at(2.75), FadeShape::Logarithmic.gain(0.5));
        assert!(at(1.5) < 0.05 && at(1.5) > 0.02, "about 30 dB down half way, not 0.5: {}", at(1.5));
    }
}

#[test]
fn splitting_an_item_does_not_change_a_single_sample() {
    for rate in [44_100, 48_000] {
        let mut rig = Rig::new();
        let source = rig.source(44_100, vec![tone(44_100, 220.0, 6.0)]);
        let (_, lane) = rig.track(rig.root(), |_| {});
        let id = rig.item(lane, Item::new(source, 1.0, 4.0, 0.3));
        let (whole, _) = rig.render(rate, 0.0, 6.0);
        let (left, right) = rig.project.item(id).unwrap().item.split_at(2.345_678);
        rig.apply(Op::SetItem(left));
        rig.item(lane, right);
        let (halves, _) = rig.render(rate, 0.0, 6.0);
        let worst = whole.iter().zip(&halves).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-6, "{rate} Hz: the split is audible ({worst})");
    }
}

/// A source whose every sample holds its own time in seconds, so the output shows
/// exactly which part of the timeline was played.
fn clock(rig: &mut Rig) {
    let ramp = (0..48_000 * 4).map(|i| i as f32 / 48_000.0).collect();
    let source = rig.source(48_000, vec![ramp]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 4.0, 0.0));
}

#[test]
fn a_loop_repeats_on_the_exact_sample() {
    let mut rig = Rig::new();
    clock(&mut rig);
    let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
    control.send(Cmd::Loop(Some((1.0, 1.5))));
    control.send(Cmd::Play);
    let mut out = vec![0.0f32; 48_000 * 3 * 2];
    // An odd block size, so the loop point falls inside a block.
    for block in out.chunks_mut(333 * 2) {
        processor.process(block, 2);
    }
    // Not the first 2 ms, which the anti-click ramp softens.
    for (i, frame) in out.chunks(2).enumerate().skip(96) {
        let t = i as f64 / 48_000.0;
        let expected = if t < 1.5 { t } else { 1.0 + (i - 72_000) as f64 % 24_000.0 / 48_000.0 };
        assert!((frame[0] as f64 - expected).abs() < 1e-5, "frame {i}: expected {expected}, got {}", frame[0]);
    }
    // A seek past the loop plays straight on.
    control.send(Cmd::Seek(2.0));
    processor.process(&mut out[..48_000 * 2], 2);
    assert!(approx(out[2 * 47_999], 2.0 + 47_999.0 / 48_000.0));
}

/// Plays `secs` in blocks of an odd size, so that jumps fall inside a block.
fn run(processor: &mut Processor, secs: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; (48_000.0 * secs) as usize * 2];
    for block in out.chunks_mut(333 * 2) {
        processor.process(block, 2);
    }
    out.chunks(2).map(|f| f[0]).collect()
}

/// Checks that `out` is the clock's `from` seconds on, but for `edge` frames at each end,
/// which a jump's fades soften: there it is no louder than the clock.
fn plays(out: &[f32], from: f64, what: &str) {
    let edge = 80;
    for (i, x) in out.iter().enumerate() {
        let expected = from + i as f64 / 48_000.0;
        match i < edge || i + edge >= out.len() {
            true => assert!((*x as f64) < expected + 1e-5 && *x >= 0.0, "{what}, frame {i}: {x} is over {expected}"),
            false => assert!((*x as f64 - expected).abs() < 1e-5, "{what}, frame {i}: expected {expected}, got {x}"),
        }
    }
}

#[test]
fn a_route_plays_its_stretches_one_after_another_and_stops_after_the_last() {
    let mut rig = Rig::new();
    clock(&mut rig);
    let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
    control.send(Cmd::Route(Some(Box::new(Route(vec![(1.0, 1.5), (3.0, 3.25), (0.5, 1.0)])))));
    control.send(Cmd::Seek(1.0));
    control.send(Cmd::Play);
    let out = run(&mut processor, 2.0);
    plays(&out[..24_000], 1.0, "the first stretch");
    plays(&out[24_000..36_000], 3.0, "the second");
    plays(&out[36_000..60_000], 0.5, "the third");
    // The jumps are on the frame: full level 2 ms either side of each.
    assert!((out[23_900] - (1.0 + 23_900.0 / 48_000.0)).abs() < 1e-5 && (out[24_100] - (3.0 + 100.0 / 48_000.0)).abs() < 1e-5);
    // The item is faded out to the jump and in after it, as one cut there would be.
    assert!(out[23_999] < 0.1 && out[24_000] < 0.1, "{} {}", out[23_999], out[24_000]);
    // After the last it stops, where that ended, and nothing of what lies after it sounds.
    assert!(out[60_000..].iter().all(|x| *x == 0.0), "it played on past the end");
    assert!(!processor.playing());
    assert_eq!(processor.pos(), 1.0);

    // Played again from there, it is in no stretch that begins there but the first.
    control.send(Cmd::Play);
    let out = run(&mut processor, 0.75);
    plays(&out[..24_000], 1.0, "the first stretch again");
    plays(&out[24_000..36_000], 3.0, "the second again");
}

#[test]
fn a_seek_goes_to_the_next_stretch_that_holds_the_place_and_a_place_in_none_plays_straight_on() {
    let mut rig = Rig::new();
    clock(&mut rig);
    let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
    // The same half second twice, with another between.
    let route = || Cmd::Route(Some(Box::new(Route(vec![(1.0, 1.5), (2.0, 2.25), (1.0, 1.5)]))));
    control.send(route());
    control.send(Cmd::Seek(1.25));
    control.send(Cmd::Play);
    let out = run(&mut processor, 0.5);
    plays(&out[..12_000], 1.25, "the rest of the first stretch");
    plays(&out[12_000..], 2.0, "then the second");
    // A seek while in the second: the place is in the first and the third, and the third
    // is the next. It ends the route.
    control.send(Cmd::Seek(1.25));
    let out = run(&mut processor, 0.5);
    plays(&out[..12_000], 1.25, "the third stretch");
    assert!(out[12_000..].iter().all(|x| *x == 0.0) && !processor.playing());
    // Said outright, it is the first again.
    control.send(Cmd::Seek(1.25));
    control.send(Cmd::Leg(0));
    control.send(Cmd::Play);
    let out = run(&mut processor, 0.5);
    plays(&out[12_000..], 2.0, "the second, after the first");

    // A place in no stretch plays straight on, through where stretches end.
    control.send(Cmd::Seek(0.5));
    let out = run(&mut processor, 1.5);
    plays(&out[100..], 0.5 + 100.0 / 48_000.0, "off the route");
    assert!(processor.playing());

    // A loop comes before the route, and without the route the song plays as it lies.
    control.send(Cmd::Seek(1.0));
    control.send(Cmd::Loop(Some((1.0, 1.5))));
    let out = run(&mut processor, 1.0);
    assert!((out[24_000 + 4_800] - 1.1).abs() < 1e-5 && (out[47_000] - (1.0 + 23_000.0 / 48_000.0)).abs() < 1e-5);
    control.send(Cmd::Loop(None));
    control.send(Cmd::Route(None));
    control.send(Cmd::Seek(1.0));
    let out = run(&mut processor, 1.0);
    plays(&out[100..], 1.0 + 100.0 / 48_000.0, "with no route");
}

#[test]
fn plans_swap_between_blocks_and_the_transport_runs_past_the_end() {
    let mut rig = Rig::new();
    clock(&mut rig);
    let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
    let mut block = vec![0.0f32; 480 * 2];
    processor.process(&mut block, 2);
    assert!(block.iter().all(|v| *v == 0.0) && processor.pos() == 0.0, "stopped is silent and does not move");
    control.send(Cmd::Play);
    for _ in 0..100 {
        processor.process(&mut block, 2);
    }
    assert!(approx(block[0], 0.99) && (control.shared.pos() - 1.0).abs() < 1e-9 && control.shared.playing());

    // Mute the track and hand over the new plan while playing.
    let track = rig.project.tracks[0].clone();
    rig.apply(Op::SetTrack { id: track.id, props: TrackProps { mute: true, ..track.props } });
    control.send(Cmd::Plan(rig.plan(48_000, Quality::Realtime)));
    // A plan for another rate belongs to a device that is gone, and is dropped.
    control.send(Cmd::Plan(rig.plan(96_000, Quality::Realtime)));
    processor.process(&mut block, 2);
    assert!(block.iter().all(|v| *v == 0.0));
    assert_eq!(processor.rate(), 48_000.0);
    assert_eq!(control.collect_garbage(), 2, "the old plan and the refused one come back to be freed");

    for _ in 0..400 {
        processor.process(&mut block, 2);
    }
    assert!(processor.playing() && (processor.pos() - 5.01).abs() < 1e-9, "recording needs time after the last item");
    assert!(control.shared.take_peak()[0] > 0.9 && control.shared.take_peak() == [0.0, 0.0]);
}

#[test]
fn a_rate_change_keeps_position_and_pitch() {
    let mut rig = Rig::new();
    let source = rig.source(44_100, vec![tone(44_100, 440.0, 4.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 4.0, 0.0));
    let (mut processor, mut control) = Processor::new(rig.plan(44_100, Quality::Realtime));
    control.send(Cmd::Play);
    let mut before = vec![0.0f32; 44_100 * 2];
    processor.process(&mut before, 2);

    // What the engine does when the device changes rate.
    processor.reconfigure(rig.plan(96_000, Quality::Realtime));
    processor.prime();
    assert!((processor.pos() - 1.0).abs() < 1e-9);
    let mut after = vec![0.0f32; 96_000 * 2];
    processor.process(&mut after, 2);
    assert!((processor.pos() - 2.0).abs() < 1e-9);

    let left: Vec<f32> = after.iter().step_by(2).copied().collect();
    assert!((frequency(&left, 96_000) - 440.0).abs() < 0.05);
    // The waveform carries on where it stopped: 1 s is a whole number of cycles of 440 Hz.
    assert!(approx(before[2 * 44_099], (TAU * 440.0 * 44_099.0 / 44_100.0).cos() as f32));
    assert!((left[0] - 1.0).abs() < 1e-3 && (left[1] - (TAU * 440.0 / 96_000.0).cos() as f32).abs() < 1e-3);
}

#[test]
fn output_is_laid_out_for_the_device_channel_count() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (_, lane) = rig.track(rig.root(), |p| p.pan = -1.0);
    rig.item(lane, Item::new(source, 0.0, 1.0, 0.0));
    for (channels, expected) in [(1, vec![0.5]), (2, vec![1.0, 0.0]), (4, vec![1.0, 0.0, 0.0, 0.0])] {
        let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
        control.send(Cmd::Play);
        let mut out = vec![9.0f32; 64 * channels];
        // Past the 2 ms anti-click ramp at the start of the item.
        control.send(Cmd::Seek(0.5));
        processor.process(&mut out, channels);
        assert_eq!(&out[..channels], &expected[..]);
    }
}

#[test]
fn sources_without_audio_are_left_out() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 1.0, 0.0));
    rig.media = Media::new();
    let plan = rig.plan(48_000, Quality::Realtime);
    assert_eq!(plan.end, 1.0);
    assert!(render(plan, 0.0, 1.0).iter().all(|v| *v == 0.0));
}

/// A track holding one click region; returns the track and the item.
fn click(rig: &mut Rig, pattern: ClickPattern, start: f64, len: f64) -> (TrackId, ItemId) {
    let (track, lane) = rig.track(rig.root(), |_| {});
    (track, rig.item(lane, Item::click(pattern, start, len)))
}

/// The loudest sample between two times.
fn peak(x: &[f32], rate: u32, from: f64, to: f64) -> f32 {
    let at = |secs: f64| ((secs * rate as f64).round() as usize).min(x.len());
    x[at(from)..at(to)].iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// Whether there is a click at each of `on` and nothing between `on` and `on + gap`.
fn clicks_at(x: &[f32], rate: u32, on: &[f64], gap: f64) {
    for &t in on {
        assert!(peak(x, rate, t, t + 0.01) > 0.1, "no click at {t} s");
        assert!(peak(x, rate, t - 0.001 - gap, t - 0.001) == 0.0, "something sounds before the click at {t} s");
    }
}

#[test]
fn the_click_falls_on_the_beats_and_the_bar_is_louder() {
    let mut rig = Rig::new();
    click(&mut rig, ClickPattern::default(), 0.0, 8.0);
    for rate in [44_100, 48_000] {
        let (l, r) = rig.render(rate, 0.0, 2.5);
        clicks_at(&l, rate, &[0.5, 1.0, 1.5, 2.0], 0.45);
        assert!(peak(&l, rate, 0.0, 0.01) > 0.1);
        assert_eq!(l, r, "a centred click is the same on both sides");
        let (bar, beat) = (peak(&l, rate, 0.0, 0.05), peak(&l, rate, 0.5, 0.55));
        assert!(bar > beat * 1.5, "{rate} Hz: the bar ({bar}) is not louder than the beat ({beat})");
        assert_eq!(peak(&l, rate, 2.0, 2.05), bar);
    }
}

#[test]
fn subdivisions_click_between_the_beats() {
    let mut rig = Rig::new();
    click(&mut rig, ClickPattern { subdivision: 2, ..ClickPattern::default() }, 0.0, 4.0);
    let (l, _) = rig.render(48_000, 0.0, 1.2);
    clicks_at(&l, 48_000, &[0.25, 0.5, 0.75, 1.0], 0.2);
    assert!(peak(&l, 48_000, 0.25, 0.3) < peak(&l, 48_000, 0.5, 0.55));
}

#[test]
fn a_bar_with_its_own_pattern_plays_it_with_silent_beats_silent_and_without_allocating() {
    // The processor runs under the allocator that aborts on any allocation (B-5).
    let mut rig = Rig::new();
    let mut pattern = ClickPattern::default();
    // Bar 2 (from 2 s): eighths, only the first and the fourth heard, the fourth an accent.
    let levels = vec![0.6, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    pattern.set_bar(1, Some(BarClick { bar: 1, subdivision: 2, levels, ..BarClick::default() }));
    // Bar 3 (from 4 s): silent.
    pattern.set_bar(2, Some(BarClick { bar: 2, subdivision: 1, levels: vec![0.0; 4], ..BarClick::default() }));
    click(&mut rig, pattern, 0.0, 8.0);
    let (l, _) = rig.render(48_000, 0.0, 6.5);
    clicks_at(&l, 48_000, &[0.5, 1.0, 1.5], 0.45);
    clicks_at(&l, 48_000, &[2.0], 0.45);
    clicks_at(&l, 48_000, &[2.75], 0.7);
    assert_eq!(peak(&l, 48_000, 2.8, 6.0), 0.0, "the rest of bar 2 and all of bar 3 are silent");
    assert!(peak(&l, 48_000, 2.75, 2.8) > peak(&l, 48_000, 2.0, 2.05), "the accent is louder");
    clicks_at(&l, 48_000, &[6.0], 2.0);
}

#[test]
fn the_click_follows_a_tempo_change() {
    let mut rig = Rig::new();
    let mut props = rig.project.props.clone();
    // 60 bpm from bar 3: four beats of 1 s each from 4 s.
    props.tempo.set_point(TempoPoint::new(8.0, 60.0, false)).unwrap();
    rig.apply(Op::SetProject { props });
    click(&mut rig, ClickPattern::default(), 0.0, 10.0);
    let (l, _) = rig.render(48_000, 0.0, 8.5);
    clicks_at(&l, 48_000, &[3.5, 4.0, 5.0, 6.0, 7.0, 8.0], 0.45);
    clicks_at(&l, 48_000, &[5.0, 6.0, 7.0], 0.95);
    assert!(peak(&l, 48_000, 8.0, 8.05) > peak(&l, 48_000, 7.0, 7.05), "bar 4 starts at 8 s");
}

#[test]
fn a_click_region_sounds_only_where_it_is_and_plays_through_its_track() {
    let mut rig = Rig::new();
    // Trimmed to start just after the click at 1 s and to end just before the one at 2.5 s.
    let (track, item) = click(&mut rig, ClickPattern::default(), 1.2, 1.2);
    let (l, _) = rig.render(48_000, 0.0, 3.0);
    assert_eq!(peak(&l, 48_000, 0.0, 1.5), 0.0);
    clicks_at(&l, 48_000, &[1.5, 2.0], 0.2);
    assert_eq!(peak(&l, 48_000, 2.04, 3.0), 0.0);

    // Moving the region does not move its clicks.
    let mut moved = rig.project.item(item).unwrap().item.clone();
    moved.start = 1.45;
    rig.apply(Op::SetItem(moved.clone()));
    let (l, _) = rig.render(48_000, 0.0, 3.0);
    clicks_at(&l, 48_000, &[1.5, 2.0, 2.5], 0.2);

    let mut quiet = moved.clone();
    quiet.gain_db = -6.0;
    rig.apply(Op::SetItem(quiet));
    let (soft, _) = rig.render(48_000, 0.0, 3.0);
    assert!((peak(&soft, 48_000, 1.5, 1.55) / peak(&l, 48_000, 1.5, 1.55) - 0.501).abs() < 0.01);

    let props = TrackProps { pan: -1.0, ..rig.project.track(track).unwrap().props.clone() };
    rig.apply(Op::SetTrack { id: track, props: props.clone() });
    let (_, r) = rig.render(48_000, 0.0, 3.0);
    assert!(r.iter().all(|v| *v == 0.0), "panned hard left");
    rig.apply(Op::SetTrack { id: track, props: TrackProps { mute: true, ..props } });
    assert!(rig.render(48_000, 0.0, 3.0).0.iter().all(|v| *v == 0.0), "the track is muted");

    let props = TrackProps { mute: false, ..rig.project.track(track).unwrap().props.clone() };
    rig.apply(Op::SetTrack { id: track, props });
    moved.mute = true;
    rig.apply(Op::SetItem(moved));
    assert!(rig.render(48_000, 0.0, 3.0).0.iter().all(|v| *v == 0.0), "the item is muted");
}

#[test]
fn playback_from_inside_a_click_region_meets_the_next_click() {
    let mut rig = Rig::new();
    click(&mut rig, ClickPattern::default(), 0.0, 4.0);
    let whole = render(rig.plan(48_000, Quality::Realtime), 0.0, 2.0);
    let (mut processor, mut control) = Processor::new(rig.plan(48_000, Quality::Realtime));
    control.send(Cmd::Seek(0.75));
    control.send(Cmd::Play);
    let mut out = vec![0.0f32; 48_000 * 2];
    for block in out.chunks_mut(100 * 2) {
        processor.process(block, 2);
    }
    let first = out.iter().position(|v| *v != 0.0).unwrap() / 2;
    assert!((first as i64 - 12_000).abs() <= 1, "the next click starts at frame {first}, not at 1 s");
    assert_eq!(&out[..], &whole[2 * 36_000..2 * 84_000], "the same samples as playing from the start");
}

#[test]
fn splitting_a_click_region_inside_a_click_changes_nothing() {
    let mut rig = Rig::new();
    let sounds = [ClickSound::Beep, ClickSound::Block, ClickSound::Rim];
    let (_, id) = click(&mut rig, ClickPattern { sound: ClickSound::Rim, ..ClickPattern::default() }, 0.0, 4.0);
    for sound in sounds {
        let mut item = rig.project.item(id).unwrap().item.clone();
        item.content = Content::Click(ClickPattern { sound, ..ClickPattern::default() });
        rig.apply(Op::SetItem(item));
        let (whole, _) = rig.render(48_000, 0.0, 3.0);
        assert!(peak(&whole, 48_000, 1.0, 1.01) > 0.1, "{sound:?} is silent");
        let lane = rig.project.item(id).unwrap().lane.id;
        let (left, right) = rig.project.item(id).unwrap().item.split_at(1.005);
        let right_id = right.id;
        rig.apply(Op::SetItem(left));
        rig.item(lane, right);
        let (halves, _) = rig.render(48_000, 0.0, 3.0);
        assert_eq!(whole, halves, "{sound:?}");
        rig.apply(Op::RemoveItem(right_id));
        let mut back = rig.project.item(id).unwrap().item.clone();
        back.len = 4.0;
        rig.apply(Op::SetItem(back));
    }
}

#[test]
fn a_folders_gain_pan_and_mute_apply_to_the_sum_of_its_children() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (folder, _) = rig.track(rig.root(), |p| {
        p.gain_db = -6.0;
        p.pan = 1.0;
    });
    let (_, a) = rig.track(Parent::Track(folder), |_| {});
    let (_, b) = rig.track(Parent::Track(folder), |_| {});
    rig.item(a, Item::new(source, 0.0, 1.0, 0.0));
    rig.item(b, Item::new(source, 0.0, 1.0, 0.0));
    // Two children of 1.0 sum to 2.0, then the folder's fader and its hard-right pan.
    let (l, r) = rig.render(48_000, 0.0, 1.0);
    assert!(approx(l[24_000], 0.0) && approx(r[24_000], 2.0 * 10f32.powf(-6.0 / 20.0)), "got ({}, {})", l[24_000], r[24_000]);
    let mut props = rig.project.track(folder).unwrap().props.clone();
    props.mute = true;
    rig.apply(Op::SetTrack { id: folder, props });
    let (l, r) = rig.render(48_000, 0.0, 1.0);
    assert!(approx(l[24_000], 0.0) && approx(r[24_000], 0.0), "a muted folder silences its children");
}

/// A track whose first lane holds 1.0 from 0 to 6 s, cut at 2 and 4 s with the piece
/// between them muted, and whose second lane holds 0.5 from `take_from` to `take_to`,
/// playing: what a choice of the second lane over 2 to 4 s leaves. Returns the two lanes.
fn chosen(rig: &mut Rig, take_from: f64, take_to: f64) -> (LaneId, LaneId) {
    let loud = rig.source(48_000, vec![dc(48_000, 6.0)]);
    let quiet = rig.source(48_000, vec![dc(48_000, 6.0).iter().map(|v| v * 0.5).collect()]);
    let (track, first) = rig.track(rig.root(), |_| {});
    let (left, rest) = Item::new(loud, 0.0, 6.0, 0.0).split_at(2.0);
    let (mut middle, right) = rest.split_at(4.0);
    middle.mute = true;
    for piece in [left, middle, right] {
        rig.item(first, piece);
    }
    let mut take = Lane::new("Take 2");
    take.items.push(Item::new(quiet, take_from, take_to - take_from, take_from));
    let lane = take.id;
    rig.apply(Op::InsertLane { track, index: 1, lane: take });
    (first, lane)
}

#[test]
fn a_track_plays_the_unmuted_items_of_all_its_lanes_with_hard_cuts_where_they_meet() {
    let mut rig = Rig::new();
    chosen(&mut rig, 2.0, 4.0);
    let rate = 48_000.0;
    let (both, _) = rig.render(48_000, 0.0, 6.0);
    let at = |secs: f64| (secs * rate) as usize;
    for (secs, level) in [(1.0, 1.0), (1.995, 1.0), (2.005, 0.5), (3.0, 0.5), (3.995, 0.5), (4.005, 1.0), (5.0, 1.0)] {
        assert!(approx(both[at(secs)], level), "at {secs} s the level is {}, not {level}", both[at(secs)]);
    }
    // No crossfade is made unasked: a cut between two takes is a hard cut, with only the
    // short ramp every item edge has, a few milliseconds around it.
    for cut in [2.0, 4.0] {
        let ramp = (0.002 * rate) as usize;
        let before = &both[at(cut) - 480..at(cut) - ramp];
        let after = &both[at(cut) + ramp..at(cut) + 480];
        let flat = |zone: &[f32]| zone.windows(2).all(|w| w[0] == w[1]);
        assert!(flat(before) && flat(after), "the levels are steady right up to the ramps at {cut} s");
    }
}

#[test]
fn nothing_fills_where_nothing_plays_and_a_lane_heard_alone_plays_all_of_it() {
    let mut rig = Rig::new();
    // The second lane only has audio from 2.5 to 3.5 s.
    let (first, take) = chosen(&mut rig, 2.5, 3.5);
    let (left, _) = rig.render(48_000, 0.0, 6.0);
    let at = |secs: f64| (secs * 48_000.0) as usize;
    assert!(
        approx(left[at(2.2)], 0.0) && approx(left[at(3.0)], 0.5) && approx(left[at(3.8)], 0.0),
        "the muted piece stays silent"
    );
    assert!(approx(left[at(1.0)], 1.0) && approx(left[at(5.0)], 1.0));
    let mut alone = |lane: LaneId| -> Vec<f32> {
        let plan = compile_auditioning(&rig.project, &rig.media, 48_000.0, Quality::Offline, &mut rig.kernels, Some(lane));
        render(Arc::new(plan), 0.0, 6.0).iter().step_by(2).copied().collect()
    };
    let left = alone(take);
    assert!(approx(left[at(1.0)], 0.0) && approx(left[at(3.0)], 0.5) && approx(left[at(5.0)], 0.0));
    // All of the first lane, the muted piece too: and since its audio carries on across
    // both cuts, they are not heard at all.
    let left = alone(first);
    assert!(left[at(0.1)..at(5.9)].iter().all(|v| *v == 1.0), "sample-continuous across the cuts");
}

#[test]
fn a_piece_inside_another_is_heard_for_its_length_and_the_outer_one_comes_back_after_it() {
    let mut rig = Rig::new();
    let loud = rig.source(48_000, vec![dc(48_000, 6.0)]);
    let quiet = rig.source(48_000, vec![dc(48_000, 6.0).iter().map(|v| v * 0.5).collect()]);
    let (track, first) = rig.track(rig.root(), |_| {});
    rig.item(first, Item::new(loud, 0.0, 6.0, 0.0));
    let mut take = Lane::new("Take 2");
    take.items.push(Item::new(quiet, 2.0, 2.0, 2.0));
    rig.apply(Op::InsertLane { track, index: 1, lane: take });
    let (left, _) = rig.render(48_000, 0.0, 6.0);
    let at = |secs: f64| (secs * 48_000.0) as usize;
    for (secs, level) in [(1.0, 1.0), (1.99, 1.0), (2.01, 0.5), (3.0, 0.5), (3.99, 0.5), (4.01, 1.0), (5.0, 1.0)] {
        assert!(approx(left[at(secs)], level), "at {secs} s the level is {}, not {level}", left[at(secs)]);
    }
}

/// Two items, 0 to 1 s and 0.9 to 2 s, overlapping 100 ms, each on a lane of its own.
/// Returns the render of 0 to 2 s at 48 kHz.
fn overlapped_across_lanes(level_a: f32, level_b: f32) -> Vec<f32> {
    let mut rig = Rig::new();
    let a = rig.source(48_000, vec![vec![level_a; 48_000]]);
    let b = rig.source(48_000, vec![vec![level_b; 48_000 * 2]]);
    let (track, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(a, 0.0, 1.0, 0.0));
    let mut take = Lane::new("Take 2");
    take.items.push(Item::new(b, 0.9, 1.1, 0.0));
    rig.apply(Op::InsertLane { track, index: 1, lane: take });
    rig.render(48_000, 0.0, 2.0).0
}

#[test]
fn two_pieces_that_overlap_in_part_crossfade_whatever_lanes_they_are_on() {
    for (a, b) in [(1.0, 0.0), (0.0, 1.0), (0.7, 0.3)] {
        let (one_lane, two_lanes) = (overlapped(a, b, FadeShape::EqualPower), overlapped_across_lanes(a, b));
        assert_eq!(one_lane, two_lanes, "the same crossfade to the sample");
    }
}

/// Two items on one lane, 0 to 1 s and 0.9 to 2 s, overlapping 100 ms, with a constant
/// level each. Returns the render of 0 to 2 s at 48 kHz.
fn overlapped(level_a: f32, level_b: f32, shape: FadeShape) -> Vec<f32> {
    let mut rig = Rig::new();
    let a = rig.source(48_000, vec![vec![level_a; 48_000]]);
    let b = rig.source(48_000, vec![vec![level_b; 48_000 * 2]]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    let mut first = Item::new(a, 0.0, 1.0, 0.0);
    first.fade_out.shape = shape;
    let mut second = Item::new(b, 0.9, 1.1, 0.0);
    second.fade_in.shape = shape;
    rig.item(lane, first);
    rig.item(lane, second);
    rig.render(48_000, 0.0, 2.0).0
}

#[test]
fn an_overlap_crossfades_with_equal_power_by_default() {
    let (from_a, from_b) = (overlapped(1.0, 0.0, FadeShape::EqualPower), overlapped(0.0, 1.0, FadeShape::EqualPower));
    for i in (43_300..48_000).step_by(37) {
        let power = from_a[i].powi(2) + from_b[i].powi(2);
        assert!((power - 1.0).abs() < 1e-4, "frame {i}: power {power}");
    }
    // Outside the overlap each item plays alone and at full level.
    assert!(approx(from_a[20_000], 1.0) && approx(from_b[20_000], 0.0));
    assert!(approx(from_b[90_000], 1.0) && approx(from_a[90_000], 0.0));
    // The middle of the overlap is -3 dB on each side.
    assert!((from_a[45_600] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
}

#[test]
fn a_linear_overlap_keeps_the_amplitude_constant() {
    let (from_a, from_b) = (overlapped(1.0, 0.0, FadeShape::Linear), overlapped(0.0, 1.0, FadeShape::Linear));
    for i in (43_300..48_000).step_by(37) {
        assert!((from_a[i] + from_b[i] - 1.0).abs() < 1e-4, "frame {i}");
    }
}

#[test]
fn items_that_do_not_overlap_play_as_they_always_did() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 1.0, 0.0));
    rig.item(lane, Item::new(source, 1.5, 1.0, 0.0));
    let (left, _) = rig.render(48_000, 0.0, 3.0);
    assert!(left[200..47_800].iter().all(|v| approx(*v, 1.0)));
    assert!(left[48_200..71_800].iter().all(|v| *v == 0.0));
    assert!(left[72_200..119_800].iter().all(|v| approx(*v, 1.0)));
}

#[test]
fn a_split_sounds_the_same_as_the_item_it_was_cut_from() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![tone(48_000, 441.7, 2.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    let whole = Item::new(source, 0.0, 2.0, 0.0);
    let (left, right) = whole.split_at(1.0001);
    let reference = {
        let mut other = Rig::new();
        let source = other.source(48_000, vec![tone(48_000, 441.7, 2.0)]);
        let (_, lane) = other.track(other.root(), |_| {});
        other.item(lane, Item::new(source, 0.0, 2.0, 0.0));
        other.render(48_000, 0.0, 2.0).0
    };
    rig.item(lane, left);
    rig.item(lane, right);
    let (cut, _) = rig.render(48_000, 0.0, 2.0);
    // The cut does not fall on a zero of the tone, and still nothing shows of it.
    assert!(cut.iter().zip(&reference).skip(200).take(95_600).all(|(a, b)| (a - b).abs() < 1e-4));
}

#[test]
fn a_cut_that_does_not_continue_the_source_gets_the_anti_click_ramp() {
    let mut rig = Rig::new();
    let source = rig.source(48_000, vec![dc(48_000, 1.0)]);
    let (_, lane) = rig.track(rig.root(), |_| {});
    rig.item(lane, Item::new(source, 0.0, 1.0, 0.0));
    // The second begins elsewhere in the source: a real edit, so its start is ramped.
    rig.item(lane, Item::new(source, 1.0, 1.0, 0.25));
    let (left, _) = rig.render(48_000, 0.0, 2.0);
    assert!(left[48_000] < 0.05 && left[48_000 + 72] > 0.99);
    assert!(left[47_999] < 0.05, "the end before it is ramped too");
}

/// Two tracks of constant 1.0 for 6 s; the first is recorded over from `from` to `until`.
fn recorded_over(from: f64, until: Option<f64>) -> (Vec<f32>, Vec<f32>) {
    let mut rig = Rig::new();
    let loud = rig.source(48_000, vec![dc(48_000, 6.0)]);
    let (a, lane_a) = rig.track(rig.root(), |_| {});
    let (_, lane_b) = rig.track(rig.root(), |p| p.pan = 1.0);
    rig.item(lane_a, Item::new(loud, 0.0, 6.0, 0.0));
    rig.item(lane_b, Item::new(loud, 0.0, 6.0, 0.0));
    let mutes = [moody_engine::RecordMute { track: a, from, until }];
    let plan = moody_engine::compile_with(&rig.project, &rig.media, 48_000.0, Quality::Offline, &mut rig.kernels, None, &mutes);
    let out = render(Arc::new(plan), 0.0, 6.0);
    (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
}

#[test]
fn a_track_recorded_over_is_silent_between_the_punch_points_and_the_other_track_plays_on() {
    let (l, r) = recorded_over(2.0, Some(4.0));
    let at = |secs: f64| (secs * 48_000.0) as usize;
    // The second track is panned right: the left channel is the first track alone.
    for (secs, level) in [(1.0, 1.0), (1.98, 1.0), (2.02, 0.0), (3.0, 0.0), (3.98, 0.0), (4.02, 1.0), (5.5, 1.0)] {
        assert!(approx(l[at(secs)], level), "at {secs} s the level is {}, not {level}", l[at(secs)]);
    }
    // The right channel has both: the other track is 1.0 all through.
    assert!(approx(r[at(3.0)], 1.0) && approx(r[at(1.0)], 2.0) && approx(r[at(5.0)], 2.0), "the other track is untouched");
    // The cut is a fade of the length of a comp crossfade, not a step.
    let step = l[at(0.5)..at(5.5)].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 0.01, "a jump of {step}");
}

#[test]
fn an_open_ended_record_mute_is_silent_to_the_end() {
    let (l, r) = recorded_over(2.0, None);
    let at = |secs: f64| (secs * 48_000.0) as usize;
    assert!(approx(l[at(1.0)], 1.0) && approx(l[at(2.5)], 0.0) && approx(l[at(5.9)], 0.0));
    assert!(approx(r[at(5.9)], 1.0));
}
