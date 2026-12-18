//! Anticipative processing (ARCHITECTURE §7, stage 4): the tracks nothing live reaches are
//! rendered ahead into rings, and what the simulated device plays is what it plays with
//! every track live, to the bit, through a loop, a route, a seek and an edit of what follows
//! the rings; an edit of what is rendered is heard within the horizon. A track armed while
//! playing goes live without a gap, and a renderer that gets no time leaves its tracks
//! silent, counts the misses and holds nothing up. Every block of both runs under the
//! no-allocation check (`main.rs`): on the stepped device the renderer runs in the callback.

use crate::parallel::Song;
use moody_engine::sim::{BUFFER, RATE};
use moody_engine::{Engine, StopMode, Threads};
use moody_model::*;
use std::time::Instant;

const HORIZON_MS: u32 = 200;

fn engine(song: &Song, ms: u32) -> Engine {
    let mut engine = song.engine(Threads::ONE);
    engine.set_anticipate(ms);
    assert_eq!(engine.anticipate(), ms);
    engine
}

/// The first interleaved sample where `a` and `b` differ.
fn first_difference(a: &[f32], b: &[f32]) -> Option<usize> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).position(|(x, y)| x.to_bits() != y.to_bits())
}

fn loudest(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// What both engines play for `script`, without anticipation and with it, and the misses.
fn both(song: &Song, script: impl Fn(&mut Engine) -> Vec<f32>) -> (Vec<f32>, Vec<f32>) {
    let live = script(&mut engine(song, 0));
    let mut ahead = engine(song, HORIZON_MS);
    let heard = script(&mut ahead);
    assert_eq!(ahead.load().misses, 0, "the renderer kept up");
    assert!(ahead.load().ahead > 0.0, "tracks were rendered ahead");
    assert!(loudest(&live) > 0.05, "something plays");
    (live, heard)
}

#[test]
fn playback_rendered_ahead_is_playback_live_to_the_bit_through_a_loop_and_a_seek() {
    let song = Song::new(4);
    let (live, ahead) = both(&song, |e| {
        e.set_loop(Some((0.4, 1.1)));
        e.play();
        let mut heard = e.advance_heard(1.7);
        e.seek(0.2);
        heard.extend(e.advance_heard(1.2));
        heard
    });
    assert_eq!(first_difference(&live, &ahead), None);
}

#[test]
fn playback_rendered_ahead_is_playback_live_to_the_bit_through_a_route() {
    let song = Song::new(4);
    let (live, ahead) = both(&song, |e| {
        e.set_route(Some(vec![(0.2, 0.7), (1.5, 2.0), (0.5, 0.9)]));
        e.seek(0.2);
        e.play();
        // The route plays 1.4 s and stops where the renderer stops too: what rings out
        // after is the same.
        e.advance_heard(3.0)
    });
    assert_eq!(first_difference(&live, &ahead), None);
}

#[test]
fn an_edit_after_the_rings_is_heard_at_once_and_one_before_them_within_the_horizon() {
    let song = Song::new(4);
    // Track 3 (the instrument) is rendered ahead: its fader follows the ring, its synth is in it.
    let faded = |p: &mut Project| p.tracks[3].props.gain_db = -9.0;
    let bypassed = |p: &mut Project| p.tracks[3].props.fx[0].bypass = true;
    let script = |fx_edit: bool| {
        let song = &song;
        move |e: &mut Engine| {
            e.play();
            let mut heard = e.advance_heard(0.6);
            let mut edited = song.project.clone();
            faded(&mut edited);
            e.set_project(&edited, &song.media);
            heard.extend(e.advance_heard(0.5));
            if fx_edit {
                bypassed(&mut edited);
                e.set_project(&edited, &song.media);
            }
            heard.extend(e.advance_heard(0.6));
            heard
        }
    };
    let (live, ahead) = both(&song, script(false));
    assert_eq!(first_difference(&live, &ahead), None, "a fader is after the ring");
    let (live, ahead_edited) = both(&song, script(true));
    let edit = 2 * (1.1 * RATE as f64).round() as usize;
    let differs = first_difference(&live, &ahead_edited).expect("an fx edited is heard later than live");
    assert!(differs >= edit, "the same up to the edit: {differs} < {edit}");
    // Against the same run without the edit: it is heard within the horizon (and a buffer).
    let heard = first_difference(&ahead, &ahead_edited).expect("the edit is heard");
    let most = edit + 2 * (HORIZON_MS as usize * RATE as usize / 1000 + BUFFER);
    assert!((edit..most).contains(&heard), "heard at {heard}, edited at {edit}");
}

/// Letting effects ring out, a stop is made by the renderer where it has got to, so that the
/// fx it ran ahead ring out from what was heard: the transport plays on to there, the
/// horizon at most, and from there it is a stop made live at that place, to the bit, tails
/// and all, until the graph rests.
#[test]
fn a_stop_letting_effects_ring_out_rings_out_as_one_made_live_where_the_renderer_made_it() {
    let song = Song::new(4);
    let secs = |frames: usize| frames as f64 / RATE as f64;
    let mut ahead = engine(&song, HORIZON_MS);
    ahead.set_stop_mode(StopMode::RingOut);
    ahead.play();
    let mut heard = ahead.advance_heard(1.0);
    ahead.stop();
    // The buffer in which it stood.
    let mut buffers = 0;
    while ahead.playing() {
        heard.extend(ahead.advance_heard(secs(BUFFER)));
        buffers += 1;
        assert!(buffers * BUFFER <= HORIZON_MS as usize * RATE as usize / 1000 + 2 * BUFFER, "stood within the horizon");
    }
    let played = RATE as usize + (buffers - 1) * BUFFER;
    let rest = 2 * RATE as usize - (heard.len() / 2 - RATE as usize);
    heard.extend(ahead.advance_heard(secs(rest)));
    assert_eq!(ahead.load().misses, 0, "the renderer kept up");

    let mut live = engine(&song, 0);
    live.play();
    let mut want = live.advance_heard(secs(played));
    live.stop();
    want.extend(live.advance_heard(secs(heard.len() / 2 - played)));
    assert_eq!(ahead.pos(), live.pos(), "both stand where the stop was heard");
    let tail = &want[2 * (played + RATE as usize / 10)..];
    assert!(loudest(tail) > 0.001, "something rings on: {}", loudest(tail));
    assert_eq!(first_difference(&want, &heard), None);
    // Long after, the graph rests, the tracks rendered ahead with it.
    ahead.advance(8.0);
    assert!(ahead.advance_heard(0.1).iter().all(|x| *x == 0.0), "the graph rests once the tails are gone");
}

/// By default a stop is heard at once, as without anticipation: the transport stands where
/// it was stopped, what the rings play fades out with the items, and the tails of the fx
/// rendered ahead are cut where live they ring out.
#[test]
fn a_stop_by_default_is_heard_at_once_and_cuts_the_tails_rendered_ahead() {
    let song = one_track();
    let secs = |frames: usize| frames as f64 / RATE as f64;
    let mut ahead = engine(&song, HORIZON_MS);
    assert_eq!(ahead.stop_mode(), StopMode::Instant);
    let mut live = engine(&song, 0);
    let mut heard = vec![];
    for e in [&mut live, &mut ahead] {
        e.play();
        let before = e.advance_heard(1.0);
        assert!(loudest(&before) > 0.05, "something plays");
        e.stop();
        e.advance(secs(BUFFER));
        assert!(!e.playing(), "stopped within the buffer");
        heard.push(e.advance_heard(0.5));
    }
    assert_eq!(ahead.pos(), live.pos(), "both stand where the stop was made");
    assert_eq!(ahead.load().misses, 0, "the renderer kept up");
    let [live, ahead] = &heard[..] else { unreachable!() };
    assert!(loudest(live) > 0.001, "live, the reverb rings on: {}", loudest(live));
    // Past the stop's fade of 10 ms.
    let faded = 2 * RATE as usize / 50;
    assert_eq!(loudest(&ahead[faded..]), 0.0, "rendered ahead, its tail is cut");
}

/// One track of noise through a reverb, so that what its fx hold matters.
fn one_track() -> Song {
    let mut song = Song::new(0);
    song.project.tracks.clear();
    let reverb = FxSlot::new(FxKind::builtin("reverb"));
    song.track(None, Some(0), |t| t.props.fx = vec![reverb]);
    song
}

#[test]
fn a_track_armed_while_playing_goes_live_without_a_gap() {
    let song = one_track();
    let (live, ahead) = both(&song, |e| {
        e.play();
        let mut heard = e.advance_heard(0.5);
        let mut armed = song.project.clone();
        armed.tracks[0].props.armed = true;
        e.set_project(&armed, &song.media);
        heard.extend(e.advance_heard(0.5));
        // Live by now: a renderer that gets no time takes nothing from it.
        e.starve_ahead(true);
        heard.extend(e.advance_heard(0.5));
        heard
    });
    assert_eq!(first_difference(&live, &ahead), None);
}

#[test]
fn a_starved_renderer_counts_misses_and_holds_nothing_up() {
    let song = one_track();
    let mut e = engine(&song, HORIZON_MS);
    e.starve_ahead(true);
    e.play();
    let starved = e.advance_heard(0.5);
    assert_eq!(starved.len(), 2 * RATE as usize / 2, "every buffer was played");
    assert_eq!(loudest(&starved), 0.0, "the track is silent while its ring is empty");
    assert!(e.playing(), "the start went ahead after a moment");
    let missed = e.load().misses;
    assert!(missed > 10, "{missed} misses");
    e.starve_ahead(false);
    let fed = e.advance_heard(0.5);
    assert!(loudest(&fed[fed.len() / 2..]) > 0.05, "it plays again once the renderer has time");
    let caught_up = e.load().misses;
    e.advance(0.3);
    assert_eq!(e.load().misses, caught_up, "no more misses once caught up");
}

/// Not a test of the result: what a callback of a heavy song at a 64-frame buffer costs with
/// every track live and with those it can rendered ahead, for the report. `cargo test -p
/// moody-engine --test it ahead::timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn timing() {
    let song = Song::new(60);
    for ms in [0, HORIZON_MS] {
        let mut e = engine(&song, ms);
        e.set_buffer(Some(64)).unwrap();
        e.play();
        e.advance(0.3);
        let (before, started) = (e.load(), Instant::now());
        e.advance(3.0);
        let (after, wall) = (e.load(), started.elapsed().as_secs_f64());
        let calls = (after.callbacks - before.callbacks) as f64;
        let rendering = after.ahead - before.ahead;
        let callback = (after.busy - before.busy - rendering) / calls;
        println!(
            "{ms} ms ahead: {:.1} µs a callback of 64 frames (worst {:.0} µs), {:.1} µs a callback's worth rendered ahead; {} misses; {:.2} s wall",
            callback * 1e6,
            after.worst * 1e6,
            rendering / calls * 1e6,
            after.misses,
            wall
        );
    }
}

