//! The listening pack: short stretches of what the engine plays in cases that ears should
//! judge, each written as a WAV with its picture (`hear.rs`) into
//! `target/tmp/listen/<test>/`, and each made of a sound whose outcome can be told
//! beforehand, so that the test asserts it too. A steady sine has nothing far above its
//! pitch: what a mute, a fader or a bypass puts there is a click.
//!
//! To listen: `cargo test -p moody-engine --test it listen::` and open the folders.

use crate::hear::{hear, mono, rms_db, splatter_db};
use crate::simulated::Doc;
use moody_engine::Engine;
use moody_engine::sim::RATE;
use moody_model::*;

const HZ: f64 = 220.0;
/// Above this a 220 Hz sine has nothing: what is there is a click's.
pub(crate) const ABOVE: f64 = 2000.0;
/// The most a glide of 10 ms leaves up there, and the least a hard cut does, dB.
pub(crate) const CLEAN: f64 = -70.0;
const CLICK: f64 = -55.0;

pub(crate) fn sine(secs: f64) -> Vec<f32> {
    (0..(secs * RATE as f64) as usize).map(|i| 0.5 * (std::f64::consts::TAU * HZ * i as f64 / RATE as f64).sin() as f32).collect()
}

/// A note every half second: a sine that dies away in a tenth of one.
fn plucks(secs: f64) -> Vec<f32> {
    let every = RATE as usize / 2;
    sine(secs).into_iter().enumerate().map(|(i, s)| s * (-((i % every) as f32) / (0.1 * RATE as f32)).exp()).collect()
}

pub(crate) fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

/// Changes a track's properties as an edit by hand does, while the engine runs.
pub(crate) fn set(doc: &mut Doc, engine: &mut Engine, track: TrackId, change: impl FnOnce(&mut TrackProps)) {
    let mut props = doc.project.track(track).unwrap().props.clone();
    change(&mut props);
    Op::SetTrack { id: track, props }.apply(&mut doc.project).unwrap();
    engine.set_project(&doc.project, &doc.media);
}

/// An edit made by hand while it plays.
type Step = Box<dyn FnOnce(&mut Doc, &mut Engine)>;

/// Half a second of playing after each of `steps`, and before the first.
fn play(doc: &mut Doc, engine: &mut Engine, steps: Vec<Step>) -> Vec<f32> {
    engine.play();
    let mut heard = engine.advance_heard(0.5);
    for step in steps {
        step(doc, engine);
        heard.extend(engine.advance_heard(0.5));
    }
    heard
}

#[test]
fn a_mute_by_hand_fades_out_and_in_where_a_hard_cut_clicks() {
    let mut doc = Doc::of(sine(3.0));
    let track = doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    let heard = play(
        &mut doc,
        &mut engine,
        vec![
            Box::new(move |d, e| set(d, e, track, |p| p.mute = true)),
            Box::new(move |d, e| set(d, e, track, |p| p.mute = false)),
        ],
    );
    hear("listen-mute", "mute", &heard, RATE);
    let x = mono(&heard);
    assert!(splatter_db(&x, RATE, ABOVE) < CLEAN, "the mute clicks: {:.1} dB", splatter_db(&x, RATE, ABOVE));
    assert!(x[RATE as usize * 9 / 10..RATE as usize].iter().all(|s| *s == 0.0), "muted, it is silent");

    // The same with the level switched at once, to hear and to see what was avoided, and
    // to know that the measure tells the two apart.
    let hard: Vec<f32> =
        sine(1.5).iter().enumerate().flat_map(|(i, s)| [if (24_100..48_100).contains(&i) { 0.0 } else { *s }; 2]).collect();
    hear("listen-mute", "mute-as-a-hard-cut", &hard, RATE);
    assert!(splatter_db(&mono(&hard), RATE, ABOVE) > CLICK, "{:.1} dB", splatter_db(&mono(&hard), RATE, ABOVE));
}

#[test]
fn a_solo_by_hand_fades_the_other_tracks_out_and_in() {
    let mut doc = Doc::of(sine(3.0));
    let _left = doc.track(None, true, |p| p.pan = -1.0);
    let right = doc.track(None, true, |p| p.pan = 1.0);
    let mut engine = doc.engine();
    let heard = play(
        &mut doc,
        &mut engine,
        vec![
            Box::new(move |d, e| set(d, e, right, |p| p.solo = true)),
            Box::new(move |d, e| set(d, e, right, |p| p.solo = false)),
        ],
    );
    hear("listen-solo", "solo-of-the-right-track", &heard, RATE);
    let left: Vec<f32> = heard.iter().step_by(2).copied().collect();
    assert!(splatter_db(&left, RATE, ABOVE) < CLEAN, "the solo clicks: {:.1} dB", splatter_db(&left, RATE, ABOVE));
    assert!(left[RATE as usize * 9 / 10..RATE as usize].iter().all(|s| *s == 0.0), "the other track is silent under the solo");
}

#[test]
fn a_fader_a_pan_and_the_master_moved_by_hand_do_not_click() {
    let mut doc = Doc::of(sine(4.0));
    let track = doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    let heard = play(
        &mut doc,
        &mut engine,
        vec![
            Box::new(move |d, e| set(d, e, track, |p| p.gain_db = -12.0)),
            Box::new(move |d, e| set(d, e, track, |p| p.pan = -1.0)),
            Box::new(move |d, e| set(d, e, track, |p| (p.gain_db, p.pan) = (0.0, 0.0))),
            Box::new(|d, e| {
                d.project.props.master.gain_db = -12.0;
                e.set_project(&d.project, &d.media);
            }),
        ],
    );
    hear("listen-fader", "fader-pan-and-master", &heard, RATE);
    for (side, x) in [
        ("left", heard.iter().step_by(2).copied().collect::<Vec<f32>>()),
        ("right", heard.iter().skip(1).step_by(2).copied().collect()),
    ] {
        assert!(splatter_db(&x, RATE, ABOVE) < CLEAN, "{side} clicks: {:.1} dB", splatter_db(&x, RATE, ABOVE));
    }
}

#[test]
fn an_fx_bypassed_by_hand_is_crossfaded() {
    for (name, slot) in [("utility-at-minus-12", fx("utility", &[("gain", -12.0)])), ("reverb", fx("reverb", &[("mix", 60.0)]))] {
        let mut doc = Doc::of(sine(3.0));
        let track = doc.track(None, true, |p| p.fx = vec![slot]);
        let mut engine = doc.engine();
        let heard = play(
            &mut doc,
            &mut engine,
            vec![
                Box::new(move |d, e| set(d, e, track, |p| p.fx[0].bypass = true)),
                Box::new(move |d, e| set(d, e, track, |p| p.fx[0].bypass = false)),
            ],
        );
        hear("listen-bypass", &format!("bypass-{name}"), &heard, RATE);
        let x = mono(&heard);
        assert!(splatter_db(&x, RATE, ABOVE) < CLEAN, "bypassing the {name} clicks: {:.1} dB", splatter_db(&x, RATE, ABOVE));
    }
}

#[test]
fn a_whole_chain_bypassed_by_hand_is_crossfaded_and_plays_the_track_dry() {
    let mut doc = Doc::of(sine(3.0));
    let chain = vec![fx("utility", &[("gain", -12.0)]), fx("reverb", &[("mix", 60.0)])];
    let track = doc.track(None, true, |p| p.fx = chain);
    let mut engine = doc.engine();
    let heard = play(
        &mut doc,
        &mut engine,
        vec![
            Box::new(move |d, e| set(d, e, track, |p| p.fx_bypass = true)),
            Box::new(move |d, e| set(d, e, track, |p| p.fx_bypass = false)),
        ],
    );
    hear("listen-bypass", "bypass-chain", &heard, RATE);
    let x = mono(&heard);
    assert!(splatter_db(&x, RATE, ABOVE) < CLEAN, "bypassing the chain clicks: {:.1} dB", splatter_db(&x, RATE, ABOVE));
    // Once the glide is over, the sine as the item has it: a sine of 0.5 is −9 dB.
    let (dry, wet) = (rms_db(&x[RATE as usize * 3 / 4..RATE as usize]), rms_db(&x[RATE as usize / 4..RATE as usize / 2]));
    assert!((dry + 9.03).abs() < 0.1, "bypassed, the track is not dry: {dry:.2} dB");
    assert!(wet < dry - 6.0, "through the chain it is lower: {wet:.2} dB");
}

#[test]
fn an_automation_lane_bypassed_by_hand_glides_to_the_fader_and_comes_back_without_a_hard_cut() {
    let mut doc = Doc::of(sine(3.0));
    let mut lane = AutoLane::mix(AutoTarget::Gain, "Gain");
    lane.points = vec![AutoPoint::new(0.0, -12.0)];
    let track = doc.track(None, true, |_| {});
    let bypass = move |d: &mut Doc, e: &mut Engine, on: bool| {
        let mut automation = d.project.track(track).unwrap().automation.clone();
        automation.lanes[0].bypass = on;
        Op::SetAutomation { owner: AutoOwner::Track(track), automation }.apply(&mut d.project).unwrap();
        e.set_project(&d.project, &d.media);
    };
    let automation = Automation { lanes: vec![lane], ..Automation::default() };
    Op::SetAutomation { owner: AutoOwner::Track(track), automation }.apply(&mut doc.project).unwrap();
    let mut engine = doc.engine();
    let heard =
        play(&mut doc, &mut engine, vec![Box::new(move |d, e| bypass(d, e, true)), Box::new(move |d, e| bypass(d, e, false))]);
    hear("listen-bypass", "bypass-automation-lane", &heard, RATE);
    let x = mono(&heard);
    // To the fader it glides as a fader moved by hand; back, the lane takes over within a
    // node of its grid, as when a track's mode is set to read by hand: short of a hard
    // cut, not as clean as a glide.
    assert!(splatter_db(&x, RATE, ABOVE) < CLICK - 5.0, "bypassing the lane clicks: {:.1} dB", splatter_db(&x, RATE, ABOVE));
    let out = &x[RATE as usize / 4..RATE as usize * 3 / 4];
    assert!(splatter_db(out, RATE, ABOVE) < CLEAN, "bypassing it clicks: {:.1} dB", splatter_db(out, RATE, ABOVE));
    // The lane holds the fader 12 dB down; bypassed, the fader's own 0 dB plays.
    let (read, own) = (rms_db(&x[RATE as usize / 4..RATE as usize / 2]), rms_db(&x[RATE as usize * 3 / 4..RATE as usize]));
    assert!((read + 21.03).abs() < 0.1 && (own + 9.03).abs() < 0.1, "read {read:.2} dB, bypassed {own:.2} dB");
}

