//! A point's bend (X-7): the segment after it curves, through both of its points and never
//! back; a bend of 0 is the straight line it was, and is not written; cutting a bent
//! segment keeps its shape.

use moody_model::automation::{bend_after, bent};
use moody_model::*;

fn pan(points: &[(f64, f64, f64)]) -> AutoLane {
    let mut lane = AutoLane::mix(AutoTarget::Pan, "Pan");
    lane.points = points.iter().map(|(t, v, bend)| AutoPoint::new(*t, *v).bent(*bend)).collect();
    lane
}

#[test]
fn a_bent_segment_passes_through_both_points_and_never_turns_back() {
    for bend in [-1.0, -0.4, 0.3, 1.0] {
        for (from, to) in [(-1.0, 1.0), (0.5, -0.75)] {
            let lane = pan(&[(1.0, from, bend), (3.0, to, 0.0)]);
            assert_eq!(lane.value_at(1.0), Some(from));
            assert_eq!(lane.value_at(3.0), Some(to));
            assert_eq!(lane.value_before(3.0), Some(to));
            let values: Vec<f64> = (0..=200).map(|n| lane.value_at(1.0 + n as f64 * 0.01).unwrap()).collect();
            let ordered = values.windows(2).all(|w| if to > from { w[1] >= w[0] } else { w[1] <= w[0] });
            assert!(ordered, "bend {bend} from {from} to {to} turns back");
        }
    }
}

