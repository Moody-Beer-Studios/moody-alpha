//! Warped items as they are heard (D-10): an unwarped item, or one whose map only slips
//! it, sounds exactly as before; a stretched one keeps its pitch and its length; the
//! halves of a split play on into each other; a render from the middle is the whole's
//! middle; reversed, it is the forward render backwards; and two grouped tracks playing
//! one file in opposite polarity through the same map cancel to silence. Renders run the
//! processor, which aborts on any allocation (B-5).

use moody_engine::{Audio, Drive, Engine, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A tone with a click every 0.3 s, the same on every run.
fn material(rate: u32, secs: f64, hz: f64) -> Vec<f32> {
    let n = (rate as f64 * secs) as usize;
    let mut x = 0x2545_f491_u32;
    (0..n)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let t = i as f64 / rate as f64;
            let since = t % 0.3;
            let click = if since < 0.01 { (-since * 400.0).exp() * ((x as f64 / u32::MAX as f64) * 2.0 - 1.0) } else { 0.0 };
            (0.3 * (TAU * hz * t).sin() + 0.5 * click) as f32
        })
        .collect()
}

struct Song {
    project: Project,
    media: Media,
    source: SourceId,
    tracks: Vec<(TrackId, LaneId)>,
}

impl Song {
    /// `tracks` tracks and one source of `channels` channels at `rate`, 6 s long.
    fn new(rate: u32, channels: usize, tracks: usize) -> Self {
        let mut project = Project::new();
        let source = SourceId::new();
        let audio: Vec<Vec<f32>> = (0..channels).map(|c| material(rate, 6.0, 220.0 + 110.0 * c as f64)).collect();
        let frames = audio[0].len() as u64;
        Op::AddSource(Source { id: source, path: String::new(), hash: String::new(), rate, channels: channels as u16, frames })
            .apply(&mut project)
            .unwrap();
        let mut media = Media::new();
        media.insert(source, Audio::new(rate, audio));
        let mut ids = Vec::new();
        for n in 0..tracks {
            let track = Track::new(format!("T{n}"));
            ids.push((track.id, track.lanes[0].id));
            let slot = TrackSlot { parent: Parent::Root, index: n };
            Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
        }
        Self { project, media, source, tracks: ids }
    }

    fn put(&mut self, track: usize, item: Item) {
        Op::InsertItem { lane: self.tracks[track].1, item }.apply(&mut self.project).unwrap();
    }

    fn set(&mut self, item: Item) {
        Op::SetItem(item).apply(&mut self.project).unwrap();
    }

    /// Left and right of an offline render from `from` to `to` at 48 kHz.
    fn render(&self, from: f64, to: f64) -> (Vec<f32>, Vec<f32>) {
        let plan = compile(&self.project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        let out = render(Arc::new(plan), from, to);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }
}

/// An item 3 s long from 1 s on, playing the source from 0.5 s through markers that put
/// what was at 1.5 s at 1.2 s (faster, then slower).
fn warped(source: SourceId) -> Item {
    let mut item = Item::new(source, 1.0, 3.0, 0.5);
    item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 1.2, src: 1.5 }, WarpMarker { at: 3.5, src: 3.5 }]);
    item
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

#[test]
fn an_item_whose_map_does_not_stretch_sounds_exactly_as_before() {
    let mut song = Song::new(RATE, 2, 1);
    let item = Item::new(song.source, 1.0, 3.0, 0.5);
    song.put(0, item.clone());
    let before = song.render(0.0, 5.0);
    // Markers on the unwarped line: nothing is stretched.
    let mut on_line = item.clone();
    on_line.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 2.0, src: 2.0 }]);
    song.set(on_line);
    assert_eq!(song.render(0.0, 5.0), before);
    // A map that only slips is the slip, to the bit.
    let mut slipped = item.clone();
    slipped.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.7 }, WarpMarker { at: 2.0, src: 2.2 }]);
    song.set(slipped);
    let mut slip = item.clone();
    slip.content = Content::Audio { source: song.source, offset: 0.7 };
    let heard = song.render(0.0, 5.0);
    song.set(slip);
    assert_eq!(heard, song.render(0.0, 5.0));
}