#[test]
fn a_reverb_rings_out_after_a_stop() {
    let mut doc = Doc::of(plucks(3.0));
    doc.track(None, true, |p| p.fx = vec![fx("reverb", &[("decay", 2.0), ("mix", 40.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let mut heard = engine.advance_heard(1.2);
    engine.stop();
    let stopped = heard.len() / 2;
    heard.extend(engine.advance_heard(3.0));
    hear("listen-tail", "reverb-after-a-stop", &heard, RATE);
    let x = mono(&heard);
    // The tail: every quarter second quieter than the one before, from well above silence.
    let levels: Vec<f64> = x[stopped + 2400..].as_chunks::<{ RATE as usize / 4 }>().0.iter().map(|c| rms_db(c)).collect();
    assert!(levels[0] > -60.0, "the tail is heard: {levels:.1?}");
    assert!(levels.windows(2).all(|w| w[1] < w[0]), "the tail dies away: {levels:.1?}");
    // The items end at the stop: nothing of the dry notes comes after it.
    println!("around the stop: {:.1} dB above {ABOVE} Hz", splatter_db(&x[stopped - 2400..stopped + 4800], RATE, ABOVE));
}

/// The transport itself: a start in the middle of a sound fades the items in over 5 ms and
/// a stop fades them out over 10 ms, where a cut would click.
#[test]
fn a_start_and_a_stop_in_the_middle_of_a_sound_do_not_click() {
    let mut doc = Doc::of(sine(3.0));
    doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    // Not on a zero crossing of the sine.
    engine.seek(0.3011);
    let mut heard = engine.advance_heard(0.25);
    engine.play();
    heard.extend(engine.advance_heard(0.5));
    // Stopped and put back at once, as Space may: the stop still fades out.
    engine.stop();
    engine.seek(0.1);
    heard.extend(engine.advance_heard(0.25));
    assert_eq!(engine.pos(), 0.1, "the transport stands where it was put");
    hear("listen-transport", "start-and-stop-mid-sound", &heard, RATE);
    let x = mono(&heard);
    let (start, stop) = (splatter_db(&x[..RATE as usize / 2], RATE, ABOVE), splatter_db(&x[RATE as usize / 2..], RATE, ABOVE));
    assert!(start < CLEAN && stop < CLEAN, "start {start:.1} dB, stop {stop:.1} dB");
    assert!(x[x.len() - 4800..].iter().all(|s| *s == 0.0), "stopped, nothing plays on");
    println!("start {start:.1} dB, stop {stop:.1} dB above {ABOVE} Hz");
}

/// The same with a latent fx on one of two tracks: the other is read later to wait for it,
/// and both come in from the place of the start and go out at the place of the stop.
#[test]
fn a_start_and_a_stop_do_not_click_beside_a_latent_fx() {
    let mut doc = Doc::of(sine(3.0));
    doc.track(None, true, |p| p.gain_db = -6.0);
    doc.track(None, true, |p| (p.gain_db, p.fx) = (-6.0, vec![fx("limiter", &[])]));
    let mut engine = doc.engine();
    engine.seek(0.3011);
    let mut heard = engine.advance_heard(0.25);
    engine.play();
    heard.extend(engine.advance_heard(0.5));
    engine.stop();
    heard.extend(engine.advance_heard(0.25));
    hear("listen-transport-latent", "start-and-stop-beside-a-limiter", &heard, RATE);
    let x = mono(&heard);
    let (start, stop) = (splatter_db(&x[..RATE as usize / 2], RATE, ABOVE), splatter_db(&x[RATE as usize / 2..], RATE, ABOVE));
    assert!(start < CLEAN && stop < CLEAN, "start {start:.1} dB, stop {stop:.1} dB");
    assert!(x[x.len() - 4800..].iter().all(|s| *s == 0.0), "stopped, nothing plays on");
    // Both tracks are at their level together: the sum is twice one of them.
    let level = rms_db(&x[RATE as usize / 2 - 4800..RATE as usize / 2]);
    assert!((level - (-12.0 - 3.0 + 6.0)).abs() < 0.2, "{level:.2} dB");
}

/// A start on the first frame of an item does not fade it in: the item begins there, with
/// the edge it has, and a note played from the playhead keeps its attack.
#[test]
fn a_start_where_an_item_begins_keeps_its_attack() {
    let mut doc = Doc::new();
    doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    engine.play();
    let x = mono(&engine.advance_heard(0.05));
    let first = x.iter().position(|s| *s != 0.0).expect("it plays");
    // The item's own ramp against a click, 1.5 ms, and nothing of the start's 5 ms.
    let own = (0.0015 * RATE as f64) as usize;
    assert!(x[first + own..].iter().all(|s| (*s - 0.5).abs() < 1e-4), "at its level after its own edge: {}", x[first + own]);
}

#[test]
fn a_jump_of_an_arrangement_is_a_short_fade_out_and_in_and_its_end_is_silence() {
    // A steady sine, and a route that leaves it off a zero crossing: 0.5 to 1.001 s, then
    // 2 to 2.5 s. What an arrangement's jump does to a sound held across it.
    let mut doc = Doc::of(sine(4.0));
    doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    engine.set_route(Some(vec![(0.5, 1.001), (2.0, 2.5)]));
    engine.seek(0.5);
    engine.play();
    let heard = engine.advance_heard(1.5);
    hear("listen-arrangement", "jump", &heard, RATE);
    let x = mono(&heard);
    let jump = (0.501 * RATE as f64) as usize;
    let around = &x[jump - 4_800..jump + 4_800];

    // The same cut with no fades, to hear and to see what was avoided.
    let whole = sine(4.0);
    let (a, b) = (RATE as usize / 2, (1.001 * RATE as f64) as usize);
    let hard: Vec<f32> = whole[a..b].iter().chain(&whole[2 * RATE as usize..2 * RATE as usize + a]).copied().collect();
    hear("listen-arrangement", "jump-hard", &hard.iter().flat_map(|s| [*s; 2]).collect::<Vec<f32>>(), RATE);
    let hard_around = &hard[jump - 4_800..jump + 4_800];
    let (soft_db, hard_db) = (splatter_db(around, RATE, ABOVE), splatter_db(hard_around, RATE, ABOVE));
    assert!(soft_db < hard_db - 6.0, "the jump is no softer than a hard cut: {soft_db:.1} dB against {hard_db:.1} dB");
    // Either side of it the sine is at its level, and after the last stretch nothing sounds.
    assert!((rms_db(&x[jump - 9_600..jump - 4_800]) - rms_db(&x[jump + 4_800..jump + 9_600])).abs() < 0.1);
    let end = (1.001 * RATE as f64) as usize + 100;
    assert!(x[end..].iter().all(|s| s.abs() < 1e-4), "something sounds after the end of the arrangement");
    assert!(!engine.playing());
}

// ---- Pitch (D-15): Moody's own detector and shifter, on a sung phrase -----------------

/// A voice on "ah" whose pitch at a time is `hz`: its harmonics up to 5 kHz, each as loud
/// as three formants make it, with a vibrato from `vib` semitones. Nothing above 5 kHz.
pub(crate) fn sung(secs: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    let rate = RATE as f64;
    let formants = [(700.0, 90.0, 1.0), (1200.0, 110.0, 0.6), (2600.0, 160.0, 0.3)];
    let loud = |f: f64| formants.iter().map(|(at, w, l)| l / (1.0 + ((f - at) / (w * 0.5)).powi(2)).sqrt()).sum::<f64>();
    let mut phase = 0.0f64;
    let len = (secs * rate) as usize;
    (0..len)
        .map(|i| {
            let f = hz(i as f64 / rate);
            phase += f / rate;
            let mut sum = 0.0;
            let mut k = 1.0;
            while k * f < 5000.0 {
                sum += loud(k * f) * (std::f64::consts::TAU * k * phase).sin();
                k += 1.0;
            }
            // 30 ms in and out, as a singer starts and ends a note.
            let edge = (i.min(len - 1 - i) as f64 / (0.03 * rate)).min(1.0);
            (0.25 * sum * f / 1000.0 * edge) as f32
        })
        .collect()
}

/// Three sung notes with vibrato and a breath between them: G3, A3, a slightly flat C4.
pub(crate) fn phrase() -> Vec<f32> {
    let rate = RATE as f64;
    let vib = |hz: f64| move |t: f64| hz * 2f64.powf(0.35 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin());
    let mut breath = 0x2545_f491_4f6c_dd1du64;
    let mut gap = |secs: f64| -> Vec<f32> {
        (0..(secs * rate) as usize)
            .map(|_| {
                breath ^= breath << 13;
                breath ^= breath >> 7;
                breath ^= breath << 17;
                ((breath >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.02
            })
            .collect()
    };
    let mut x = sung(0.7, vib(196.0));
    x.extend(gap(0.15));
    x.extend(sung(0.7, vib(220.0)));
    x.extend(gap(0.15));
    x.extend(sung(0.9, vib(255.0)));
    x
}

pub(crate) fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|s| [*s, *s]).collect()
}

#[test]
fn a_sung_phrase_shifted_by_moodys_own_psola_keeps_its_vowel_and_does_not_click() {
    use moody_dsp::pitch::{Settings, shift};
    let x = phrase();
    let rate = RATE as f64;
    hear("listen-pitch", "phrase", &stereo(&x), RATE);
    let before = splatter_db(&x, RATE, 9000.0);
    for by in [-12.0, -5.0, 3.0, 7.0, 12.0] {
        let y = shift(&x, rate, &Settings::default(), &|_| by);
        assert_eq!(y.len(), x.len());
        // The phrase has nothing up there: a shift that clicked would put something there.
        let splatter = splatter_db(&y, RATE, 9000.0);
        assert!(splatter < before.max(-100.0) + 10.0, "shifted by {by}: {splatter:.1} dB above 9 kHz (was {before:.1})");
        let level = rms_db(&y) - rms_db(&x);
        assert!(level.abs() < 4.0, "shifted by {by}: the level changes by {level:.1} dB");
        let name = format!("phrase {}{by}", if by > 0.0 { "+" } else { "" });
        hear("listen-pitch", &name, &stereo(&y), RATE);
    }
}

#[test]
fn a_sung_phrase_with_its_formants_moved_keeps_its_pitch_and_does_not_click() {
    use moody_dsp::pitch::{Input, Psola, Settings, Shifter, detect, marks, semitones};
    use moody_dsp::resample::{Kernel, Quality};
    let x = phrase();
    let rate = RATE as f64;
    let settings = Settings::default();
    let track = detect(&x, rate, &settings);
    let voiced = marks(&x, &track);
    let before = splatter_db(&x, RATE, 9000.0);
    // To the ends of the range, for the ears to say how far is of use.
    for by in [-12.0, -7.0, -3.0, 3.0, 7.0, 12.0] {
        let formant = |_: f64| by;
        let input = Input { track: &track, voiced: &voiced, len: x.len(), curve: &|_| 0.0, formant: Some(&formant) };
        let mut y = vec![0.0; x.len()];
        Psola.plan(&input).play(&x, &Kernel::new(rate, rate, Quality::Offline), 0, &mut y);
        let name = format!("phrase formants {}{by}", if by > 0.0 { "+" } else { "" });
        hear("listen-pitch", &name, &stereo(&y), RATE);
        // Each note is where it was sung, frame by frame through its vibrato.
        let after = detect(&y, rate, &settings);
        let worst = (0..after.len())
            .filter(|n| [(0.15, 0.55), (1.0, 1.35), (1.85, 2.35)].iter().any(|(a, b)| (*a..*b).contains(&after.time(*n))))
            .filter_map(|n| after.hz(n).zip(track.hz(n)))
            .map(|(now, was)| semitones(was, now).abs() * 100.0)
            .fold(0.0, f64::max);
        assert!(worst < 8.0, "formants {by}: the pitch moves {worst:.1} cents");
        let splatter = splatter_db(&y, RATE, 9000.0);
        assert!(splatter < before.max(-100.0) + 10.0, "formants {by}: {splatter:.1} dB above 9 kHz (was {before:.1})");
        let level = rms_db(&y) - rms_db(&x);
        assert!(level.abs() < 3.0, "formants {by}: the level changes by {level:.1} dB");
    }
}

#[test]
fn a_sung_phrase_pulled_to_its_notes_loses_its_vibrato_and_the_flat_note() {
    use moody_dsp::pitch::{Input, Psola, Settings, Shifter, detect, marks, semitones};
    use moody_dsp::resample::{Kernel, Quality};
    let x = phrase();
    let rate = RATE as f64;
    let settings = Settings::default();
    let track = detect(&x, rate, &settings);
    // Each sung note onto the semitone of A440's scale nearest its middle pitch (not each
    // moment onto its own: a vibrato would flip between two notes), every moment of it.
    let notes: Vec<(f64, f64, f64)> = track
        .voiced()
        .into_iter()
        .map(|run| {
            let mut hz: Vec<f64> = run.clone().filter_map(|n| track.hz(n)).collect();
            hz.sort_by(f64::total_cmp);
            let middle = hz[hz.len() / 2];
            let note = 440.0 * 2f64.powf(semitones(440.0, middle).round() / 12.0);
            (track.time(run.start), track.time(run.end - 1), note)
        })
        .collect();
    let curve = |t: f64| {
        let note = notes.iter().find(|(from, to, _)| (*from..=*to).contains(&t)).map(|n| n.2);
        track.hz_at(t).zip(note).map_or(0.0, |(hz, note)| semitones(hz, note))
    };
    let voiced = marks(&x, &track);
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &curve, formant: None });
    let mut y = vec![0.0; x.len()];
    grains.play(&x, &Kernel::new(rate, rate, Quality::Offline), 0, &mut y);
    hear("listen-pitch", "phrase corrected", &stereo(&y), RATE);
    // In the middle of each note it now stays within a few cents of the note.
    let after = detect(&y, rate, &settings);
    for (from, to, note) in [(0.1, 0.6, 196.0), (0.95, 1.4, 220.0), (1.8, 2.4, 261.63)] {
        let worst = (0..after.len())
            .filter(|n| (from..to).contains(&after.time(*n)))
            .filter_map(|n| after.hz(n))
            .map(|hz| semitones(note, hz).abs() * 100.0)
            .fold(0.0, f64::max);
        assert!(worst < 5.0, "the note at {from} s is {worst:.1} cents off {note} Hz");
    }
    assert!(splatter_db(&y, RATE, 9000.0) < splatter_db(&x, RATE, 9000.0).max(-100.0) + 10.0);
}

#[test]
fn a_sung_phrase_loses_its_vibrato_and_keeps_its_pitch_and_the_flat_note() {
    use moody_dsp::pitch::{Input, Psola, Settings, Shifter, detect, marks, semitones};
    use moody_dsp::resample::{Kernel, Quality};
    let x = phrase();
    let rate = RATE as f64;
    let settings = Settings::default();
    let track = detect(&x, rate, &settings);
    // Where each moment's pitch is heading: the pitch averaged over 185 ms, about a cycle of
    // the vibrato. Each moment is moved onto it, so the wavering goes and the notes stay
    // where they were sung, the flat one flat. No note is chosen: correction is not needed.
    let slow = |t: f64| {
        let around: Vec<f64> = (-18..=18).filter_map(|k| track.hz_at(t + k as f64 * 0.005)).map(|hz| hz.log2()).collect();
        (!around.is_empty()).then(|| 2f64.powf(around.iter().sum::<f64>() / around.len() as f64))
    };
    let curve = |t: f64| track.hz_at(t).zip(slow(t)).map_or(0.0, |(hz, to)| semitones(hz, to));
    let voiced = marks(&x, &track);
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &curve, formant: None });
    let mut y = vec![0.0; x.len()];
    grains.play(&x, &Kernel::new(rate, rate, Quality::Offline), 0, &mut y);
    hear("listen-pitch", "phrase without vibrato", &stereo(&y), RATE);
    let after = detect(&y, rate, &settings);
    for (from, to, sung) in [(0.15, 0.55, 196.0), (1.0, 1.35, 220.0), (1.85, 2.35, 255.0)] {
        let cents: Vec<f64> = (0..after.len())
            .filter(|n| (from..to).contains(&after.time(*n)))
            .filter_map(|n| after.hz(n))
            .map(|hz| semitones(sung, hz) * 100.0)
            .collect();
        let (low, high) = cents.iter().fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(*c), h.max(*c)));
        // Sung, it swung 35 cents each way; now it holds within a few, on the pitch sung.
        assert!(high - low < 8.0, "the note at {from} s still swings {:.1} cents", high - low);
        assert!(low.abs() < 6.0 && high.abs() < 6.0, "the note at {from} s moved: {low:.1} to {high:.1} cents");
    }
}

