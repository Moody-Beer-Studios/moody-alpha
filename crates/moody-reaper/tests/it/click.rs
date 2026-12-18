//! Click sources come across as click regions that click where REAPER does.

use crate::import::{named, open};
use moody_model::Content;

/// REAPER's clicks of `click.rpp` (`click.onsets.txt`): the sample at 48 kHz each starts on
/// and its pitch.
fn reapers() -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(crate::import::dir().join("click.onsets.txt")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let v: Vec<f64> = l.split_whitespace().map(|t| t.parse().unwrap()).collect();
            // The detector names the first sample that is not silent: a sine starts at zero
            // on the sample before.
            (v[0] - 1.0, v[2])
        })
        .collect()
}

#[test]
fn every_click_falls_on_the_sample_reaper_plays_it_with_its_accent() {
    let i = open("click");
    let map = &i.project.props.tempo;
    let track = named(&i.project, "Click");
    assert!(track.is_click());
    // The last item keeps a tempo of its own, which Moody's click cannot: left to the report.
    let own = 27.4;
    let mut ours: Vec<(f64, f64)> = track
        .items()
        .filter(|item| item.start < own)
        .flat_map(|item| match &item.content {
            // A click on the item's very end is cut off by it: not heard in either.
            Content::Click(p) => p.clicks(map, item.start - 0.5 / 48_000.0, item.end() - 0.5 / 48_000.0),
            _ => panic!("not a click region"),
        })
        .filter(|c| c.level > 0.0)
        .map(|c| (c.secs * 48_000.0, c.level))
        .collect();
    ours.sort_by(|a, b| a.0.total_cmp(&b.0));
    let theirs: Vec<(f64, f64)> = reapers().into_iter().filter(|(at, _)| *at < own * 48_000.0).collect();
    assert_eq!(ours.len(), theirs.len(), "{ours:?}");
    for ((at, level), (their_at, hz)) in ours.iter().zip(&theirs) {
        assert!((at - their_at).abs() <= 1.0, "a click at sample {at:.1}, REAPER's at {their_at}");
        // A at 1760 Hz, B at 880, C and D at 660 and 440 (measured a little low).
        let want = if *hz > 1500.0 {
            1.0
        } else if *hz > 800.0 {
            0.6
        } else {
            0.3
        };
        assert_eq!(*level, want, "the click at {:.4} s ({hz} Hz)", their_at / 48_000.0);
    }
}

#[test]
fn what_a_click_source_does_that_moody_cannot_is_reported() {
    let i = open("click");
    let report = i.report.join("\n");
    assert!(report.contains("keeps a tempo of its own in Reaper (150 bpm in 3/4)"), "{report}");
    assert!(report.contains("(C and D) as quiet beats"), "{report}");
    assert!(report.contains("sounds as Moody's beep"), "{report}");
    assert!(!report.contains("CLICK source"), "{report}");
}

#[test]
fn a_click_sources_volume_is_the_regions_gain_with_its_accent_at_reapers_peak() {
    let i = open("click");
    let item = named(&i.project, "Click").items().next().unwrap().clone();
    // `VOL 0.5 0.25`: the accent peaks at 0.5, Moody's at 0.8 at full level.
    assert!((item.gain_db - 20.0 * (0.5f64 / 0.8).log10()).abs() < 1e-9, "{}", item.gain_db);
}