/// The frequency of a steady tone, from its rising zero crossings.
fn frequency(x: &[f32]) -> f64 {
    let ups: Vec<f64> = (1..x.len())
        .filter(|i| x[i - 1] < 0.0 && x[*i] >= 0.0)
        .map(|i| i as f64 - 1.0 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    (ups.len() - 1) as f64 * RATE as f64 / (ups[ups.len() - 1] - ups[0])
}

#[test]
fn a_stretched_tone_keeps_its_pitch_on_the_source_rate_and_resampled() {
    for rate in [RATE, 44_100] {
        let mut song = Song::new(rate, 1, 1);
        // A plain tone, no clicks: 2 s of it heard over 3 s.
        let tone: Vec<f32> =
            (0..rate as usize * 6).map(|i| (0.5 * (TAU * 440.0 * i as f64 / rate as f64).sin()) as f32).collect();
        song.media.insert(song.source, Audio::new(rate, vec![tone]));
        let mut item = Item::new(song.source, 1.0, 3.0, 0.5);
        item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 3.5, src: 2.5 }]);
        song.put(0, item);
        let (left, _) = song.render(0.0, 5.0);
        let f = frequency(&left[(1.2 * RATE as f64) as usize..(3.8 * RATE as f64) as usize]);
        assert!((f / 440.0 - 1.0).abs() < 0.002, "{rate}: {f}");
        // Silent outside the item, sounding to its end.
        assert!(left[..(0.99 * RATE as f64) as usize].iter().all(|v| *v == 0.0));
        assert!(left[(3.9 * RATE as f64) as usize..(3.99 * RATE as f64) as usize].iter().any(|v| v.abs() > 0.3));
        assert!(left[(4.01 * RATE as f64) as usize..].iter().all(|v| *v == 0.0));
    }
}

#[test]
fn the_halves_of_a_split_warped_item_play_as_the_whole_did() {
    let mut song = Song::new(RATE, 2, 1);
    let item = warped(song.source);
    song.put(0, item.clone());
    let whole = song.render(0.0, 5.0);
    let (left, right) = item.split_at(2.345);
    song.set(left);
    song.put(0, right);
    let split = song.render(0.0, 5.0);
    assert_eq!(worst(&whole.0, &split.0), 0.0);
    assert_eq!(worst(&whole.1, &split.1), 0.0);
}

#[test]
fn a_render_from_the_middle_hears_what_the_whole_render_does_there() {
    let mut song = Song::new(RATE, 2, 1);
    song.put(0, warped(song.source));
    let whole = song.render(0.0, 5.0);
    // On a frame of the song, as a render from a place starts.
    let from = 97_781.0 / RATE as f64;
    let part = song.render(from, 5.0);
    let skip = (from * RATE as f64).round() as usize;
    assert_eq!(worst(&whole.0[skip..skip + part.0.len() - 1], &part.0[..part.0.len() - 1]), 0.0);
}

#[test]
fn a_reversed_warped_item_is_its_forward_render_backwards() {
    let mut song = Song::new(RATE, 1, 1);
    let item = warped(song.source);
    song.put(0, item.clone());
    let forward = song.render(1.0, 4.0).0;
    song.set(Item { reversed: true, ..item });
    let backward = song.render(1.0, 4.0).0;
    let n = forward.len();
    let edge = 96;
    let error = (edge..n - edge).map(|i| (forward[i] - backward[n - 1 - i]).abs()).fold(0.0, f32::max);
    assert_eq!(error, 0.0);
}