#[test]
fn a_scooped_note_with_its_start_flattened_glides_into_its_vibrato_and_does_not_click() {
    use crate::tune::{Song, left, pitches, track};
    // A G3 scooped up into from two semitones under over 120 ms, with vibrato; In at 0%
    // holds its start on the note, and the vibrato then comes in over 30 ms, not at once.
    let vib = |t: f64| 2f64.powf(0.35 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin());
    let scoop = |t: f64| 2f64.powf(-2.0 / 12.0 * (1.0 - (t / 0.12).min(1.0)));
    let mut song = Song::new(sung(1.0, move |t| 196.0 * scoop(t) * vib(t)));
    let notes = song.notes();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    let as_sung = song.render();
    song.run("pitch.set_notes", 0, serde_json::json!({"in_amount": 0}));
    let flat = song.render();
    hear("listen-tune", "scoop as sung", &as_sung, RATE);
    hear("listen-tune", "scoop flattened", &flat, RATE);
    let splatter = splatter_db(&left(&flat), RATE, 9000.0);
    assert!(splatter < splatter_db(&left(&as_sung), RATE, 9000.0).max(-100.0) + 10.0, "{splatter:.1} dB above 9 kHz");
    // Its first 30 to 80 ms: about a semitone under G3 as sung, on it flattened.
    let start = |x: &[f32]| {
        let p = pitches(&track(&left(x)), 0.03, 0.08);
        p.iter().map(|(_, m)| *m).sum::<f64>() / p.len() as f64
    };
    let (was, now) = (start(&as_sung), start(&flat));
    assert!(was < 54.5 && (now - 55.0).abs() < 0.35, "as sung {was:.2}, flattened {now:.2}");
}

#[test]
fn a_sung_phrase_with_a_note_shifted_and_the_flat_one_corrected_does_not_click() {
    use crate::tune::{Song, left, pitches, track};
    // As the Pitch view edits it (16a): the A3 two semitones up, the flat C4 corrected.
    let mut song = Song::new(phrase());
    let notes = song.notes();
    assert_eq!(notes.len(), 3, "{notes:#?}");
    let sung = song.render();
    song.run("pitch.shift_notes", 1, serde_json::json!({"by": 2.0}));
    song.run("pitch.correct", 2, serde_json::json!({}));
    let tuned = song.render();
    hear("listen-tune", "phrase as sung", &sung, RATE);
    hear("listen-tune", "phrase tuned", &tuned, RATE);
    let (x, y) = (left(&sung), left(&tuned));
    let splatter = splatter_db(&y, RATE, 9000.0);
    assert!(splatter < splatter_db(&x, RATE, 9000.0).max(-100.0) + 10.0, "{splatter:.1} dB above 9 kHz");
    let (before, after) = (track(&x), track(&y));
    let mean = |t: &crate::tune::Pitched, n: usize| {
        let p = pitches(t, notes[n].from + 0.1, notes[n].to - 0.1);
        p.iter().map(|(_, m)| *m).sum::<f64>() / p.len() as f64
    };
    let up = (mean(&after, 1) - mean(&before, 1)) * 100.0;
    assert!((up - 200.0).abs() < 3.0, "the A3 is {up:.1} cents up");
    let c4 = (mean(&after, 2) - 60.0) * 100.0;
    assert!(c4.abs() < 5.0, "the flat C4 is {c4:.1} cents off now");
}

#[test]
fn a_word_dipped_and_a_word_muted_by_the_gain_line_do_not_click() {
    let mut doc = Doc::of(sine(3.0));
    let track = doc.track(None, true, |_| {});
    let mut item = doc.project.track(track).unwrap().lanes[0].items[0].clone();
    // A dip of 12 dB over 20 ms ramps at 0.6 s, and a word muted as the Mute tool mutes
    // it (16a): to the floor and back in 5 ms each, at 1.6 s.
    let points = [(0.6, 0.0), (0.62, -12.0), (1.0, -12.0), (1.02, 0.0), (1.6, 0.0), (1.605, FADER_FLOOR_DB)];
    let more = [(1.9, FADER_FLOOR_DB), (1.905, 0.0)];
    item.gain_line = GainLine(points.iter().chain(&more).map(|&(t, v)| AutoPoint::new(t, v)).collect());
    Op::SetItem(item).apply(&mut doc.project).unwrap();
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(2.5);
    hear("listen-gain-line", "dip-and-mute", &heard, RATE);
    let x = mono(&heard);
    let at = |t: f64| (t * RATE as f64) as usize;
    let dip = rms_db(&x[at(0.7)..at(0.9)]) - rms_db(&x[at(0.2)..at(0.5)]);
    assert!((dip + 12.0).abs() < 0.1, "the dip is 12 dB: {dip:.2}");
    assert!(x[at(1.61)..at(1.89)].iter().all(|s| *s == 0.0), "the muted word is silent");
    // 20 ms ramps are as clean as a fader's glide; the Mute tool's 5 ms ones are short by
    // design, to take out a click or a breath with little around it, and leave a little
    // more up there: still 15 dB under a hard cut.
    let dip = splatter_db(&x[at(0.5)..at(1.2)], RATE, ABOVE);
    assert!(dip < CLEAN, "the dip clicks: {dip:.1} dB");
    let mute = splatter_db(&x[at(1.5)..at(2.0)], RATE, ABOVE);
    assert!(mute < CLICK - 10.0, "the mute clicks: {mute:.1} dB");
}

/// Sets parameter `param` of the track's first fx, as a row dragged by hand does.
fn set_param(doc: &mut Doc, engine: &mut Engine, track: TrackId, param: &str, value: f64) {
    set(doc, engine, track, |p| {
        if let FxKind::Builtin { params, .. } = &mut p.fx[0].kind {
            params.insert(param.into(), value);
        }
    });
}

#[test]
fn a_gate_cuts_the_tails_of_plucks_and_lets_each_pluck_through() {
    let mut doc = Doc::of(plucks(2.0));
    let _track = doc.track(None, true, |p| p.fx = vec![fx("gate", &[("threshold", -30.0), ("release", 20.0)])]);
    let mut engine = doc.engine();
    let heard = play(&mut doc, &mut engine, vec![Box::new(|_, _| {}), Box::new(|_, _| {}), Box::new(|_, _| {})]);
    hear("listen-gate", "plucks-gated", &heard, RATE);
    let x = mono(&heard);
    let every = RATE as usize / 2;
    for pluck in 1..3 {
        let start = pluck * every;
        // Each pluck's start passes whole; its last 40 ms are silent.
        let head = &x[start + 240..start + 2400];
        assert!(rms_db(head) > -14.0, "pluck {pluck}: {:.1} dB", rms_db(head));
        assert!(x[start + every - 1920..start + every - 10].iter().all(|s| *s == 0.0), "pluck {pluck}'s tail is cut");
    }
}

#[test]
fn a_delays_time_moved_by_hand_glides_like_tape() {
    // The same delay with its time moved twice and left alone: the moves add nothing up
    // there. (The sine's start, repeated, is what both have: about −69 dB.)
    let mut splatter = Vec::new();
    for moved in [true, false] {
        let mut doc = Doc::of(sine(3.0));
        let track = doc.track(None, true, |p| p.fx = vec![fx("delay", &[("note", 0.0), ("time", 200.0), ("mix", 50.0)])]);
        let mut engine = doc.engine();
        let (first, second) = if moved { (330.0, 120.0) } else { (200.0, 200.0) };
        let heard = play(
            &mut doc,
            &mut engine,
            vec![
                Box::new(move |d, e| set_param(d, e, track, "time", first)),
                Box::new(move |d, e| set_param(d, e, track, "time", second)),
            ],
        );
        if moved {
            hear("listen-delay", "time-moved", &heard, RATE);
        }
        splatter.push(splatter_db(&mono(&heard), RATE, ABOVE));
    }
    assert!(splatter[0] < splatter[1] + 1.0, "the delay's time clicks: {:.1} dB against {:.1}", splatter[0], splatter[1]);
}

