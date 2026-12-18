use moody_model::*;

fn point(beat: f64, bpm: f64, ramp: bool) -> TempoPoint {
    TempoPoint::new(beat, bpm, ramp)
}

fn signature(bar: u32, beats_per_bar: u32, beat_unit: u32) -> Signature {
    Signature { bar, beats_per_bar, beat_unit }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// A small deterministic generator, so that the property tests need no dependency and
/// fail the same way every time.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A map with a mix of steps, rises, falls and signature changes.
fn random_map(rng: &mut Lcg) -> TempoMap {
    let mut points = Vec::new();
    let mut beat = 0.0;
    for _ in 0..1 + (rng.next() * 8.0) as usize {
        points.push(point(beat, 20.0 + rng.next() * 380.0, rng.next() < 0.5));
        beat += 0.25 + (rng.next() * 32.0).floor() / 2.0;
    }
    let mut signatures = Vec::new();
    let mut bar = 0;
    for _ in 0..1 + (rng.next() * 5.0) as usize {
        let unit = [2, 4, 8, 16][(rng.next() * 4.0) as usize];
        signatures.push(signature(bar, 1 + (rng.next() * 12.0) as u32, unit));
        bar += 1 + (rng.next() * 6.0) as u32;
    }
    TempoMap::new(points, signatures).unwrap()
}

#[test]
fn a_constant_120_in_4_4_puts_bar_n_at_2n_seconds() {
    let map = TempoMap::default();
    for n in 0..100 {
        assert_eq!(map.bar_start_secs(n), 2.0 * n as f64);
        assert!(near(map.bar_at_secs(2.0 * n as f64 + 1.0), n as f64 + 0.5));
    }
    assert_eq!(map.bar_at(9.0), (2, 1.0));
    assert_eq!(map.bpm_at(1000.0), 120.0);
}

#[test]
fn a_ramp_takes_the_time_its_closed_form_says() {
    // T(b) = 60 + 15·b over 4 beats: ∫ 60/T db = 60/15 · ln(120/60) = 4·ln 2.
    let map = TempoMap::new(vec![point(0.0, 60.0, true), point(4.0, 120.0, false)], vec![signature(0, 4, 4)]).unwrap();
    assert!(near(map.secs_at(4.0), 4.0 * 2f64.ln()));
    assert!(near(map.bpm_at(2.0), 90.0));
    // Halfway in beats is 4·ln 1.5 seconds in, which is less than halfway in time.
    assert!(near(map.secs_at(2.0), 4.0 * 1.5f64.ln()));
    // After the ramp it holds at 120.
    assert!(near(map.secs_at(8.0), 4.0 * 2f64.ln() + 2.0));
    assert!(near(map.beat_at(4.0 * 2f64.ln() + 2.0), 8.0));

    // Slowing down is the same curve the other way: 60/(−15) · ln(60/120).
    let down = TempoMap::new(vec![point(0.0, 120.0, true), point(4.0, 60.0, false)], vec![signature(0, 4, 4)]).unwrap();
    assert!(near(down.secs_at(4.0), 4.0 * 2f64.ln()));
    assert!(near(down.bpm_at(3.0), 75.0));
}

#[test]
fn a_step_holds_until_the_next_point() {
    let map = TempoMap::new(vec![point(0.0, 120.0, false), point(8.0, 60.0, false)], vec![signature(0, 4, 4)]).unwrap();
    assert_eq!(map.bpm_at(7.99), 120.0);
    assert_eq!(map.bpm_at(8.0), 60.0);
    assert_eq!(map.secs_at(8.0), 4.0);
    assert_eq!(map.secs_at(12.0), 8.0);
    assert_eq!(map.bar_start_secs(3), 4.0 + 4.0);
}

#[test]
fn bars_follow_the_signatures_and_a_beat_is_a_quarter_note() {
    let map =
        TempoMap::new(vec![point(0.0, 120.0, false)], vec![signature(0, 4, 4), signature(2, 6, 8), signature(4, 3, 4)]).unwrap();
    // Two bars of 4, two of 6/8 (3 quarter notes each), then 3/4.
    let starts: Vec<f64> = (0..6).map(|n| map.beat_of_bar(n)).collect();
    assert_eq!(starts, [0.0, 4.0, 8.0, 11.0, 14.0, 17.0]);
    assert_eq!(map.bar_at(12.5), (3, 1.5));
    assert_eq!(map.bar_at(14.0), (4, 0.0));
    assert_eq!(map.signature_at_bar(3), signature(2, 6, 8));
    assert_eq!(map.signature_at_bar(99), signature(4, 3, 4));
    assert_eq!(map.bar_start_secs(3), 5.5);
    assert!(near(map.bar_at_secs(6.25), 3.5));
}

#[test]
fn converting_there_and_back_gives_the_same_beat() {
    let mut rng = Lcg(7);
    for _ in 0..200 {
        let map = random_map(&mut rng);
        let mut last = -1.0;
        for i in 0..400 {
            let beat = i as f64 * 0.37;
            let secs = map.secs_at(beat);
            assert!(secs > last, "time runs forward: {map:?} at beat {beat}");
            last = secs;
            assert!(near(map.beat_at(secs), beat), "{map:?}: beat {beat} came back as {}", map.beat_at(secs));
        }
        for bar in 0..60 {
            let (back, within) = map.bar_at(map.beat_of_bar(bar));
            assert!(
                back == bar && within.abs() < 1e-9 || back + 1 == bar && near(within, map.signature_at_bar(back).bar_beats())
            );
            assert!(near(map.bar_at_secs(map.bar_start_secs(bar)), bar as f64));
        }
    }
}

#[test]
fn a_map_keeps_its_first_point_and_signature_and_refuses_nonsense() {
    let four = vec![signature(0, 4, 4)];
    assert!(TempoMap::new(vec![point(1.0, 120.0, false)], four.clone()).is_err());
    assert!(TempoMap::new(vec![point(0.0, 120.0, false)], vec![signature(1, 4, 4)]).is_err());
    assert!(TempoMap::new(vec![point(0.0, 10.0, false)], four.clone()).is_err());
    assert!(TempoMap::new(vec![point(0.0, 401.0, false)], four.clone()).is_err());
    assert!(TempoMap::new(vec![point(0.0, f64::NAN, false)], four.clone()).is_err());
    assert!(TempoMap::new(vec![point(0.0, 120.0, false), point(0.0, 90.0, false)], four.clone()).is_err());
    assert!(TempoMap::constant(120.0, 4, 3).is_err());
    assert!(TempoMap::constant(120.0, 0, 4).is_err());

    // Given out of order, they are sorted.
    let mut map = TempoMap::new(vec![point(8.0, 90.0, false), point(0.0, 120.0, false)], four).unwrap();
    assert_eq!(map.points()[0].beat, 0.0);
    assert!(map.remove_point(0.0).is_err());
    assert!(map.remove_signature(0).is_err());
    assert!(map.remove_point(3.0).is_err());
    map.set_point(point(4.0, 100.0, true)).unwrap();
    map.set_point(point(4.0, 110.0, false)).unwrap();
    assert_eq!(map.points().iter().map(|p| p.bpm).collect::<Vec<_>>(), [120.0, 110.0, 90.0]);
    assert!(map.set_point(point(2.0, 1000.0, false)).is_err());
    assert_eq!(map.remove_point(8.0).unwrap().bpm, 90.0);
}

#[test]
fn an_invalid_map_in_a_document_is_refused() {
    let mut text = Project::new().to_json();
    assert!(Project::from_json(&text).is_ok());
    text = text.replacen("\"bpm\": 120.0", "\"bpm\": 4000.0", 1);
    assert!(matches!(Project::from_json(&text), Err(Error::Format(why)) if why.contains("bpm")));
}

/// A point whose ramp is even per second.
fn timed(beat: f64, bpm: f64) -> TempoPoint {
    TempoPoint { per_second: true, ..point(beat, bpm, true) }
}

#[test]
fn a_ramp_per_second_puts_its_beats_where_reaper_does() {
    let four = vec![signature(0, 4, 4)];
    // 60 to 180 over 8 s, which is 16 beats; then 180. The times are where Reaper 7.85
    // renders the clicks of a click source over this ramp (`tools/reaper_tempo.py`).
    let map = TempoMap::new(vec![timed(0.0, 60.0), point(16.0, 180.0, false)], four.clone()).unwrap();
    let clicks = [0.0, 0.8990, 1.6569, 2.3246, 2.9282, 3.4834, 4.0, 4.4853, 4.9443, 5.3809, 5.7980, 6.1981, 6.5830, 6.9545];
    for (beat, secs) in clicks.iter().enumerate() {
        assert!((map.secs_at(beat as f64) - secs).abs() < 1e-4, "beat {beat}: {} is not {secs}", map.secs_at(beat as f64));
    }
    assert!((map.secs_at(16.0) - 8.0).abs() < 1e-12 && (map.secs_at(19.0) - 9.0).abs() < 1e-12);
    // 120 down to 60 from 4 s to 10 s, after four beats at 60: nine beats.
    let map = TempoMap::new(vec![point(0.0, 60.0, false), timed(4.0, 120.0), point(13.0, 60.0, false)], four).unwrap();
    let clicks = [4.0, 4.5109, 5.0456, 5.6077, 6.2021, 6.8349, 7.5148, 8.2541, 9.0718, 10.0, 11.0];
    for (n, secs) in clicks.iter().enumerate() {
        let beat = 4.0 + n as f64;
        assert!((map.secs_at(beat) - secs).abs() < 1e-4, "beat {beat}: {} is not {secs}", map.secs_at(beat));
    }
}

#[test]
fn a_ramp_per_second_is_a_straight_line_against_time_and_reads_both_ways() {
    let four = vec![signature(0, 4, 4)];
    let map = TempoMap::new(vec![point(0.0, 100.0, false), timed(8.0, 90.0), point(20.0, 150.0, false)], four.clone()).unwrap();
    let (start, end) = (map.secs_at(8.0), map.secs_at(20.0));
    for k in 0..=20 {
        let secs = start + (end - start) * k as f64 / 20.0;
        let beat = map.beat_at(secs);
        assert!((map.secs_at(beat) - secs).abs() < 1e-9, "there and back at {secs}");
        let even = 90.0 + 60.0 * k as f64 / 20.0;
        assert!((map.bpm_at(beat) - even).abs() < 1e-9, "{} bpm at {secs}, not {even}", map.bpm_at(beat));
    }
    // The ramp that is even per beat reaches the same tempo at the same beat, later.
    let per_beat =
        TempoMap::new(vec![point(0.0, 100.0, false), point(8.0, 90.0, true), point(20.0, 150.0, false)], four).unwrap();
    assert!(per_beat.secs_at(20.0) > end + 0.05);
    // Written only when set, and read back.
    let text = serde_json::to_string(&map).unwrap();
    assert_eq!(text.matches("per_second").count(), 1, "{text}");
    assert_eq!(serde_json::from_str::<TempoMap>(&text).unwrap(), map);
}

#[test]
fn a_slice_of_a_ramp_per_second_is_one_too() {
    let four = vec![signature(0, 4, 4)];
    let map = TempoMap::new(vec![timed(0.0, 60.0), point(16.0, 180.0, false)], four).unwrap();
    let slice = map.slice(4.0, 12.0);
    let first = slice.points[0];
    assert!(first.ramp && first.per_second);
    assert!((first.bpm - map.bpm_at(4.0)).abs() < 1e-9);
}