#[test]
fn two_grouped_tracks_through_one_map_in_opposite_polarity_cancel() {
    let mut song = Song::new(RATE, 1, 2);
    let (a, b) = (song.tracks[0].0, song.tracks[1].0);
    song.project.props.groups = vec![EditGroup::new("Kit", vec![a, b])];
    let item = warped(song.source);
    song.put(0, item.clone());
    song.put(1, Item { id: ItemId::new(), ..item });
    song.project.tracks[1].props.phase = true;
    let (l, r) = song.render(0.0, 5.0);
    let loudest = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(loudest, 0.0);
    // While one sample of slip on one of them is loud.
    let mut slipped = song.project.tracks[1].lanes[0].items[0].clone();
    slipped.content = Content::Audio { source: song.source, offset: 0.5 + 1.0 / RATE as f64 };
    slipped.warp = slipped.warp.shifted(1.0 / RATE as f64);
    song.set(slipped);
    let (l, _) = song.render(0.0, 5.0);
    assert!(l.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.01);
}

/// A 440 Hz tone, 6 s of it, as the song's source at `rate`.
fn tone(song: &mut Song, rate: u32) {
    let tone: Vec<f32> = (0..rate as usize * 6).map(|i| (0.5 * (TAU * 440.0 * i as f64 / rate as f64).sin()) as f32).collect();
    song.media.insert(song.source, Audio::new(rate, vec![tone]));
}

#[test]
fn a_varispeed_item_plays_its_pitch_at_its_speed() {
    for rate in [RATE, 44_100] {
        let mut song = Song::new(rate, 1, 1);
        tone(&mut song, rate);
        // 2 s of source over 3 s, then 1 s of it over half a second: two thirds of the
        // speed, then twice.
        let mut item = Item::new(song.source, 1.0, 3.5, 0.5);
        item.warp =
            Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 3.5, src: 2.5 }, WarpMarker { at: 4.0, src: 3.5 }]);
        item.varispeed = true;
        song.put(0, item);
        let (l, _) = song.render(0.0, 5.0);
        let at = |from: f64, to: f64| frequency(&l[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
        assert!((at(1.2, 3.8) - 440.0 * 2.0 / 3.0).abs() < 0.05, "{rate}: slowed, {} Hz", at(1.2, 3.8));
        assert!((at(4.05, 4.45) - 880.0).abs() < 0.2, "{rate}: sped up, {} Hz", at(4.05, 4.45));
        // As loud as it was: a sine's peak.
        let peak = l[(1.5 * RATE as f64) as usize..(3.5 * RATE as f64) as usize].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 0.01, "{rate}: peak {peak}");
        // And without a step where the speed changes: no sample jumps further than the
        // faster tone's steepest slope.
        let seam = (4.0 * RATE as f64) as usize;
        let steepest = 0.5 * TAU * 880.0 / RATE as f64;
        assert!(
            l[seam - 50..seam + 50].windows(2).all(|w| (w[1] - w[0]).abs() < steepest as f32 * 1.1),
            "{rate}: a step at the seam"
        );
    }
}

#[test]
fn a_varispeed_item_played_faster_does_not_alias() {
    let mut song = Song::new(RATE, 1, 1);
    // 9 kHz played four times as fast would be 36 kHz: above what 48 kHz holds, so silence,
    // not the 12 kHz it would fold to.
    let high: Vec<f32> = (0..RATE as usize * 6).map(|i| (0.5 * (TAU * 9_000.0 * i as f64 / RATE as f64).sin()) as f32).collect();
    song.media.insert(song.source, Audio::new(RATE, vec![high]));
    let mut item = Item::new(song.source, 1.0, 1.0, 0.5);
    item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 1.5, src: 4.5 }]);
    item.varispeed = true;
    song.put(0, item);
    let (l, _) = song.render(1.2, 1.8);
    let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak < 0.001, "the folded tone is heard at {peak}");
}