#[test]
fn the_saturators_three_shapes_on_a_sine() {
    for (shape, name) in [(0.0, "tape"), (1.0, "tube"), (2.0, "hard")] {
        let mut doc = Doc::of(sine(1.0));
        let _track = doc.track(None, true, |p| p.fx = vec![fx("saturator", &[("drive", 18.0), ("shape", shape)])]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(1.0);
        hear("listen-saturator", name, &heard, RATE);
        // Auto gain: as loud as the sine was, near enough (a 0.5 sine reads −9 dB RMS).
        let level = rms_db(&mono(&heard)[RATE as usize / 4..RATE as usize * 3 / 4]);
        assert!((level + 9.0).abs() < 4.0, "{name}: {level:.1} dB");
    }
}

#[test]
fn a_render_as_mp3_at_192_and_320_kbps_sounds_as_its_flac() {
    use crate::render::{Song, noise, read};
    use moody_engine::render::{Format, Range, Settings, Source};
    // Plucks over a hiss with a burst of noise each second: what MP3 smears first is an
    // attack after silence (pre-echo) and a cymbal's top. The files are beside the pictures.
    let rate = RATE;
    let mut song = Song::new();
    let hiss: Vec<f32> = noise(3.0, 9).iter().map(|x| 0.05 * x).collect();
    let bursts: Vec<f32> = noise(3.0, 10)
        .iter()
        .enumerate()
        .map(|(i, x)| x * 0.4 * (-((i % rate as usize) as f32) / (0.03 * rate as f32)).exp())
        .collect();
    let mix: Vec<f32> = plucks(3.0).iter().zip(&hiss).zip(&bursts).map(|((a, b), c)| a + b + c).collect();
    let source = song.source(rate, vec![mix.clone(), mix]);
    song.track("Mix", None, Some((source, 3.0)), |_| {});
    // The files themselves go beside the pictures, overwritten each run.
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("listen").join("listen-mp3");
    std::fs::create_dir_all(&dir).unwrap();
    let render = |name: &str, settings: Settings| {
        std::fs::remove_file(dir.join(format!("{name}.{}", settings.format.name()))).ok();
        let settings = Settings { pattern: name.into(), tail: Some(0.0), ..settings };
        let results = song.render(&song.job(&settings, &[(Source::Master, Range::Song)], &dir, None));
        let (l, r, at) = read(&results[0].path);
        let interleaved: Vec<f32> = l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect();
        hear("listen-mp3", &format!("{name} decoded"), &interleaved, at);
        interleaved
    };
    let flac = render("flac", Settings { format: Format::Flac, ..Settings::default() });
    for bitrate in [192, 320] {
        let name = format!("mp3 {bitrate}");
        let mp3 = render(&name, Settings { format: Format::Mp3, bitrate, ..Settings::default() });
        // Lined up to the sample, so what is left of the difference is what the codec took.
        assert_eq!(mp3.len(), flac.len());
        let lost = rms_db(&mp3.iter().zip(&flac).map(|(a, b)| a - b).collect::<Vec<_>>()) - rms_db(&flac);
        assert!(lost < -12.0, "{bitrate} kbps: the difference is {lost:.1} dB under the music");
        assert!((rms_db(&mp3) - rms_db(&flac)).abs() < 0.2, "{bitrate} kbps: as loud");
    }
}

#[test]
fn a_shimmer_climbs_and_a_frozen_reverb_holds() {
    // Plucks into a shimmer, then its tail alone: it should climb an octave and glow.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("shimmer", &[("decay", 5.0), ("mix", 50.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(6.0);
    hear("listen-reverbs", "shimmer", &heard, RATE);
    let x = mono(&heard);
    assert!(rms_db(&x[RATE as usize * 4..RATE as usize * 5]) > -50.0, "the shimmer's tail is heard");

    // Plucks for 1.5 s, frozen as they stop: the tail holds for 2.5 s, then dies away.
    let mut doc = Doc::of(plucks(1.5));
    let track = doc.track(None, true, |p| p.fx = vec![fx("reverb", &[("decay", 3.0), ("mix", 50.0), ("modulation", 40.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let mut heard = engine.advance_heard(1.5);
    set_param(&mut doc, &mut engine, track, "freeze", 1.0);
    heard.extend(engine.advance_heard(2.5));
    set_param(&mut doc, &mut engine, track, "freeze", 0.0);
    heard.extend(engine.advance_heard(3.0));
    hear("listen-reverbs", "reverb-frozen-then-thawed", &heard, RATE);
    let x = mono(&heard);
    let (held, later) =
        (rms_db(&x[RATE as usize * 2..RATE as usize * 5 / 2]), rms_db(&x[RATE as usize * 7 / 2..RATE as usize * 4]));
    assert!((held - later).abs() < 2.0, "frozen, it holds: {held:.1} dB, then {later:.1} dB");
    assert!(rms_db(&x[RATE as usize * 6..]) < later - 30.0, "thawed, it dies away");
}

#[test]
fn a_gated_reverb_on_hits() {
    // A hit every half second: each gets a big room for an eighth, then silence.
    let every = RATE as usize / 2;
    let hits: Vec<f32> =
        plucks(3.0).iter().enumerate().map(|(i, x)| if i % every < RATE as usize / 50 { *x } else { 0.0 }).collect();
    let mut doc = Doc::of(hits);
    doc.track(None, true, |p| p.fx = vec![fx("gated", &[("note", 6.0), ("mix", 60.0), ("threshold", -40.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(3.0);
    hear("listen-reverbs", "gated", &heard, RATE);
    // Between the end of one eighth (with its release) and the next hit, silence.
    let x = mono(&heard);
    let gap = &x[RATE as usize * 3 / 10..RATE as usize * 45 / 100];
    assert!(rms_db(gap) < -90.0, "it shuts between hits: {:.1} dB", rms_db(gap));
}

#[test]
fn a_plate_on_hits_and_plucks() {
    // A hit every second, then the plucks: dense and bright from the first moment, smooth after.
    let hits: Vec<f32> = plucks(4.0)
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (second, hit) = (RATE as usize, RATE as usize / 50);
            if i >= 2 * second || i % second < hit { *x } else { 0.0 }
        })
        .collect();
    let mut doc = Doc::of(hits);
    doc.track(None, true, |p| p.fx = vec![fx("plate", &[("mix", 40.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(7.0);
    hear("listen-reverbs", "plate", &heard, RATE);
    let x = mono(&heard);
    // Between the hits the plate rings on its own, and after the plucks it dies away.
    assert!(rms_db(&x[RATE as usize / 2..RATE as usize * 3 / 4]) > -50.0, "the plate rings after a hit");
    assert!(rms_db(&x[RATE as usize * 13 / 2..]) < -60.0, "it has died away");
}

#[test]
fn a_reverse_reverb_swells_into_each_beat() {
    // A hit on every beat at 120 bpm: each swells up behind it and stops dead on the next.
    let hits: Vec<f32> = plucks(3.0)
        .iter()
        .enumerate()
        .map(|(i, x)| if i % (RATE as usize / 2) < RATE as usize / 50 { *x } else { 0.0 })
        .collect();
    let mut doc = Doc::of(hits);
    doc.track(None, true, |p| p.fx = vec![fx("reverse", &[("note", 9.0), ("mix", 60.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(4.0);
    hear("listen-reverbs", "reverse", &heard, RATE);
    let x = mono(&heard);
    let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    // Behind the last hit, at 2.5 s, it rises; after its swell it is quiet.
    assert!(at(2.9, 2.98) > at(2.55, 2.65) + 6.0, "it swells: {:.1} then {:.1} dB", at(2.55, 2.65), at(2.9, 2.98));
    assert!(at(3.3, 4.0) < -60.0, "it stops: {:.1} dB", at(3.3, 4.0));
}

#[test]
fn a_convolution_through_moodys_hall_and_cabinet() {
    // The plucks in the hall: dense and smooth, the lows lasting longest.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("convolution", &[("response", 1.0), ("mix", 40.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(5.0);
    hear("listen-reverbs", "convolution-hall", &heard, RATE);
    let x = mono(&heard);
    let (playing, after) = (rms_db(&x[RATE as usize..RATE as usize * 2]), rms_db(&x[RATE as usize * 5 / 2..RATE as usize * 3]));
    assert!(after > playing - 40.0, "the hall rings on: {after:.1} dB after {playing:.1} dB");

    // The plucks through the cabinet, all wet: a boxy, dark guitar.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("convolution", &[("response", 4.0), ("mix", 100.0), ("low_cut", 20.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(2.5);
    hear("listen-reverbs", "convolution-cabinet", &heard, RATE);
    let x = mono(&heard);
    assert!(splatter_db(&x, RATE, 8000.0) < rms_db(&x) - 30.0, "the cabinet takes the top off");
}

#[test]
fn a_spring_drips_on_hits_and_plucks() {
    // Two hits, then the plucks: each hit should drip, the plucks sit in the amp's tank.
    let hits: Vec<f32> = plucks(4.0)
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (second, hit) = (RATE as usize, RATE as usize / 50);
            if i >= 2 * second || i % second < hit { *x } else { 0.0 }
        })
        .collect();
    let mut doc = Doc::of(hits);
    doc.track(None, true, |p| p.fx = vec![fx("spring", &[("mix", 45.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(7.0);
    hear("listen-reverbs", "spring", &heard, RATE);
    let x = mono(&heard);
    assert!(rms_db(&x[RATE as usize / 2..RATE as usize * 3 / 4]) > -55.0, "the spring rings after a hit");
    assert!(rms_db(&x[RATE as usize * 13 / 2..]) < -60.0, "it has died away");
}

#[test]
fn a_cloud_turns_plucks_to_haze() {
    // Plucks into a cloud moved by octaves: they should dissolve into a shimmering haze.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("cloud", &[("pitch", 4.0), ("feedback", 50.0), ("mix", 50.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(8.0);
    hear("listen-reverbs", "cloud", &heard, RATE);
    let x = mono(&heard);
    let (playing, after) = (rms_db(&x[RATE as usize..RATE as usize * 2]), rms_db(&x[RATE as usize * 4..RATE as usize * 5]));
    assert!(after > playing - 40.0, "the haze sounds on: {after:.1} dB after {playing:.1} dB");
}

#[test]
fn a_delay_ducks_under_a_phrase_and_fills_its_gaps() {
    // A sung phrase, a rest, and the phrase again: through the Delay as it was, ducked,
    // and with all its new rows (ducked, the right side at 1/4, diffused). Ducked, the
    // repeats stay under the words and fill the rest.
    let mut sound = phrase();
    sound.extend(vec![0.0; (1.4 * RATE as f64) as usize]);
    sound.extend(phrase());
    let mut levels = Vec::new();
    let all = [("duck", 100.0), ("right", 9.0), ("diffuse", 50.0)];
    for (name, more) in [("delay-plain", &[][..]), ("delay-ducked", &all[..1]), ("delay-ducked-right-diffused", &all[..])] {
        let mut doc = Doc::of(sound.clone());
        let mut params = vec![("note", 7.0), ("feedback", 55.0), ("mix", 40.0)];
        params.extend_from_slice(more);
        doc.track(None, true, |p| p.fx = vec![fx("delay", &params)]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(8.0);
        hear("listen-delays", name, &heard, RATE);
        let x = mono(&heard);
        let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
        levels.push((at(0.8, 2.5), at(2.7, 3.8)));
    }
    // Only the duck is measured: a right side of its own sums to less in mono.
    let [(words, rest), (ducked_words, ducked_rest), _] = levels[..] else { unreachable!() };
    assert!(ducked_words < words - 1.0, "under the words: {ducked_words:.1} dB against {words:.1} dB");
    assert!((ducked_rest - rest).abs() < 3.0, "in the rest: {ducked_rest:.1} dB against {rest:.1} dB");
}

#[test]
fn a_tape_echo_wavers_runs_away_and_falls_back() {
    // Plucks through a worn tape on heads 1 and 3, and the same on Analog: the echoes should
    // waver a little and darken as they go.
    for (name, character) in [("tape-echo", 0.0), ("analog-echo", 1.0)] {
        let mut doc = Doc::of(plucks(2.0));
        let params = [("note", 9.0), ("heads", 4.0), ("feedback", 60.0), ("wow", 50.0), ("age", 50.0), ("character", character)];
        doc.track(None, true, |p| p.fx = vec![fx("tape", &params)]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(6.0);
        hear("listen-delays", name, &heard, RATE);
        assert!(heard.iter().all(|s| s.abs() < 1.0));
    }
    // Past 100 %: it grows into a roar the tape holds, then falls back once lowered at 6 s.
    let mut doc = Doc::of(plucks(1.0));
    let params = [("note", 7.0), ("heads", 6.0), ("feedback", 112.0), ("drive", 50.0), ("mix", 40.0)];
    let track = doc.track(None, true, |p| p.fx = vec![fx("tape", &params)]);
    let mut engine = doc.engine();
    engine.play();
    let mut heard = engine.advance_heard(6.0);
    set_param(&mut doc, &mut engine, track, "feedback", 40.0);
    heard.extend(engine.advance_heard(5.0));
    hear("listen-delays", "tape-runaway", &heard, RATE);
    let x = mono(&heard);
    let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    assert!(heard.iter().all(|s| s.abs() < 1.0), "held under full scale");
    assert!(at(5.0, 6.0) > at(1.0, 2.0) - 6.0, "it ran on: {:.1} dB against {:.1} dB", at(5.0, 6.0), at(1.0, 2.0));
    assert!(at(10.0, 11.0) < at(5.0, 6.0) - 30.0, "it fell back to {:.1} dB", at(10.0, 11.0));
}

#[test]
fn a_pitch_delay_climbs_and_falls() {
    // Plucks whose echoes climb an octave each time, and others that fall a fifth.
    // Falling, the low cut is set out of the way, or the echoes would soon fall under it.
    for (name, pitch, low_cut) in [("pitch-delay-up", 5.0, 150.0), ("pitch-delay-down", 1.0, 20.0)] {
        let mut doc = Doc::of(plucks(2.0));
        let params = [("note", 7.0), ("pitch", pitch), ("feedback", 60.0), ("mix", 45.0), ("low_cut", low_cut)];
        doc.track(None, true, |p| p.fx = vec![fx("pitch_delay", &params)]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(6.0);
        hear("listen-delays", name, &heard, RATE);
        let x = mono(&heard);
        // The echoes go on after the plucks, and die.
        let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
        assert!(at(2.5, 3.0) > at(0.0, 2.0) - 30.0, "{name}: no echoes after the plucks");
        assert!(at(5.5, 6.0) < at(0.0, 2.0) - 40.0, "{name}: the echoes never die");
    }
}

#[test]
fn a_reverse_delay_breathes_in_after_each_pluck() {
    // Plucks on the beat: each comes back backwards, swelling into the next beat.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("reverse_delay", &[("note", 9.0), ("feedback", 45.0), ("mix", 50.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(5.0);
    hear("listen-delays", "reverse-delay", &heard, RATE);
    let x = mono(&heard);
    // After the plucks the slices go on, each rising to its end.
    let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    assert!(
        at(2.35, 2.45) > at(2.05, 2.15) + 3.0,
        "a backwards slice rises: {:.1} then {:.1} dB",
        at(2.05, 2.15),
        at(2.35, 2.45)
    );
}

#[test]
fn a_multi_tap_plays_its_pattern_from_side_to_side() {
    // One pluck through the pattern it starts with: seven taps over a bar of sixteenths,
    // some to the left, some to the right, and the bar again, quieter.
    let mut doc = Doc::of(plucks(0.5));
    doc.track(None, true, |p| p.fx = vec![fx("multi_tap", &[("mix", 50.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(4.5);
    hear("listen-delays", "multi-tap", &heard, RATE);
    let side = |n: usize, from: f64, to: f64| {
        let x: Vec<f32> = heard.iter().skip(n).step_by(2).copied().collect();
        rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize])
    };
    // Step 4 (500 ms) is to the left, step 7 (875 ms) to the right.
    assert!(side(0, 0.5, 0.6) > side(1, 0.5, 0.6) + 6.0, "{:.1} against {:.1} dB", side(0, 0.5, 0.6), side(1, 0.5, 0.6));
    assert!(
        side(1, 0.875, 0.975) > side(0, 0.875, 0.975) + 6.0,
        "{:.1} against {:.1} dB",
        side(1, 0.875, 0.975),
        side(0, 0.875, 0.975)
    );
    // The bar comes round again, quieter.
    assert!(side(1, 2.875, 2.975) < side(1, 0.875, 0.975) - 6.0);
    assert!(side(1, 2.875, 2.975) > side(1, 0.875, 0.975) - 20.0);
}

#[test]
fn a_granular_delay_turns_its_echoes_to_glitter() {
    // Plucks, then their repeats in grains: some an octave away, some backwards, on the beat.
    let mut doc = Doc::of(plucks(2.0));
    doc.track(None, true, |p| p.fx = vec![fx("granular_delay", &[("mix", 50.0), ("feedback", 60.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(7.0);
    hear("listen-delays", "granular-delay", &heard, RATE);
    let x = mono(&heard);
    let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    assert!(at(2.2, 3.0) > at(0.0, 2.0) - 25.0, "repeats after the plucks: {:.1} against {:.1} dB", at(2.2, 3.0), at(0.0, 2.0));
    assert!(at(6.0, 7.0) < at(2.2, 3.0) - 20.0, "and they die: {:.1} dB", at(6.0, 7.0));
}

#[test]
fn a_stutter_holds_a_sixteenth_and_lets_it_go() {
    // Plucks; held for a bar from the second beat, the last sixteenth over and over, each a
    // quarter tone lower; let go, the plucks again.
    let mut doc = Doc::of(plucks(4.0));
    let track = doc.track(None, true, |p| p.fx = vec![fx("stutter", &[("fall", 1.0), ("fade", 4.0)])]);
    let mut engine = doc.engine();
    engine.play();
    let hold = |on: f64| {
        move |p: &mut TrackProps| {
            if let FxKind::Builtin { params, .. } = &mut p.fx[0].kind {
                params.insert("hold".into(), on);
            }
        }
    };
    let mut heard = engine.advance_heard(0.55);
    set(&mut doc, &mut engine, track, hold(1.0));
    heard.extend(engine.advance_heard(2.0));
    set(&mut doc, &mut engine, track, hold(0.0));
    heard.extend(engine.advance_heard(1.45));
    hear("listen-delays", "stutter", &heard, RATE);
    let x = mono(&heard);
    let at = |from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    // Plucks die over a sixteenth; held, the slice caught at 0.625 s (the second sixteenth of
    // the pluck at 0.5 s) comes back each sixteenth, a little quieter each time, and the pluck
    // at 1.5 s is not heard; let go, the plucks again.
    let sixteenth = |n: f64| at(n * 0.125, (n + 1.0) * 0.125);
    assert!(sixteenth(0.0) > sixteenth(1.0) + 6.0, "a pluck dies: {:.1} then {:.1} dB", sixteenth(0.0), sixteenth(1.0));
    for n in [8.0, 11.0] {
        let (a, b) = (sixteenth(n), sixteenth(n + 1.0));
        assert!((a - b).abs() < 1.5, "held, sixteenth {n}: {a:.1} then {b:.1} dB");
    }
    assert!((at(3.0, 3.1) - at(0.5, 0.6)).abs() < 1.0, "let go: {:.1} against {:.1} dB", at(3.0, 3.1), at(0.5, 0.6));
}

// ---- Items transposed with their length kept: the stretcher's grains read faster -------

#[test]
fn a_sung_phrase_and_plucks_transposed_keep_their_length_and_do_not_click() {
    for (name, x) in [("phrase", phrase()), ("plucks", plucks(2.4))] {
        hear("listen-transpose", name, &stereo(&x), RATE);
        let secs = x.len() as f64 / RATE as f64;
        // Nothing of either is above 5 kHz, nor above 10 kHz an octave up: what is up
        // there is the seams'.
        let before = splatter_db(&x, RATE, 12_000.0);
        for by in [-12.0, -5.0, 3.0, 7.0, 12.0] {
            let mut doc = Doc::of(x.clone());
            let track = doc.track(None, true, |_| {});
            let mut item = doc.project.track(track).unwrap().lanes[0].items[0].clone();
            item.transpose = by;
            Op::SetItem(item).apply(&mut doc.project).unwrap();
            let mut engine = doc.engine();
            engine.play();
            let heard = engine.advance_heard(secs + 0.2);
            let y = mono(&heard);
            let file = format!("{name} {}{by}", if by > 0.0 { "+" } else { "" });
            hear("listen-transpose", &file, &heard, RATE);
            let splatter = splatter_db(&y, RATE, 12_000.0);
            assert!(splatter < before.max(-100.0) + 20.0, "{file}: {splatter:.1} dB above 12 kHz (was {before:.1})");
            let level = rms_db(&y) - rms_db(&x);
            assert!(level.abs() < 3.0, "{file}: the level changes by {level:.1} dB");
            // As long as it was: sounding up to its end, silent after it.
            let end = x.len();
            let last = &y[end - RATE as usize / 5..end - RATE as usize / 20];
            assert!(rms_db(last) > rms_db(&x[end - RATE as usize / 5..end - RATE as usize / 20]) - 12.0, "{file}: its end");
            assert!(y[end + 64..].iter().all(|v| *v == 0.0), "{file}: heard past its end");
        }
    }
}

#[test]
fn a_low_string_stretched_keeps_each_stroke_and_rings_without_a_wobble() {
    use std::f64::consts::TAU;
    // A guitar's string tuned down to A (55 Hz), struck every 0.6 s while it still rings.
    let (rate, every) = (RATE as f64, 0.6);
    let string = |t: f64| (1..16).map(|h| (TAU * 55.0 * h as f64 * t).sin() / h as f64).sum::<f64>() * 0.25;
    let x: Vec<f32> = (0..(3.6 * rate) as usize)
        .map(|i| {
            let since = (i as f64 / rate) % every;
            (string(since) * (-since * 1.5).exp()) as f32
        })
        .collect();
    hear("listen-stretch", "low string", &stereo(&x), RATE);
    for r in [0.8, 1.25, 1.5] {
        let secs = 3.6 * r;
        let mut doc = Doc::of(x.clone());
        let track = doc.track(None, true, |_| {});
        let mut item = doc.project.track(track).unwrap().lanes[0].items[0].clone();
        item.len = secs;
        item.warp = Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: secs, src: 3.6 }]);
        Op::SetItem(item).apply(&mut doc.project).unwrap();
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(secs);
        hear("listen-stretch", &format!("low string x{r}"), &heard, RATE);
        let y = mono(&heard);
        for n in 1..5 {
            let stroke = n as f64 * every;
            // The stroke as it was, to the bit, within a quarter of a millisecond of its place.
            let (from, to) = ((stroke * rate).round() as usize, (stroke * r * rate).round() as usize);
            let off = |to: usize| (8..900).map(|i| (y[to + i] - x[from + i]).abs()).fold(0.0, f32::max);
            let worst = (to - 12..=to + 12).map(off).fold(f32::INFINITY, f32::min);
            assert!(worst < 1e-6, "x{r}, stroke {n}: {worst} off the string's own");
            // What rings on after it is as loud as the string was at that time, period by
            // period: two grains out of step would cancel, and swell again.
            let period = |x: &[f32], t: f64| rms_db(&x[(t * rate) as usize..((t + 2.0 / 55.0) * rate) as usize]);
            for k in 1..10 {
                let t = stroke + every * (0.15 + 0.07 * k as f64);
                let off = period(&y, t * r) - period(&x, t);
                assert!(off.abs() < 1.5, "x{r}, {t:.2} s: {off:.1} dB off the string");
            }
        }
    }
}

/// `x` in one item stretched to `r` times its length as `mode`, played.
fn stretched(x: &[f32], r: f64, mode: StretchMode) -> Vec<f32> {
    let secs = x.len() as f64 / RATE as f64;
    let mut doc = Doc::of(x.to_vec());
    let track = doc.track(None, true, |_| {});
    let mut item = doc.project.track(track).unwrap().lanes[0].items[0].clone();
    item.len = secs * r;
    item.warp = Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: secs * r, src: secs }]);
    item.stretch_mode = mode;
    Op::SetItem(item).apply(&mut doc.project).unwrap();
    let mut engine = doc.engine();
    engine.play();
    engine.advance_heard(secs * r)
}

#[test]
fn a_held_chord_stretched_as_chords_and_a_sung_line_as_a_voice_ring_on_steadily() {
    use std::f64::consts::TAU;
    let rate = RATE as f64;
    let notes = [110.0, 138.59, 164.81, 207.65];
    // An A major seventh of plucked strings, struck twice.
    let chord: Vec<f32> = (0..(4.0 * rate) as usize)
        .map(|i| {
            let since = (i as f64 / rate) % 2.0;
            let string = |hz: f64| (1..10).map(|h| (TAU * hz * h as f64 * since).sin() / (h * h) as f64).sum::<f64>();
            (notes.map(string).iter().sum::<f64>() * 0.12 * (-since * 0.8).exp()) as f32
        })
        .collect();
    let line = sung(3.0, |t| 196.0 * 2f64.powf(0.35 * (TAU * 5.5 * t).sin() / 12.0));
    hear("listen-stretch-as", "chord", &stereo(&chord), RATE);
    hear("listen-stretch-as", "sung", &stereo(&line), RATE);
    // How far a note's level strays from the source's, over 0.2 s at a time clear of the
    // strokes: at its own pitch, as grains out of step shake each note while the whole
    // stays about as loud; and the line's as a whole, as its pitch is never still.
    let level = |x: &[f32], t: f64, hz: Option<f64>| {
        let x = &x[(t * rate) as usize..][..(0.2 * rate) as usize];
        let Some(hz) = hz else { return rms_db(x) };
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let hann = (0.5 - 0.5 * (TAU * i as f64 / x.len() as f64).cos()) * *v as f64;
            let (s, c) = (TAU * hz * i as f64 / rate).sin_cos();
            (re, im) = (re + hann * c, im + hann * s);
        }
        10.0 * (re * re + im * im).log10()
    };
    let r = 1.25;
    let strays = |x: &[f32], y: &[f32], hz: Option<f64>, last: f64| {
        let at = (0..).map(|n| 0.3 + n as f64 * 0.02).take_while(|t| *t < last).filter(|t| last < 3.0 || (t - 1.9).abs() > 0.4);
        let off: Vec<f64> = at.map(|t| level(y, t * r, hz) - level(x, t, hz)).collect();
        let mean = off.iter().sum::<f64>() / off.len() as f64;
        (off.iter().map(|o| (o - mean).powi(2)).sum::<f64>() / off.len() as f64).sqrt()
    };
    let play = |name: &str, x: &[f32], mode: StretchMode| {
        let heard = stretched(x, r, mode);
        hear("listen-stretch-as", &format!("{name} x{r} {}", mode.name()), &heard, RATE);
        mono(&heard)
    };
    let (general, chords) = (play("chord", &chord, StretchMode::General), play("chord", &chord, StretchMode::Chords));
    for hz in notes {
        let [own, grains] = [&chords, &general].map(|y| strays(&chord, y, Some(hz), 3.6));
        println!("{hz} Hz strays {own:.2} dB as chords, {grains:.2} as general");
        assert!(own < 0.5 && own < grains / 2.0, "{hz} Hz strays {own:.2} dB as chords, {grains:.2} as general");
    }
    play("sung", &line, StretchMode::General);
    let own = strays(&line, &play("sung", &line, StretchMode::Voice), None, 2.6);
    assert!(own < 0.5, "the line strays {own:.2} dB");
}

/// Notes of `hz` at `at` seconds, each dying away in a tenth of a second, in `secs`.
fn notes_at(hz: f64, secs: f64, at: &[f64]) -> Vec<f32> {
    let rate = RATE as f64;
    let mut x = vec![0.0f32; (secs * rate) as usize];
    for t in at {
        let first = (t * rate).round() as usize;
        for (i, s) in x[first..].iter_mut().enumerate().take((0.45 * rate) as usize) {
            let u = i as f64 / rate;
            *s += (0.5 * (std::f64::consts::TAU * hz * u).sin() * (-u / 0.1).exp()) as f32;
        }
    }
    x
}

#[test]
fn a_punch_fitted_to_its_attacks_keeps_the_early_note_whole_and_does_not_flam() {
    use moody_core::{Analysis, Recorded, Session, add_recordings};
    // What was there: a note on every beat at 120 bpm. The punch from 2 to 3 s, played a
    // fifth higher and 30 ms early throughout, its file from 1 s on (the pre-roll).
    let early: Vec<f64> = [1.0, 1.5, 2.0, 2.5, 3.0, 3.5].iter().map(|t| t - 0.03).collect();
    let mut doc = Doc::of(notes_at(HZ, 6.0, &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5]));
    let track = doc.track(None, true, |_| {});
    let take = notes_at(HZ * 1.5, 4.0, &early.iter().map(|t| t - 1.0).collect::<Vec<_>>());
    let id = SourceId::new();
    let file = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames: take.len() as u64 };
    doc.media.insert(id, moody_engine::Audio::new(RATE, vec![take.clone()]));
    let mut s = Session::new(doc.project.clone());
    add_recordings(&mut s, vec![Recorded { track, source: file, file_start: 1.0, from: 2.0, until: 3.0 }]).unwrap();
    let before = s.project().clone();
    s.set_analysis(id, std::sync::Arc::new(Analysis::of(RATE, &[take])));
    let after = s.project().clone();
    let render = |doc: &mut Doc, project: Project| {
        doc.project = project;
        let mut engine = doc.engine();
        engine.play();
        mono(&engine.advance_heard(4.0))
    };
    let (cut, fitted) = (render(&mut doc, before), render(&mut doc, after));
    let stereo = |x: &[f32]| -> Vec<f32> { x[(1.5 * RATE as f64) as usize..].iter().flat_map(|s| [*s, *s]).collect() };
    hear("listen-punch-attacks", "punched-on-the-grid", &stereo(&cut), RATE);
    hear("listen-punch-attacks", "fitted-to-attacks", &stereo(&fitted), RATE);
    let at = |x: &[f32], from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    // Just before the punch-in the early note sounds when fitted; cut on the grid, only the
    // tail of the note before does.
    let (was, now) = (at(&cut, 1.98, 1.995), at(&fitted, 1.98, 1.995));
    assert!(now > was + 20.0, "the early note before the punch-in: {was:.1} dB, fitted {now:.1} dB");
    // Before the punch-out the take's early note no longer starts, to be cut off by the
    // note that was there: no flam.
    let (was, now) = (at(&cut, 2.98, 2.995), at(&fitted, 2.98, 2.995));
    assert!(was > now + 20.0, "the take's early note before the punch-out: {was:.1} dB, fitted {now:.1} dB");
}

/// A line sung on `hz` at `amp`: a tone that swells and falls back every half second, with
/// a little vibrato, `secs` long.
fn sung_line(hz: f64, amp: f64, secs: f64) -> Vec<f32> {
    let rate = RATE as f64;
    let mut phase = 0.0;
    (0..(secs * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            phase += std::f64::consts::TAU * hz * (1.0 + 0.01 * (std::f64::consts::TAU * 5.0 * t).sin()) / rate;
            let swell = 0.7 + 0.3 * (std::f64::consts::TAU * 2.0 * t).cos();
            (amp * swell * phase.sin()) as f32
        })
        .collect()
}

#[test]
fn a_retake_sung_further_from_the_microphone_is_heard_as_loud_as_what_it_replaced() {
    use moody_core::{Analysis, Recorded, Session, add_recordings};
    use std::sync::Arc;
    // The line as first sung, and a retake of its middle from 2 to 4 s, 7 dB quieter and a
    // tone higher, its file from 1 s on (the pre-roll).
    let first = sung_line(HZ, 0.4, 6.0);
    let mut doc = Doc::of(first.clone());
    let track = doc.track(None, true, |_| {});
    let take = sung_line(HZ * 9.0 / 8.0, 0.4 * 10f64.powf(-7.0 / 20.0), 4.0);
    let id = SourceId::new();
    let file = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames: take.len() as u64 };
    doc.media.insert(id, moody_engine::Audio::new(RATE, vec![take.clone()]));
    let mut s = Session::new(doc.project.clone());
    s.set_analysis(doc.source, Arc::new(Analysis::of(RATE, &[first])));
    add_recordings(&mut s, vec![Recorded { track, source: file, file_start: 1.0, from: 2.0, until: 4.0 }]).unwrap();
    let before = s.project().clone();
    s.set_analysis(id, Arc::new(Analysis::of(RATE, &[take])));
    assert_eq!(s.undo_title(), Some("Match take's level"));
    let after = s.project().clone();
    let render = |doc: &mut Doc, project: Project| {
        doc.project = project;
        let mut engine = doc.engine();
        engine.play();
        mono(&engine.advance_heard(6.0))
    };
    let (dipped, matched) = (render(&mut doc, before), render(&mut doc, after));
    let stereo = |x: &[f32]| -> Vec<f32> { x.iter().flat_map(|s| [*s, *s]).collect() };
    hear("listen-retake-level", "retake-as-sung", &stereo(&dipped), RATE);
    hear("listen-retake-level", "retake-matched", &stereo(&matched), RATE);
    let at = |x: &[f32], from: f64, to: f64| rms_db(&x[(from * RATE as f64) as usize..(to * RATE as f64) as usize]);
    // Over whole swells, either side of the punch-in and inside the retake.
    let around = at(&matched, 1.0, 2.0);
    let (was, now) = (at(&dipped, 2.5, 3.5), at(&matched, 2.5, 3.5));
    assert!((around - was) > 6.0, "as sung, the retake dips: {around:.1} dB around it, {was:.1} dB in it");
    assert!((around - now).abs() < 0.5, "matched: {around:.1} dB around it, {now:.1} dB in it");
}

// ---- The modulation effects: chorus, flanger, phaser, vibrato, tremolo ----------------

/// A guitar strummed once a second, E major then A major, each string a plucked string
/// (Karplus–Strong: noise round a line as long as its period, a little darker each turn),
/// the strings 12 ms apart.
pub(crate) fn strums(secs: f64) -> Vec<f32> {
    let rate = RATE as f64;
    let mut out = vec![0.0f32; (secs * rate) as usize];
    let chords: [&[f64]; 2] = [&[82.41, 123.47, 164.81, 207.65, 246.94, 329.63], &[110.0, 164.81, 220.0, 277.18, 329.63]];
    let mut seed = 0x2468_ace1u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    let mut start = 0usize;
    let mut k = 0;
    while start < out.len() {
        for (s, hz) in chords[k % 2].iter().enumerate() {
            let len = (rate / hz).round() as usize;
            let mut line: Vec<f32> = (0..len).map(|_| noise() * 0.5).collect();
            let from = start + s * (0.012 * rate) as usize;
            let mut last = 0.0;
            for (i, o) in out.iter_mut().skip(from).take(rate as usize).enumerate() {
                let x = line[i % len];
                let y = 0.996 * 0.5 * (x + last);
                last = x;
                line[i % len] = y;
                *o += 0.25 * x;
            }
        }
        start += rate as usize;
        k += 1;
    }
    out
}

#[test]
fn the_modulation_effects_on_a_strummed_guitar_keep_its_level() {
    // Each on the same strums; a listen for whether each sounds as it should, and a measure
    // that none of them loses or adds much: they colour, they do not boost.
    let dry = strums(4.0);
    hear("listen-modulation", "dry", &stereo(&dry), RATE);
    let level = rms_db(&dry);
    let cases: [(&str, &[(&str, f64)]); 6] = [
        ("chorus", &[]),
        ("flanger", &[]),
        ("phaser", &[]),
        ("vibrato", &[("depth", 40.0)]),
        ("tremolo", &[]),
        ("tremolo-harmonic", &[("mode", 1.0), ("note", 7.0)]),
    ];
    for (name, params) in cases {
        let kind = name.split('-').next().unwrap();
        let mut doc = Doc::of(dry.clone());
        doc.track(None, true, |p| p.fx = vec![fx(kind, params)]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(4.0);
        hear("listen-modulation", name, &heard, RATE);
        let wet = rms_db(&mono(&heard));
        // The tremolo takes away by its nature: 70 % depth averages about 4 dB down.
        let floor = if kind == "tremolo" { -7.0 } else { -4.0 };
        assert!(wet - level > floor && wet - level < 3.0, "{name}: {wet:.1} against {level:.1} dB");
    }
}

#[test]
fn a_tremolo_on_eighths_swells_on_each_eighth_of_the_song() {
    // A steady sine, 1/8 at the project's tempo: the top of each swell on an eighth, the
    // bottom 10.5 dB down between them, however far into the song.
    let mut doc = Doc::of(sine(3.0));
    doc.track(None, true, |p| p.fx = vec![fx("tremolo", &[])]);
    let mut engine = doc.engine();
    engine.play();
    let heard = engine.advance_heard(3.0);
    hear("listen-modulation", "tremolo-sine", &heard, RATE);
    let x = mono(&heard);
    let eighth = 60.0 / doc.project.props.tempo.bpm_at(0.0) / 2.0;
    let around = |secs: f64| rms_db(&x[((secs - 0.01) * RATE as f64) as usize..((secs + 0.01) * RATE as f64) as usize]);
    for n in [2.0, 5.0, 9.0] {
        let (top, bottom) = (around(n * eighth), around((n + 0.5) * eighth));
        assert!((top - bottom - 10.5).abs() < 1.5, "eighth {n}: {top:.1} then {bottom:.1} dB");
    }
}

// ---- The drives: overdrive, distortion, fuzz ------------------------------------------

#[test]
fn the_drives_on_a_strummed_guitar_lift_it_without_reaching_full_scale() {
    // A drive compresses: the quiet end of each strum comes up, so the whole is louder, but
    // its peaks stay well under full scale at the default level.
    let dry = strums(4.0);
    let level = rms_db(&dry);
    let cases: [(&str, &[(&str, f64)]); 6] = [
        ("overdrive", &[]),
        ("overdrive-clean", &[("drive", 25.0), ("clean", 50.0)]),
        ("distortion", &[]),
        ("distortion-opamp", &[("clip", 2.0)]),
        ("fuzz", &[]),
        ("fuzz-octave-starved", &[("octave", 1.0), ("bias", 40.0)]),
    ];
    for (name, params) in cases {
        let kind = name.split('-').next().unwrap();
        let mut doc = Doc::of(dry.clone());
        doc.track(None, true, |p| p.fx = vec![fx(kind, params)]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(4.0);
        hear("listen-drives", name, &heard, RATE);
        let wet = rms_db(&mono(&heard));
        let peak = heard.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(wet > level - 3.0 && wet < level + 15.0, "{name}: {wet:.1} against {level:.1} dB");
        assert!(peak < 0.7, "{name}: peak {peak}");
    }
}

// ---- The cab: Moody's own, after a distortion -----------------------------------------

#[test]
fn a_distorted_guitar_through_each_of_moodys_cabs_loses_its_fizz() {
    let dry = strums(4.0);
    let fizz = |x: &[f32]| splatter_db(&mono(x), RATE, 8000.0);
    let mut doc = Doc::of(dry.clone());
    doc.track(None, true, |p| p.fx = vec![fx("distortion", &[])]);
    let mut engine = doc.engine();
    engine.play();
    let bare = engine.advance_heard(4.0);
    hear("listen-cabs", "distortion-no-cab", &bare, RATE);
    for (n, name) in ["1x12-open", "2x12-open", "4x12-closed", "2x10-tweed"].into_iter().enumerate() {
        let mut doc = Doc::of(dry.clone());
        doc.track(None, true, |p| p.fx = vec![fx("distortion", &[]), fx("cab", &[("response_a", n as f64), ("blend", 0.0)])]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(4.0);
        hear("listen-cabs", name, &heard, RATE);
        assert!(fizz(&heard) < fizz(&bare) - 15.0, "{name}: {:.1} against {:.1} dB", fizz(&heard), fizz(&bare));
        let (wet, was) = (rms_db(&mono(&heard)), rms_db(&mono(&bare)));
        assert!((wet - was).abs() < 8.0, "{name}: {wet:.1} against {was:.1} dB");
    }
}

// ---- The amp: Moody's voices into a cab ------------------------------------------------

#[test]
fn a_strummed_guitar_through_each_amp_voice_and_a_cab() {
    let dry = strums(4.0);
    for (n, name) in ["clean", "crunch", "lead", "bass"].into_iter().enumerate() {
        let mut doc = Doc::of(dry.clone());
        doc.track(None, true, |p| p.fx = vec![fx("amp", &[("model", n as f64)]), fx("cab", &[])]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(4.0);
        hear("listen-amps", name, &heard, RATE);
        let peak = heard.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let level = rms_db(&mono(&heard));
        assert!(peak < 0.9 && level > -40.0, "{name}: peak {peak}, {level:.1} dB");
    }
}

// ---- Wah, octaver and synth ---------------------------------------------------------------

/// Single plucked notes, one string at a time: E2 G2 A2 B2 D3 E3, half a second each.
fn riff(secs: f64) -> Vec<f32> {
    let rate = RATE as f64;
    let mut out = vec![0.0f32; (secs * rate) as usize];
    let notes = [82.41, 98.0, 110.0, 123.47, 146.83, 164.81];
    let mut seed = 0x1357_9bdfu32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    let step = (0.5 * rate) as usize;
    for (k, from) in (0..out.len()).step_by(step).enumerate() {
        let hz = notes[k % notes.len()];
        let len = (rate / hz).round() as usize;
        let mut line: Vec<f32> = (0..len).map(|_| noise()).collect();
        let mut last = 0.0;
        // Damped by the next note's start, as a picking hand does.
        for (i, o) in out.iter_mut().skip(from).take(step).enumerate() {
            let x = line[i % len];
            line[i % len] = 0.997 * 0.5 * (x + last);
            last = x;
            *o += 0.4 * x;
        }
    }
    out
}

#[test]
fn a_riff_and_strums_through_the_wah_the_octaver_and_the_synth() {
    let cases: [(&str, Vec<f32>, Vec<FxSlot>); 6] = [
        ("wah-auto", riff(6.0), vec![fx("wah", &[("mode", 1.0)])]),
        ("wah-note", strums(6.0), vec![fx("overdrive", &[]), fx("wah", &[("mode", 2.0), ("note", 7.0)])]),
        ("octaver-analog", riff(6.0), vec![fx("octaver", &[("sub_2", 50.0)])]),
        ("octaver-poly", strums(6.0), vec![fx("octaver", &[("mode", 1.0)])]),
        ("synth-saw", riff(6.0), vec![fx("synth", &[])]),
        ("synth-sub", riff(6.0), vec![fx("synth", &[("wave", 2.0), ("octave", 2.0), ("resonance", 60.0)])]),
    ];
    for (name, dry, chain) in cases {
        let mut doc = Doc::of(dry);
        doc.track(None, true, |p| p.fx = chain);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(6.0);
        hear("listen-guitar", name, &heard, RATE);
        let peak = heard.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let level = rms_db(&mono(&heard));
        assert!(peak < 1.0 && level > -40.0, "{name}: peak {peak}, {level:.1} dB");
    }
}

/// A pedal board's node of `kind` with `params`.
fn node(id: u32, kind: &str, params: &[(&str, f64)], x: f32) -> moody_model::board::Node {
    let params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    moody_model::board::Node { id, kind: FxKind::Builtin { name: kind.into(), params }, on: true, x, y: 0.0, file: None }
}

#[test]
fn a_riff_and_strums_through_a_pedal_board_rig() {
    use moody_model::board::{Board, Cable, IN, OUT};
    // Drive into an amp and a cab, then split: the chorus on one side, a delay on the other,
    // mixed back.
    let nodes = vec![
        node(2, "overdrive", &[("drive", 45.0)], 0.0),
        node(3, "amp", &[], 140.0),
        node(4, "cab", &[], 280.0),
        node(5, "split", &[], 420.0),
        node(6, "chorus", &[], 560.0),
        node(7, "delay", &[("mix", 25.0)], 560.0),
        node(8, "mix", &[], 700.0),
    ];
    let cables = [
        (IN, 0, 2, 0),
        (2, 0, 3, 0),
        (3, 0, 4, 0),
        (4, 0, 5, 0),
        (5, 0, 6, 0),
        (5, 1, 7, 0),
        (6, 0, 8, 0),
        (7, 0, 8, 1),
        (8, 0, OUT, 0),
    ];
    let board = Board { nodes, cables: cables.iter().map(|&(f, o, t, i)| Cable::new(f, o, t, i)).collect(), ..Board::default() };
    board.check().unwrap();
    for (name, dry) in [("board-riff", riff(6.0)), ("board-strums", strums(6.0))] {
        let slot = FxSlot { board: Some(Box::new(board.clone())), ..fx("board", &[("out_level", -8.0)]) };
        let mut doc = Doc::of(dry);
        doc.track(None, true, |p| p.fx = vec![slot]);
        let mut engine = doc.engine();
        engine.play();
        let heard = engine.advance_heard(6.0);
        hear("listen-guitar", name, &heard, RATE);
        let peak = heard.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let level = rms_db(&mono(&heard));
        assert!(peak < 1.0 && level > -40.0, "{name}: peak {peak}, {level:.1} dB");
    }
}

#[test]
fn a_modular_synth_plays_a_line_and_its_chords() {
    use moody_model::board::{Board, Cable, MidiCable, OUT, Wire};
    // MIDI in → MIDI to CV (four voices, a little glide) → two saws a cent apart → a low pass
    // that its envelope opens → a VCA its envelope opens → Voices; a slow LFO on the cutoff.
    let wire = |from: u32, out: u8, to: u32, value: &str, amount: f64| Wire { from, out, to, value: value.into(), amount };
    let nodes = vec![
        node(2, "midi_in", &[], 0.0),
        node(3, "midi_cv", &[("voices", 3.0), ("glide", 20.0)], 140.0),
        node(4, "osc", &[("wave", 0.0), ("level", -6.0)], 280.0),
        node(5, "osc", &[("wave", 0.0), ("pitch", 0.07), ("level", -6.0)], 280.0),
        node(6, "filter", &[("cutoff", 300.0), ("resonance", 30.0), ("slope", 1.0)], 420.0),
        node(7, "env", &[("attack", 3.0), ("decay", 350.0), ("sustain", 30.0), ("release", 250.0)], 420.0),
        node(8, "env", &[("attack", 5.0), ("decay", 600.0), ("sustain", 70.0), ("release", 300.0)], 420.0),
        node(9, "vca", &[("output", -9.0)], 560.0),
        node(10, "voices", &[("spread", 60.0)], 700.0),
        node(11, "lfo", &[("rate", 0.3)], 280.0),
    ];
    let cables = [(4, 0, 6, 0), (5, 0, 6, 0), (6, 0, 9, 0), (9, 0, 10, 0), (10, 0, OUT, 0)];
    let board = Board {
        nodes,
        cables: cables.iter().map(|&(f, o, t, i)| Cable::new(f, o, t, i)).collect(),
        wires: vec![
            wire(3, 0, 4, "pitch", 1.0),
            wire(3, 0, 5, "pitch", 1.0),
            wire(3, 1, 7, "gate", 1.0),
            wire(3, 1, 8, "gate", 1.0),
            wire(7, 0, 6, "cutoff", 0.45),
            wire(11, 0, 6, "cutoff", 0.05),
            wire(8, 0, 9, "level", 1.0),
        ],
        midi: vec![MidiCable { from: 2, to: 3 }],
        ..Board::default()
    };
    board.check().unwrap();
    let mut song = crate::midi::Song::new();
    song.project.tracks[0].props.fx = vec![FxSlot { board: Some(Box::new(board)), ..FxSlot::new(FxKind::builtin("board")) }];
    // A bass line in eighths, then a chord held.
    let eighth = PPQ / 2;
    let mut notes: Vec<Note> = [36u8, 36, 48, 36, 39, 36, 46, 43]
        .iter()
        .enumerate()
        .map(|(i, p)| Note::new(i as i64 * eighth, eighth - 60, *p, 100))
        .collect();
    notes.extend([60u8, 63, 67].iter().map(|p| Note::new(4 * PPQ, 3 * PPQ, *p, 90)));
    song.item(Clip::new(notes, vec![]), 0.0, 4.5);
    let out =
        moody_engine::render(song.plan_in(&mut moody_engine::Rack::new(crate::midi::factory(song.heard.clone()))), 0.0, 4.5);
    hear("listen-modular", "line-and-chord", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    let level = rms_db(&mono(&out));
    assert!(peak < 1.0 && level > -40.0, "peak {peak}, {level:.1} dB");
}

#[test]
fn a_modular_sequencer_plays_itself_in_key_and_a_second_modular_an_octave_down() {
    // As `track.add_instrument` makes it: Sequencer → Quantize → a saw, and its MIDI out
    // playing the Bass track's own Modular; the song in A minor at 112 bpm.
    let mut s = moody_core::Session::new(Project::new());
    s.run("track.add_instrument", serde_json::json!({ "kind": "modular_sequencer" })).unwrap();
    let mut project = s.project().clone();
    project.props.keys = vec![KeyChange { bar: 0, key: Key::new(9, Scale::Minor) }];
    project.props.tempo = moody_model::TempoMap::constant(112.0, 4, 4).unwrap();
    let mut kernels = moody_engine::KernelCache::default();
    let rack = &mut moody_engine::Rack::new(crate::midi::factory(Default::default()));
    let plan = moody_engine::compile_in(
        &project,
        &moody_engine::Media::new(),
        RATE as f64,
        moody_engine::Quality::Offline,
        &mut kernels,
        rack,
    );
    let out = moody_engine::render(std::sync::Arc::new(plan), 0.0, 8.6);
    hear("listen-modular", "sequencer-and-bass", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    let level = rms_db(&mono(&out));
    assert!(peak < 1.0 && level > -40.0, "peak {peak}, {level:.1} dB");
}

#[test]
fn a_frozen_folder_sounds_as_the_live_one_and_its_send_and_fader_still_act() {
    // Plucks on two tracks of a folder, one through a delay, one through a saturator and
    // sending to a reverb outside the folder; the folder itself has a limiter. Live, then
    // frozen: the same to the ear and to the measure. Then, frozen still, the send turned
    // up 10 dB and the folder's fader down 12: more reverb, less of the folder.
    let mut doc = Doc::of(plucks(2.0));
    let room = doc.track(None, false, |p| p.fx = vec![fx("reverb", &[("decay", 1.5), ("mix", 100.0)])]);
    let folder = doc.track(None, false, |p| p.fx = vec![fx("limiter", &[("input", 6.0)])]);
    doc.track(Some(folder), true, |p| {
        p.fx = vec![fx("delay", &[("time", 0.18), ("feedback", 40.0), ("mix", 40.0)])];
        p.pan = -0.6;
    });
    let send = Send::new(room, -12.0);
    let id = send.id;
    let sender = doc.track(Some(folder), true, |p| {
        p.fx = vec![fx("saturator", &[("drive", 12.0)])];
        (p.pan, p.gain_db) = (0.6, -6.0);
        p.sends = vec![send];
    });
    let play = |doc: &Doc| {
        let mut engine = doc.engine();
        engine.play();
        engine.advance_heard(5.0)
    };
    let live = play(&doc);
    // Frozen as the window does it: the files rendered, read, then the folder marked.
    let dir = tempfile::tempdir().unwrap();
    let planned = moody_engine::freeze::planned(&doc.project, doc.project.track(folder).unwrap());
    let job = moody_engine::freeze::job_of(&doc.project, folder, &planned, dir.path(), RATE, &doc.media).unwrap();
    let plan = std::sync::Arc::new(job.compile(&mut moody_engine::Rack::new(moody_engine::builtins())));
    moody_engine::render::run(&job, &plan, &Default::default(), &[], |_, r| {
        assert_eq!(r.outcome, moody_engine::render::Outcome::Wrote)
    });
    assert_eq!(planned.taps.len(), 1, "the sender's file beside the folder's");
    for id in planned.files() {
        let mut audio = moody_engine::Audio::load_wav(&moody_engine::freeze::path(dir.path(), id)).unwrap();
        moody_engine::freeze::trim(&mut audio);
        doc.media.insert(id, audio);
    }
    let mut props = doc.project.track(folder).unwrap().props.clone();
    props.freeze = Some(planned);
    Op::SetTrack { id: folder, props }.apply(&mut doc.project).unwrap();
    let frozen = play(&doc);
    // Live, the device hears the folder as late as its limiter looks ahead; the file has
    // that latency dropped, as a render does. Lined up by the frame where each begins.
    let begins = |x: &[f32]| x.iter().position(|s| s.abs() > 1e-4).unwrap() / 2;
    let late = begins(&live) - begins(&frozen);
    assert!(late > 0 && late < RATE as usize / 50, "live is the limiter's latency late: {late} frames");
    let diff: Vec<f32> = live[2 * late..].iter().zip(&frozen).map(|(a, b)| a - b).collect();
    hear("listen-frozen-folder", "live", &live, RATE);
    hear("listen-frozen-folder", "frozen", &frozen, RATE);
    hear("listen-frozen-folder", "difference", &diff, RATE);
    let under = rms_db(&mono(&diff)) - rms_db(&mono(&live));
    println!("frozen folder against live on the engine: the difference is {under:.1} dB under the music");
    assert!(under < -100.0, "frozen and live differ: {under:.1} dB under the music");
    // With the folder's fader all the way down only the reverb is left: the send alone.
    let with = |doc: &mut Doc, send_db: f64, fader_db: f64| {
        let mut props = doc.project.track(sender).unwrap().props.clone();
        props.sends.iter_mut().find(|s| s.id == id).unwrap().gain_db = send_db;
        Op::SetTrack { id: sender, props }.apply(&mut doc.project).unwrap();
        let mut props = doc.project.track(folder).unwrap().props.clone();
        props.gain_db = fader_db;
        Op::SetTrack { id: folder, props }.apply(&mut doc.project).unwrap();
        play(doc)
    };
    let (quiet, louder) = (with(&mut doc, -12.0, -120.0), with(&mut doc, -2.0, -120.0));
    let more = rms_db(&mono(&louder)) - rms_db(&mono(&quiet));
    let moved = with(&mut doc, -2.0, -12.0);
    hear("listen-frozen-folder", "frozen-send-up-10-fader-down-12", &moved, RATE);
    let head = |x: &[f32]| rms_db(&mono(x)[..RATE as usize / 20]);
    let less = head(&moved) - head(&frozen);
    println!("frozen, the send up 10 dB: the reverb {more:+.1} dB; the fader down 12: the first pluck {less:+.1} dB");
    assert!((more - 10.0).abs() < 0.1, "the send's level acts on the frozen folder: {more:+.1} dB");
    assert!(less < -6.0 && less > -12.5, "the folder's fader acts on it: {less:+.1} dB");
}

/// A project with `track.add_instrument`'s track of `kind`, playing `notes` (start in
/// sixteenths, key, velocity, length in sixteenths) at 100 bpm; and what it plays.
fn instrument_song(kind: &str, change: impl FnOnce(&mut TrackProps), notes: &[(i64, u8, u8, i64)], secs: f64) -> Vec<f32> {
    let mut s = moody_core::Session::new(Project::new());
    s.run("track.add_instrument", serde_json::json!({ "kind": kind })).unwrap();
    let mut project = s.project().clone();
    project.props.tempo = moody_model::TempoMap::constant(100.0, 4, 4).unwrap();
    let id = project.tracks[0].id;
    let mut props = project.track(id).unwrap().props.clone();
    change(&mut props);
    Op::SetTrack { id, props }.apply(&mut project).unwrap();
    let six = PPQ / 4;
    let clip =
        Clip::new(notes.iter().map(|&(at, key, vel, len)| Note::new(at * six, len * six - 10, key, vel)).collect(), vec![]);
    let lane = project.tracks[0].lanes[0].id;
    Op::InsertItem { lane, item: Item::new_midi(clip, 0.0, secs) }.apply(&mut project).unwrap();
    let mut kernels = moody_engine::KernelCache::default();
    let rack = &mut moody_engine::Rack::new(moody_engine::builtins());
    let plan = moody_engine::compile_in(
        &project,
        &moody_engine::Media::new(),
        RATE as f64,
        moody_engine::Quality::Offline,
        &mut kernels,
        rack,
    );
    moody_engine::render(std::sync::Arc::new(plan), 0.0, secs)
}

#[test]
fn the_piano_repeats_a_note_and_rings_a_pedalled_chord() {
    // At 100 bpm, in sixteenths: a note repeated in eighths over a held bass (each strike
    // should differ a little), a chord let ring under the sustain pedal, then low octaves
    // struck hard (where the wires' stretch and their phantom partials are heard most).
    let mut notes: Vec<(i64, u8, u8, i64)> = vec![(0, 50, 70, 16)];
    notes.extend((0..8).map(|k| (2 * k, 76, [74, 70, 78, 72, 76, 69, 75, 71][k as usize], 2)));
    notes.extend([(18, 50, 80, 2), (19, 57, 76, 2), (20, 62, 78, 2), (21, 65, 82, 2), (22, 69, 90, 10)]);
    notes.extend([(32, 38, 110, 8), (32, 50, 105, 8), (32, 57, 100, 8), (32, 62, 104, 8), (32, 65, 100, 8), (32, 69, 112, 8)]);
    notes.extend([(44, 21, 120, 4), (44, 33, 120, 4), (48, 26, 124, 8), (48, 38, 124, 8)]);
    let six = PPQ / 4;
    let pedal = |at: i64, value: u16| Control { at: at * six, ch: 0, kind: ControlKind::Cc(64), value };
    let controls = vec![pedal(17, 127), pedal(31, 0), pedal(32, 127), pedal(43, 0), pedal(48, 127)];
    let secs = 12.0;
    let mut s = moody_core::Session::new(Project::new());
    s.run("track.add_instrument", serde_json::json!({ "kind": "piano" })).unwrap();
    let mut project = s.project().clone();
    project.props.tempo = moody_model::TempoMap::constant(100.0, 4, 4).unwrap();
    let clip =
        Clip::new(notes.iter().map(|&(at, key, vel, len)| Note::new(at * six, len * six - 10, key, vel)).collect(), controls);
    let lane = project.tracks[0].lanes[0].id;
    Op::InsertItem { lane, item: Item::new_midi(clip, 0.0, secs) }.apply(&mut project).unwrap();
    let mut kernels = moody_engine::KernelCache::default();
    let rack = &mut moody_engine::Rack::new(moody_engine::builtins());
    let media = moody_engine::Media::new();
    let plan = moody_engine::compile_in(&project, &media, RATE as f64, moody_engine::Quality::Offline, &mut kernels, rack);
    let out = moody_engine::render(std::sync::Arc::new(plan), 0.0, secs);
    hear("listen-instruments", "piano", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(peak < 1.0 && rms_db(&mono(&out)) > -40.0, "peak {peak}");
}

#[test]
fn the_drum_machine_plays_a_beat_on_the_moody_kit() {
    // Two bars at 100 bpm: kick, snare and clap, closed hats with an open one choked, a
    // fill on the toms, a crash over the next downbeat, a ride, the rim, cowbell and shaker.
    let mut notes = Vec::new();
    for bar in 0..2i64 {
        let b = bar * 16;
        notes.extend([(b, 36, 120, 1), (b + 6, 36, 100, 1), (b + 10, 36, 110, 1), (b + 4, 38, 115, 1), (b + 12, 38, 115, 1)]);
        notes.extend((0..16).step_by(2).map(|k| (b + k, 42, if k % 4 == 0 { 100 } else { 70 }, 1)));
        notes.push((b + 14, 46, 90, 1));
    }
    notes.retain(|n| !(n.0 >= 28 && n.1 == 42));
    notes.extend([(12, 39, 90, 1), (2, 37, 70, 1), (9, 56, 60, 1), (24, 70, 60, 1), (26, 70, 50, 1)]);
    notes.extend([(28, 50, 110, 1), (29, 47, 110, 1), (30, 45, 115, 1), (31, 45, 120, 1), (32, 49, 120, 1), (32, 36, 127, 1)]);
    notes.extend((16..28).step_by(2).map(|k| (k, 51, 70, 1)));
    let out = instrument_song("drums", |_| {}, &notes, 5.2);
    hear("listen-instruments", "moody-kit-beat", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    let level = rms_db(&mono(&out));
    assert!(peak < 1.0 && level > -30.0, "peak {peak}, {level:.1} dB");
}

/// Each pad of a Drum machine with `kit` hit once, a beat apart, then `beat` (as
/// `instrument_song` takes notes): what both sound like, and their levels asserted.
fn kit_demo(kit: &str, beat: &[(i64, u8, u8, i64)]) {
    let pads = moody_dsp::fx::drums::Kit::of(kit).unwrap().pads();
    let tour: Vec<(i64, u8, u8, i64)> = pads.iter().enumerate().map(|(n, p)| (n as i64 * 4, p.0, 110, 1)).collect();
    let kind = format!("drums:{kit}");
    let out = instrument_song(&kind, |_| {}, &tour, pads.len() as f64 * 0.6 + 1.5);
    hear("listen-instruments", &format!("{kit}-kit-tour"), &out, RATE);
    let quiet = pads.iter().enumerate().map(|(n, p)| {
        let from = (n as f64 * 0.6 * RATE as f64) as usize * 2;
        (p.1, rms_db(&mono(&out[from..(from + RATE as usize / 5 * 2).min(out.len())])))
    });
    for (name, level) in quiet {
        assert!(level > -40.0, "{kit}: {name} is heard, {level:.1} dB");
    }
    let out = instrument_song(&kind, |_| {}, beat, 5.2);
    hear("listen-instruments", &format!("{kit}-kit-beat"), &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    let level = rms_db(&mono(&out));
    assert!(peak < 1.0 && level > -30.0, "{kit}: peak {peak}, {level:.1} dB");
}

#[test]
fn the_boom_kit_plays_its_pads_and_a_beat() {
    // A slow-feeling groove: the long kick off the beat, clap and snare, eighth hats, the
    // cowbell and clave, congas answering, the cymbal over the next downbeat.
    let mut notes = Vec::new();
    for bar in 0..2i64 {
        let b = bar * 16;
        notes.extend([(b, 36, 127, 1), (b + 7, 36, 100, 1), (b + 10, 36, 115, 1), (b + 4, 38, 110, 1), (b + 12, 39, 110, 1)]);
        notes.extend((0..16).step_by(2).map(|k| (b + k, 42, if k % 4 == 0 { 100 } else { 65 }, 1)));
        notes.extend([(b + 3, 75, 70, 1), (b + 11, 75, 70, 1), (b + 14, 46, 85, 1)]);
    }
    notes.extend([(6, 56, 60, 1), (22, 56, 60, 1), (26, 64, 100, 1), (27, 63, 100, 1), (29, 62, 100, 1), (30, 64, 110, 1)]);
    notes.extend([(28, 50, 100, 1), (31, 45, 110, 1), (32, 49, 110, 1), (32, 36, 127, 1)]);
    kit_demo("boom", &notes);
}

#[test]
fn the_punch_kit_plays_its_pads_and_a_beat() {
    // Four on the floor, clap on two and four, open hats on the offbeats, closed sixteenths,
    // a ride in the second bar, a tom fill and a crash.
    let mut notes = Vec::new();
    for bar in 0..2i64 {
        let b = bar * 16;
        notes.extend((0..16).step_by(4).map(|k| (b + k, 36, 120, 1)));
        notes.extend([(b + 4, 39, 110, 1), (b + 12, 39, 110, 1), (b + 12, 38, 90, 1)]);
        notes.extend((2..16).step_by(4).map(|k| (b + k, 46, 90, 1)));
        notes.extend([1, 3, 5, 7, 9, 11, 13, 15].map(|k| (b + k, 42, 60, 1)));
    }
    notes.retain(|n| !(n.0 >= 28 && n.0 < 32 && n.1 != 36));
    notes.extend((16..28).step_by(2).map(|k| (k, 51, 70, 1)));
    notes.extend([(28, 50, 110, 1), (29, 47, 110, 1), (30, 45, 115, 1), (31, 37, 90, 1), (32, 49, 120, 1), (32, 36, 127, 1)]);
    kit_demo("punch", &notes);
}

#[test]
fn the_tick_kit_plays_its_pads_and_a_beat() {
    // A small, busy box: sixteenth hats with accents, snare on two and four, toms in the
    // second bar, the cymbal at the end.
    let mut notes = Vec::new();
    for bar in 0..2i64 {
        let b = bar * 16;
        notes.extend([(b, 36, 120, 1), (b + 8, 36, 110, 1), (b + 11, 36, 90, 1), (b + 4, 38, 110, 1), (b + 12, 38, 110, 1)]);
        notes.extend((0..16).map(|k| (b + k, 42, if k % 4 == 2 { 110 } else { 60 }, 1)));
    }
    notes.retain(|n| !(n.1 == 42 && (n.0 == 14 || n.0 == 30)));
    notes.extend([
        (14, 46, 90, 1),
        (26, 50, 100, 1),
        (27, 50, 90, 1),
        (29, 45, 110, 1),
        (30, 45, 110, 1),
        (32, 49, 110, 1),
        (32, 36, 120, 1),
    ]);
    kit_demo("tick", &notes);
}

#[test]
fn the_sampler_plays_a_plucked_tone_over_the_keys() {
    // A pluck on A3 with a few harmonics, written as a WAV the sampler is given: a line and
    // a chord, the root found nowhere but set to A3.
    let dir = std::env::temp_dir().join(format!("moody-listen-sampler-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pluck.wav");
    let pluck: Vec<f32> = (0..(1.5 * RATE as f64) as usize)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let tone: f64 = (1..6).map(|h| (std::f64::consts::TAU * 220.0 * h as f64 * t).sin() / (h * h) as f64).sum();
            (0.4 * tone * (-t * 3.0).exp() * (t / 0.002).min(1.0)) as f32
        })
        .collect();
    moody_engine::save_wav(&file, RATE, &pluck.iter().flat_map(|x| [*x, *x]).collect::<Vec<_>>()).unwrap();
    let path = file.to_string_lossy().into_owned();
    let notes = [(0, 57, 110, 2), (2, 60, 90, 2), (4, 64, 100, 2), (6, 69, 110, 4), (10, 67, 90, 2), (12, 64, 100, 4)];
    let mut all = notes.to_vec();
    all.extend([(16, 57, 100, 8), (16, 60, 90, 8), (16, 64, 90, 8)]);
    let out = instrument_song(
        "sampler",
        |p| {
            p.fx[0].file = Some(path.clone());
            if let FxKind::Builtin { params, .. } = &mut p.fx[0].kind {
                params.insert("root".into(), 57.0);
                params.insert("release".into(), 400.0);
            }
        },
        &all,
        4.0,
    );
    hear("listen-instruments", "sampler-pluck", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    let level = rms_db(&mono(&out));
    assert!(peak < 1.0 && level > -35.0, "peak {peak}, {level:.1} dB");
}

#[test]
fn the_sampler_keeps_a_phrase_in_length_over_the_keys() {
    // A rising tone with vibrato, 1.2 s, played as recorded, a fifth and an octave up and an
    // octave down, each as long as the root: Keep length moves the pitch, never the length.
    let dir = std::env::temp_dir().join(format!("moody-listen-keep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("phrase.wav");
    let rate = RATE as f64;
    let mut phase = 0.0f64;
    let phrase: Vec<f32> = (0..(1.2 * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            let hz = 220.0 * (1.0 + 0.12 * t) * (1.0 + 0.01 * (std::f64::consts::TAU * 5.5 * t).sin());
            phase += std::f64::consts::TAU * hz / rate;
            let tone: f64 = (1..8).map(|h| (phase * h as f64).sin() / h as f64).sum();
            (0.25 * tone * (t / 0.01).min(1.0) * ((1.2 - t) / 0.05).min(1.0)) as f32
        })
        .collect();
    moody_engine::save_wav(&file, RATE, &phrase.iter().flat_map(|x| [*x, *x]).collect::<Vec<_>>()).unwrap();
    let path = file.to_string_lossy().into_owned();
    let notes = [(0, 57, 110, 8), (8, 64, 110, 8), (16, 69, 110, 8), (24, 45, 110, 8)];
    let out = instrument_song(
        "sampler",
        |p| {
            p.fx[0].file = Some(path.clone());
            if let FxKind::Builtin { params, .. } = &mut p.fx[0].kind {
                params.insert("root".into(), 57.0);
                params.insert("plays".into(), 0.0);
                params.insert("pitch".into(), 1.0);
            }
        },
        &notes,
        5.2,
    );
    hear("listen-instruments", "sampler-keep-length", &out, RATE);
    let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(peak < 1.0 && rms_db(&mono(&out)) > -35.0, "peak {peak}");
}

#[test]
fn a_pad_on_a_track_of_its_own_is_heard_there_and_not_in_the_kit() {
    // The snare alone, four times, on a kit whose snare plays on a track of its own.
    let render_with = |own_muted: bool| {
        let mut s = moody_core::Session::new(Project::new());
        s.run("track.add_instrument", serde_json::json!({ "kind": "drums" })).unwrap();
        let fx = s.project().tracks[0].props.fx[0].id.to_string();
        s.run("drums.pad_to_track", serde_json::json!({ "fx": fx, "pad": 3 })).unwrap();
        let mut project = s.project().clone();
        project.props.tempo = moody_model::TempoMap::constant(100.0, 4, 4).unwrap();
        let notes = (0..4).map(|k| Note::new(k * PPQ, PPQ / 2, 38, 110)).collect();
        let lane = project.tracks[0].lanes[0].id;
        Op::InsertItem { lane, item: Item::new_midi(Clip::new(notes, vec![]), 0.0, 3.0) }.apply(&mut project).unwrap();
        if own_muted {
            let id = project.tracks[1].id;
            let mut props = project.tracks[1].props.clone();
            props.mute = true;
            Op::SetTrack { id, props }.apply(&mut project).unwrap();
        }
        let mut kernels = moody_engine::KernelCache::default();
        let rack = &mut moody_engine::Rack::new(moody_engine::builtins());
        let plan = moody_engine::compile_in(
            &project,
            &moody_engine::Media::new(),
            RATE as f64,
            moody_engine::Quality::Offline,
            &mut kernels,
            rack,
        );
        moody_engine::render(std::sync::Arc::new(plan), 0.0, 3.0)
    };
    let heard = render_with(false);
    hear("listen-instruments", "snare-on-its-own-track", &heard, RATE);
    assert!(rms_db(&mono(&heard)) > -40.0, "the snare is heard: {:.1} dB", rms_db(&mono(&heard)));
    let muted = render_with(true);
    assert!(muted.iter().all(|x| x.abs() < 1e-4), "with its track muted, nothing: the kit does not play it");
}

#[test]
fn clicks_pitched_one_by_one_sound_at_their_pitch_and_the_others_as_before() {
    // A chord a bar, on the beep, the block and the rim: each click at its own pitch.
    let tune = [[0, 4, 7, 12], [5, 9, 12, 9], [7, 11, 2, 11], [0, -5, -8, -12]];
    let render = |sound: ClickSound, pitched: bool| {
        let mut doc = Doc::of(vec![0.0; 100]);
        let track = doc.track(None, false, |_| {});
        let mut pattern = ClickPattern { sound, ..ClickPattern::default() };
        if pitched {
            for (bar, pitches) in tune.iter().enumerate() {
                let bar = bar as u32;
                let pitches = pitches.iter().map(|p| Some(*p as i8)).collect();
                pattern.set_bar(bar, Some(BarClick { bar, subdivision: 1, levels: vec![1.0, 0.6, 0.6, 0.6], pitches }));
            }
        }
        let lane = doc.project.track(track).unwrap().lanes[0].id;
        Op::InsertItem { lane, item: Item::click(pattern, 0.0, 8.0) }.apply(&mut doc.project).unwrap();
        let mut engine = doc.engine();
        engine.play();
        engine.advance_heard(8.0)
    };
    // The pitch of a click by its zero crossings upwards, over its loud first 10 ms.
    let hz = |x: &[f32], at: f64| {
        let from = (at * RATE as f64) as usize;
        let to = from + RATE as usize / 100;
        let ups: Vec<f64> = (from..to)
            .filter(|i| x[*i] <= 0.0 && x[*i + 1] > 0.0)
            .map(|i| i as f64 + x[i] as f64 / (x[i] - x[i + 1]) as f64)
            .collect();
        (ups.len() - 1) as f64 * RATE as f64 / (ups[ups.len() - 1] - ups[0])
    };
    let beep = render(ClickSound::Beep, true);
    let heard = mono(&beep);
    for (n, pitch) in tune.iter().flatten().enumerate() {
        let (want, got) = (1000.0 * (*pitch as f64 / 12.0).exp2(), hz(&heard, n as f64 * 0.5));
        assert!((got / want - 1.0).abs() < 0.02, "click {n}: {got:.0} Hz, not {want:.0}");
    }
    hear("click_pitches", "beep", &beep, RATE);
    hear("click_pitches", "block", &render(ClickSound::Block, true), RATE);
    hear("click_pitches", "rim", &render(ClickSound::Rim, true), RATE);
    // Without pitches an accent is a fifth up, as it always was.
    let plain = mono(&render(ClickSound::Beep, false));
    assert!((hz(&plain, 0.0) / 1500.0 - 1.0).abs() < 0.02 && (hz(&plain, 0.5) / 1000.0 - 1.0).abs() < 0.02);
}

#[test]
fn a_click_sounded_from_the_window_is_heard_once_while_the_transport_stands() {
    let mut doc = Doc::of(vec![0.0; 100]);
    doc.track(None, false, |_| {});
    let mut engine = doc.engine();
    engine.advance_heard(0.1);
    engine.try_click(ClickSound::Beep, Some(12), 0.6, -6.0);
    let heard = mono(&engine.advance_heard(0.5));
    let last = heard.iter().rposition(|x| *x != 0.0).expect("nothing was heard");
    let first = heard.iter().position(|x| *x != 0.0).unwrap();
    assert!((0.02..0.031).contains(&((last - first) as f64 / RATE as f64)), "one click of 30 ms");
    let peak = heard.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((peak - 0.55 * 0.6 * 0.501).abs() < 0.01, "{peak}");
    assert!(!engine.playing());
}