#[test]
fn a_bypassed_lane_is_not_read_keeps_its_points_and_is_written_only_when_on() {
    let lane = pan(&[(0.0, -1.0, 0.0), (2.0, 1.0, 0.0)]);
    let mut automation = Automation { mode: AutoMode::Read, lanes: vec![lane] };
    let text = serde_json::to_string(&automation).unwrap();
    assert!(!text.contains("bypass"), "off, it is not written: {text}");
    assert_eq!(automation.value_at(&AutoTarget::Pan, 1.0), Some(0.0));
    automation.lanes[0].bypass = true;
    assert_eq!(automation.value_at(&AutoTarget::Pan, 1.0), None, "the control's own value plays");
    assert!(automation.read(&AutoTarget::Pan).is_none() && automation.of(&AutoTarget::Pan).is_some());
    assert_eq!(automation.lanes[0].value_at(1.0), Some(0.0), "its curve is still there to show");
    let text = serde_json::to_string(&automation).unwrap();
    assert!(text.contains(r#""bypass":true"#), "{text}");
    assert_eq!(serde_json::from_str::<Automation>(&text).unwrap(), automation);
}

#[test]
fn a_positive_bend_moves_sooner_and_a_negative_one_later() {
    let at = |bend: f64| pan(&[(0.0, -1.0, bend), (2.0, 1.0, 0.0)]).value_at(1.0).unwrap();
    assert_eq!(at(0.0), 0.0);
    // Halfway in time: 0.5 ^ (4 ^ -bend) of the way.
    assert!((at(1.0) - (2.0 * 0.5f64.powf(0.25) - 1.0)).abs() < 1e-12, "{}", at(1.0));
    assert!((at(-1.0) - (2.0 * 0.5f64.powi(4) - 1.0)).abs() < 1e-12, "{}", at(-1.0));
    assert!(at(0.5) > 0.0 && at(-0.5) < 0.0);
}

#[test]
fn a_bend_curves_along_the_lanes_law() {
    let mut gain = AutoLane::mix(AutoTarget::Gain, "Gain");
    gain.points = vec![AutoPoint::new(0.0, -24.0).bent(0.5), AutoPoint::new(1.0, 6.0)];
    let (foot, top) = (fader_pos(-24.0), fader_pos(6.0));
    let want = fader_db(foot + (top - foot) * bent(0.25, 0.5));
    assert!((gain.value_at(0.25).unwrap() - want).abs() < 1e-12);
}

#[test]
fn a_bend_of_nothing_is_the_straight_line_and_a_stepped_lane_does_not_bend() {
    let straight = pan(&[(0.0, -1.0, 0.0), (2.0, 1.0, 0.0), (3.0, 0.0, 0.0)]);
    for n in 0..=30 {
        let t = n as f64 * 0.1;
        let line = if t <= 2.0 { -1.0 + t } else { 1.0 - (t - 2.0) };
        assert!((straight.value_at(t).unwrap() - line).abs() < 1e-12, "at {t}");
    }
    // The last point's bend says nothing.
    let last = pan(&[(0.0, -1.0, 0.0), (2.0, 1.0, 0.8)]);
    assert_eq!(last.value_at(1.0), Some(0.0));
    assert_eq!(last.value_at(5.0), Some(1.0));
    let mut mute = AutoLane::mix(AutoTarget::Mute, "Mute");
    mute.points = vec![AutoPoint::new(0.0, 0.0).bent(1.0), AutoPoint::new(2.0, 1.0)];
    assert_eq!(mute.value_at(1.9), Some(0.0));
}

#[test]
fn a_bend_is_held_to_its_range_and_one_out_of_it_is_not_a_lane() {
    assert_eq!(AutoPoint::new(0.0, 0.0).bent(3.0).bend, 1.0);
    assert_eq!(AutoPoint::new(0.0, 0.0).bent(-3.0).bend, -1.0);
    assert_eq!(AutoPoint::new(0.0, 0.0).bent(f64::NAN).bend, 0.0);
    let mut lane = pan(&[(0.0, 0.0, 0.5), (1.0, 1.0, 0.0)]);
    assert_eq!(lane.problem(), None);
    lane.points[0].bend = 1.5;
    assert!(lane.problem().is_some_and(|why| why.contains("bends")));
    lane.points[0].bend = f64::NAN;
    assert!(lane.problem().is_some());
}

#[test]
fn a_bend_of_nothing_is_not_written_and_a_file_without_one_reads_as_straight() {
    let straight = serde_json::to_string(&AutoPoint::new(1.0, 0.5)).unwrap();
    assert_eq!(straight, r#"{"t":1.0,"v":0.5}"#);
    assert_eq!(serde_json::from_str::<AutoPoint>(&straight).unwrap(), AutoPoint::new(1.0, 0.5));
    let bent = AutoPoint::new(1.0, 0.5).bent(-0.25);
    let text = serde_json::to_string(&bent).unwrap();
    assert_eq!(text, r#"{"t":1.0,"v":0.5,"bend":-0.25}"#);
    assert_eq!(serde_json::from_str::<AutoPoint>(&text).unwrap(), bent);
}

/// How far two lanes are apart at most, from `from` to `to`.
fn apart(a: &AutoLane, b: &AutoLane, shift: f64, from: f64, to: f64) -> f64 {
    let at = |n: usize| from + (to - from) * n as f64 / 400.0;
    (0..=400).map(|n| (a.value_at(at(n)).unwrap() - b.value_at(at(n) + shift).unwrap()).abs()).fold(0.0, f64::max)
}

#[test]
fn the_part_of_a_bent_segment_before_a_cut_is_the_same_bend_and_the_part_after_nearly() {
    for bend in [-1.0, -0.5, 0.5, 1.0] {
        let lane = pan(&[(0.0, -1.0, bend), (4.0, 1.0, 0.0)]);
        // Written over from 1 to 2 with what was there: points at the edges, the curve as it was.
        let mut cut = lane.clone();
        cut.points = lane.written(1.0, 2.0, &[lane.point_at(1.0).unwrap()]);
        assert_eq!(cut.points.len(), 4, "{:?}", cut.points);
        assert_eq!(cut.points[0].bend, bend, "the first part is the same bend again");
        assert!(apart(&lane, &cut, 0.0, 0.0, 1.0) < 1e-12, "bend {bend}: before the cut");
        assert_eq!(cut.points[1].bend, bend_after(bend, 0.25));
        assert_eq!(cut.points[2].bend, bend_after(bend, 0.5));
        // One bend does not say the rest exactly: within a few hundredths of the travel.
        assert!(apart(&lane, &cut, 0.0, 1.0, 4.0) < 0.06, "bend {bend}: {}", apart(&lane, &cut, 0.0, 1.0, 4.0));
    }
}

#[test]
fn time_taken_out_of_a_bent_segment_leaves_both_sides_bent() {
    let lane = pan(&[(0.0, -1.0, 0.7), (4.0, 1.0, 0.0)]);
    let mut cut = lane.clone();
    cut.points = lane.spliced(1.0, 1.0, 0.0, None);
    assert_eq!(cut.points.len(), 4, "{:?}", cut.points);
    assert!(apart(&lane, &cut, 0.0, 0.0, 0.999) < 1e-12);
    // What was after the cut plays a second earlier.
    assert!(apart(&cut, &lane, 1.0, 1.0, 3.0) < 0.06, "{}", apart(&cut, &lane, 1.0, 1.0, 3.0));
    // A slice of it put in elsewhere plays as it did.
    let mut held = pan(&[]);
    held.points = held.spliced(10.0, 0.0, 2.0, Some(&lane.slice(1.0, 3.0)));
    assert!(apart(&held, &lane, -9.0, 10.0, 11.999) < 0.06);
    // Time put in, with nothing bent, leaves a straight lane's points as they were.
    let straight = pan(&[(0.0, -1.0, 0.0), (4.0, 1.0, 0.0)]);
    assert!(straight.spliced(1.0, 1.0, 0.0, None).iter().all(|p| p.bend == 0.0));
}