#[test]
fn a_reversed_varispeed_item_is_its_forward_render_backwards() {
    let mut song = Song::new(RATE, 1, 1);
    let mut item = warped(song.source);
    item.varispeed = true;
    song.put(0, item.clone());
    let forward = song.render(1.0, 4.0).0;
    song.set(Item { reversed: true, ..item });
    let backward = song.render(1.0, 4.0).0;
    // Away from the edges, where the ramps against clicks are.
    let (n, edge) = (forward.len(), 96);
    let error = (edge..n - edge).map(|i| (forward[i] - backward[n - 1 - i]).abs()).fold(0.0, f32::max);
    assert!(error < 1e-4, "{error}");
    assert!(forward.iter().any(|x| x.abs() > 0.1));
}

#[test]
fn varispeed_without_a_stretch_is_the_item_as_it_was() {
    let mut song = Song::new(RATE, 2, 1);
    let mut item = Item::new(song.source, 1.0, 3.0, 0.5);
    song.put(0, item.clone());
    let before = song.render(0.0, 5.0);
    item.varispeed = true;
    song.set(item);
    assert_eq!(song.render(0.0, 5.0), before);
}

/// The item `tone`'s 440 Hz played from 1 s for 3 s, transposed by `semitones`.
fn transposed(song: &Song, semitones: f64) -> Item {
    let mut item = Item::new(song.source, 1.0, 3.0, 0.5);
    item.transpose = semitones;
    item
}

#[test]
fn a_transposed_tone_sounds_at_its_new_pitch_and_keeps_its_length_on_the_source_rate_and_resampled() {
    for rate in [RATE, 44_100] {
        for semitones in [7.0, -5.0, 12.0, 0.25] {
            let mut song = Song::new(rate, 1, 1);
            tone(&mut song, rate);
            song.put(0, transposed(&song, semitones));
            let (l, _) = song.render(0.0, 5.0);
            let f = frequency(&l[(1.2 * RATE as f64) as usize..(3.8 * RATE as f64) as usize]);
            let want = 440.0 * (semitones / 12.0f64).exp2();
            assert!((f / want - 1.0).abs() < 0.002, "{rate}, {semitones}: {f} Hz for {want}");
            // Silent outside the item, sounding to its end.
            assert!(l[..(0.99 * RATE as f64) as usize].iter().all(|v| *v == 0.0), "{rate}, {semitones}");
            assert!(l[(3.9 * RATE as f64) as usize..(3.99 * RATE as f64) as usize].iter().any(|v| v.abs() > 0.3));
            assert!(l[(4.01 * RATE as f64) as usize..].iter().all(|v| *v == 0.0), "{rate}, {semitones}");
        }
    }
}

#[test]
fn a_transposed_warped_item_keeps_its_markers_and_moves_its_pitch() {
    let mut song = Song::new(RATE, 1, 1);
    tone(&mut song, RATE);
    // 2 s of source over 3 s, a fifth up.
    let mut item = transposed(&song, 7.0);
    item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 3.5, src: 2.5 }]);
    song.put(0, item);
    let (l, _) = song.render(0.0, 5.0);
    let f = frequency(&l[(1.2 * RATE as f64) as usize..(3.8 * RATE as f64) as usize]);
    let want = 440.0 * (7.0f64 / 12.0).exp2();
    assert!((f / want - 1.0).abs() < 0.002, "{f} Hz for {want}");
    assert!(l[(4.01 * RATE as f64) as usize..].iter().all(|v| *v == 0.0));
}

#[test]
fn a_tone_transposed_above_what_the_rate_holds_is_filtered_not_folded() {
    let mut song = Song::new(RATE, 1, 1);
    // 9 kHz two octaves up would be 36 kHz: silence at 48 kHz, not the 12 kHz it folds to.
    let high: Vec<f32> = (0..RATE as usize * 6).map(|i| (0.5 * (TAU * 9_000.0 * i as f64 / RATE as f64).sin()) as f32).collect();
    song.media.insert(song.source, Audio::new(RATE, vec![high]));
    song.put(0, transposed(&song, 24.0));
    let (l, _) = song.render(1.5, 3.5);
    let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak < 0.002, "the folded tone is heard at {peak}");
}