/// A reverb switched out and back in on a track rendered ahead sounds as it does live: it
/// starts afresh on a signal that glides in with it, wherever the switch falls. It once
/// heard the sine come back mid-wave, as a step, and rang with it brightly: the horizon
/// moves the switch off the zero crossing where live it fell.
#[test]
fn a_reverb_switched_back_in_on_a_rendered_track_sounds_as_it_does_live() {
    use crate::hear::{mono, splatter_db};
    use crate::listen::{ABOVE, CLEAN, fx, set, sine};
    use crate::simulated::Doc;
    for gap in [0.5, 0.5023] {
        let mut most = vec![];
        for ms in [0, HORIZON_MS] {
            let mut doc = Doc::of(sine(3.0));
            let track = doc.track(None, true, |p| p.fx = vec![fx("reverb", &[("mix", 60.0)])]);
            let mut engine = doc.engine();
            engine.set_anticipate(ms);
            engine.play();
            engine.advance(0.5);
            set(&mut doc, &mut engine, track, |p| p.fx[0].bypass = true);
            engine.advance(gap);
            set(&mut doc, &mut engine, track, |p| p.fx[0].bypass = false);
            let x = mono(&engine.advance_heard(0.8));
            assert_eq!(engine.load().misses, 0, "the renderer kept up");
            assert_eq!(engine.load().ahead > 0.0, ms > 0, "the reverb was rendered ahead with anticipation");
            most.push(splatter_db(&x, RATE, ABOVE));
        }
        let [live, ahead] = most[..] else { unreachable!() };
        assert!(live < CLEAN && ahead < CLEAN, "switched back in after {gap} s: live {live:.1} dB, ahead {ahead:.1} dB");
    }
}