#[test]
fn a_transposed_item_renders_from_the_middle_as_the_whole_and_its_halves_as_it() {
    let mut song = Song::new(RATE, 2, 1);
    let item = transposed(&song, 3.0);
    song.put(0, item.clone());
    let whole = song.render(0.0, 5.0);
    let from = 97_781.0 / RATE as f64;
    let part = song.render(from, 5.0);
    let skip = (from * RATE as f64).round() as usize;
    // Read between frames, through the resampler: alike to a float's last bit, as a
    // resampled item is wherever its blocks start.
    let error = worst(&whole.0[skip..skip + part.0.len() - 1], &part.0[..part.0.len() - 1]);
    assert!(error < 1e-6, "{error}");
    let (left, right) = item.split_at(2.345);
    song.set(left);
    song.put(0, right);
    let split = song.render(0.0, 5.0);
    assert!(worst(&whole.0, &split.0) < 1e-6, "{}", worst(&whole.0, &split.0));
}

#[test]
fn a_reversed_transposed_item_is_its_forward_render_backwards() {
    let mut song = Song::new(RATE, 1, 1);
    let item = transposed(&song, -4.0);
    song.put(0, item.clone());
    let forward = song.render(1.0, 4.0).0;
    song.set(Item { reversed: true, ..item });
    let backward = song.render(1.0, 4.0).0;
    let (n, edge) = (forward.len(), 96);
    let error = (edge..n - edge).map(|i| (forward[i] - backward[n - 1 - i]).abs()).fold(0.0, f32::max);
    assert!(error < 1e-4, "{error}");
    assert!(forward.iter().any(|x| x.abs() > 0.1));
}

#[test]
fn a_transposed_varispeed_item_keeps_its_length_and_plays_the_transpose_not_the_speed() {
    let mut song = Song::new(RATE, 1, 1);
    tone(&mut song, RATE);
    let mut item = transposed(&song, 2.0);
    item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 3.5, src: 2.5 }]);
    item.varispeed = true;
    song.put(0, item);
    let (l, _) = song.render(0.0, 5.0);
    let f = frequency(&l[(1.2 * RATE as f64) as usize..(3.8 * RATE as f64) as usize]);
    let want = 440.0 * (2.0f64 / 12.0).exp2();
    assert!((f / want - 1.0).abs() < 0.002, "{f} Hz for {want}");
}

/// An engine on the stepped simulated device playing `song` from 1.5 s, inside the warped
/// item; its stretches planned on a thread of their own when `background`.
fn playing(song: &Song, background: bool) -> Engine {
    let mut engine = Engine::simulated(Drive::Stepped);
    if background {
        engine.plan_in_background();
    }
    engine.set_project(&song.project, &song.media);
    engine.open().unwrap();
    engine.seek(1.5);
    engine.play();
    engine
}

/// Ticks until the stretches asked for are planned and played.
fn planned(engine: &mut Engine) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while engine.planning() {
        assert!(std::time::Instant::now() < until, "the stretch was never planned");
        engine.tick();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    engine.tick();
}

fn loudest(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

#[test]
fn a_stretch_planned_in_the_background_is_silent_until_it_is_in_and_then_plays_as_one_planned_at_once() {
    let mut song = Song::new(RATE, 2, 1);
    song.put(0, warped(song.source));
    let mut at_once = playing(&song, false);
    let mut later = playing(&song, true);
    assert!(later.planning(), "the compile asked for the plan and did not wait for it");
    let early = later.advance_heard(0.2);
    assert_eq!(loudest(&early), 0.0, "nothing is heard of the item before its plan is in");
    assert!(loudest(&at_once.advance_heard(0.2)) > 0.1);
    planned(&mut later);
    at_once.tick();
    for engine in [&mut at_once, &mut later] {
        engine.seek(2.0);
    }
    let (want, got) = (at_once.advance_heard(0.5), later.advance_heard(0.5));
    assert!(loudest(&want) > 0.1);
    assert!(worst(&want, &got) < 1e-6, "differs by {}", worst(&want, &got));
}

#[test]
fn a_map_changed_while_its_stretch_is_planned_plays_the_old_plan_meanwhile_and_the_last_map_in_the_end() {
    let mut song = Song::new(RATE, 2, 1);
    let item = warped(song.source);
    song.put(0, item.clone());
    let mut later = playing(&song, true);
    planned(&mut later);
    // A marker dragged over several frames: a plan asked for at each.
    for (n, src) in [1.4, 1.3, 1.25, 1.1].into_iter().enumerate() {
        let mut moved = item.clone();
        moved.warp.0[1].src = src;
        song.set(moved);
        later.set_project(&song.project, &song.media);
        if n == 0 {
            later.seek(1.5);
            assert!(loudest(&later.advance_heard(0.2)) > 0.1, "the old plan plays while the new one is made");
        }
    }
    planned(&mut later);
    let mut at_once = playing(&song, false);
    for engine in [&mut at_once, &mut later] {
        engine.seek(2.0);
    }
    let (want, got) = (at_once.advance_heard(0.5), later.advance_heard(0.5));
    assert!(worst(&want, &got) < 1e-6, "differs by {}", worst(&want, &got));
}

const MODES: [StretchMode; 2] = [StretchMode::Voice, StretchMode::Chords];

/// `warped`, but slower throughout, stretched as `mode`, its hits far enough apart that a
/// chord's long frames fit between some.
fn held(song: &mut Song, mode: StretchMode) -> Item {
    let rate = song.media.get(song.source).unwrap().rate;
    let tone = |hz: f64| {
        let frame = move |i: usize| {
            let t = i as f64 / rate as f64;
            // Struck once a second.
            let since = (t + 0.3) % 1.0;
            ((TAU * hz * t).sin() * 0.4 * (-since * 2.0).exp() * (since * 500.0).min(1.0)) as f32
        };
        (0..rate as usize * 6).map(frame).collect::<Vec<f32>>()
    };
    let channels = song.media.get(song.source).unwrap().channels.len();
    let audio = (0..channels).map(|c| tone(220.0 + 110.0 * c as f64)).collect();
    song.media.insert(song.source, Audio::new(rate, audio));
    let mut item = Item::new(song.source, 1.0, 3.0, 0.5);
    item.warp = Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: 2.0, src: 1.6 }, WarpMarker { at: 4.0, src: 3.0 }]);
    item.stretch_mode = mode;
    item
}

#[test]
fn a_mode_changes_how_a_stretched_item_sounds_and_nothing_of_one_that_is_not_stretched() {
    for mode in MODES {
        let mut song = Song::new(RATE, 2, 1);
        let item = held(&mut song, mode);
        song.put(0, item.clone());
        let as_mode = song.render(0.0, 5.0).0;
        song.set(Item { stretch_mode: StretchMode::General, ..item.clone() });
        assert!(worst(&as_mode, &song.render(0.0, 5.0).0) > 0.01, "{mode:?}");
        for unstretched in [Item { warp: Warp::default(), ..item.clone() }, Item { varispeed: true, ..item }] {
            song.set(unstretched.clone());
            let heard = song.render(0.0, 5.0);
            song.set(Item { stretch_mode: StretchMode::General, ..unstretched });
            assert_eq!(heard, song.render(0.0, 5.0), "{mode:?}");
        }
    }
}