/// One track whose instrument holds a note from the start to 2 s.
fn one_held_note() -> Song {
    let mut song = Song::new(0);
    song.project.tracks.clear();
    let keys = song.track(None, None, |t| t.props.fx = vec![crate::midi::synth_slot()]);
    let lane = song.project.track(keys).unwrap().lanes[0].id;
    let clip = Clip::new(vec![Note::new(0, 4 * PPQ, 60, 100)], vec![]);
    Op::InsertItem { lane, item: Item::new_midi(clip, 0.0, 2.0) }.apply(&mut song.project).unwrap();
    song
}

/// A stop ends the notes an instrument has sounding, whoever runs it: live, rendered ahead
/// and stopped at once or rung out, or rendered ahead and taken live (its editor opened)
/// while playing. Nothing rings on, now or once the window plays it again.
#[test]
fn a_stop_ends_the_notes_of_an_instrument_rendered_ahead_or_live() {
    use std::sync::atomic::Ordering::Relaxed;
    let cases = [
        (0, StopMode::Instant, false),
        (HORIZON_MS, StopMode::Instant, false),
        (HORIZON_MS, StopMode::RingOut, false),
        (HORIZON_MS, StopMode::Instant, true),
        (HORIZON_MS, StopMode::RingOut, true),
    ];
    for (ms, mode, opened) in cases {
        let case = format!("{ms} ms, {mode:?}, editor opened while playing: {opened}");
        let song = one_held_note();
        let track = song.project.tracks[0].id;
        let mut e = engine(&song, ms);
        e.set_stop_mode(mode);
        e.play();
        e.advance(0.5);
        assert_eq!(song.heard.sounding.load(Relaxed), 1, "{case}: the note sounds");
        assert_eq!(e.load().ahead > 0.0, ms > 0, "{case}: rendered ahead with anticipation");
        if opened {
            e.set_live_tracks(vec![track]);
            e.advance(0.3);
            assert_eq!(song.heard.sounding.load(Relaxed), 1, "{case}: the note sounds on, live");
        }
        e.stop();
        e.advance(0.5);
        assert!(!e.playing(), "{case}");
        // The window plays the track while the transport stands: it is live from here on.
        e.set_live_tracks(vec![track]);
        e.advance(0.1);
        assert_eq!(song.heard.sounding.load(Relaxed), 0, "{case}: the stop ended the note");
        assert_eq!(loudest(&e.advance_heard(0.2)), 0.0, "{case}: nothing rings on");
    }
}