#[test]
fn a_tone_stretched_as_a_voice_or_chords_keeps_its_pitch_on_the_source_rate_and_resampled() {
    for (mode, rate) in MODES.into_iter().flat_map(|m| [(m, RATE), (m, 44_100)]) {
        let mut song = Song::new(rate, 1, 1);
        let tone = (0..rate as usize * 6).map(|i| (0.5 * (TAU * 440.0 * i as f64 / rate as f64).sin()) as f32).collect();
        song.media.insert(song.source, Audio::new(rate, vec![tone]));
        let mut item = Item::new(song.source, 1.0, 3.0, 0.5);
        item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 3.5, src: 2.5 }]);
        item.stretch_mode = mode;
        song.put(0, item.clone());
        let at = |t: f64| (t * RATE as f64) as usize;
        let left = song.render(0.0, 5.0).0;
        let f = frequency(&left[at(1.2)..at(3.8)]);
        assert!((f / 440.0 - 1.0).abs() < 0.001, "{mode:?}, {rate}: {f}");
        assert!(left[..at(0.99)].iter().chain(&left[at(4.01)..]).all(|v| *v == 0.0));
        assert!(left[at(3.9)..at(3.99)].iter().any(|v| v.abs() > 0.3));
        // Transposed as well, over the same length.
        song.set(Item { transpose: 7.0, ..item });
        let f = frequency(&song.render(0.0, 5.0).0[at(1.2)..at(3.8)]);
        assert!((f / 440.0 / 2f64.powf(7.0 / 12.0) - 1.0).abs() < 0.001, "{mode:?}, {rate}, a fifth up: {f}");
    }
}

#[test]
fn an_item_stretched_as_a_voice_or_chords_plays_split_from_the_middle_and_reversed_as_it_does_whole() {
    for mode in MODES {
        let mut song = Song::new(RATE, 2, 1);
        let item = held(&mut song, mode);
        song.put(0, item.clone());
        let whole = song.render(0.0, 5.0);
        let from = 97_781;
        let part = song.render(from as f64 / RATE as f64, 5.0).0;
        assert_eq!(worst(&whole.0[from..from + part.len() - 1], &part[..part.len() - 1]), 0.0, "{mode:?}");
        song.set(Item { reversed: true, ..item.clone() });
        let mut backward = song.render(1.0, 4.0).0;
        backward.reverse();
        let forward = &whole.0[RATE as usize..4 * RATE as usize];
        assert_eq!(worst(&forward[96..forward.len() - 96], &backward[96..]), 0.0, "{mode:?}");
        let (left, right) = item.split_at(2.345);
        song.set(left);
        song.put(0, right);
        let split = song.render(0.0, 5.0);
        assert_eq!((worst(&whole.0, &split.0), worst(&whole.1, &split.1)), (0.0, 0.0), "{mode:?}");
    }
}

#[test]
fn grouped_tracks_stretched_as_a_voice_or_chords_in_opposite_polarity_cancel() {
    for mode in MODES {
        let mut song = Song::new(RATE, 1, 2);
        let (a, b) = (song.tracks[0].0, song.tracks[1].0);
        song.project.props.groups = vec![EditGroup::new("Kit", vec![a, b])];
        let item = held(&mut song, mode);
        song.put(0, item.clone());
        assert!(loudest(&song.render(0.0, 5.0).0) > 0.1);
        song.put(1, Item { id: ItemId::new(), ..item });
        song.project.tracks[1].props.phase = true;
        assert_eq!(loudest(&song.render(0.0, 5.0).0), 0.0, "{mode:?}");
    }
}

/// The two parts of what is stretched ahead play on from the whole's sound: no part is
/// silent while its own would be made.
#[test]
fn an_item_split_while_it_plays_stretched_as_a_voice_has_nothing_left_to_make() {
    let mut song = Song::new(RATE, 2, 1);
    let item = held(&mut song, StretchMode::Voice);
    song.put(0, item.clone());
    let mut engine = playing(&song, true);
    planned(&mut engine);
    let whole = engine.advance_heard(1.5);
    let (left, right) = item.split_at(2.345);
    song.set(left);
    song.put(0, Item { len: right.len - 0.2, ..right });
    engine.set_project(&song.project, &song.media);
    assert!(!engine.planning());
    engine.seek(1.5);
    let split = engine.advance_heard(1.5);
    assert!(loudest(&whole) > 0.1);
    // A seek fades the sound in.
    let from = RATE as usize / 5;
    assert!(worst(&whole[from..], &split[from..]) < 1e-6, "differs by {}", worst(&whole[from..], &split[from..]));
}
