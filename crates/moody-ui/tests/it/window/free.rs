//! Playing free (R-12) in the window: the grid fitted to a take played without a click,
//! from the take's menu, and by itself after a first recording with the click off.

use super::*;
use std::path::PathBuf;

/// When the hits of `free_wav` fall: 22 beats at 96 bpm from 0.9 s.
fn beats() -> Vec<f64> {
    (0..22).map(|n| 0.9 + 0.625 * n as f64).collect()
}

/// A 16 s, 48 kHz stereo file of noise hits on `beats`, the first of every four louder.
fn free_wav(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut x = vec![0.0f32; 48_000 * 16];
    let mut seed = 0x2545_f491_u32;
    for (n, at) in beats().into_iter().enumerate() {
        let gain = if n % 4 == 0 { 0.7 } else { 0.4 };
        for (i, s) in x[(at * 48_000.0) as usize..].iter_mut().take(9_600).enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += gain * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 900.0).exp();
        }
    }
    let stereo: Vec<f32> = x.iter().flat_map(|s| [*s, *s]).collect();
    moody_engine::save_wav(&path, 48_000, &stereo).unwrap();
    path
}

/// The bar numbers the ruler shows, with the x where each is drawn.
fn bar_labels(rig: &Rig) -> Vec<(f32, String)> {
    let ruler = rig.app.layout().ruler;
    let mut labels: Vec<(f32, String)> = rig
        .texts()
        .into_iter()
        .filter(|(rect, text)| ruler.intersects(*rect) && text.parse::<u32>().is_ok())
        .map(|(rect, text)| (rect.left(), text))
        .collect();
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    labels
}

/// Where the ruler's label `bar` is drawn, x.
fn label_x(rig: &Rig, bar: &str) -> f32 {
    let labels = bar_labels(rig);
    labels.iter().find(|(_, t)| t == bar).unwrap_or_else(|| panic!("no bar {bar} in {labels:?}")).0
}

#[test]
fn a_take_played_free_gets_a_grid_from_its_menu_with_a_bar_on_its_first_beat() {
    let mut rig = Rig::open("free-menu", vec![free_wav("free-menu.wav")]);
    rig.analysed();
    rig.click(rig.at(3.0, 0, 0.6), NONE);
    rig.right_click(rig.at(3.0, 0, 0.6), NONE);
    rig.choose("Fit the grid to this take");
    rig.frame(vec![], NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Fit the grid to this take"));
    let tempo = rig.app.session().project().props.tempo.clone();
    assert!((tempo.bpm_at(tempo.beat_at(4.0)) - 96.0).abs() < 0.5);
    // One beat fits before the first: a bar of one, and bar 2 on the first hit, then a bar
    // every four beats. At this zoom the ruler numbers every other bar.
    for (bar, beat) in [("3", 4), ("5", 12), ("7", 20)] {
        let x = rig.at(beats()[beat], 0, 0.0).x;
        let label = label_x(&rig, bar);
        assert!((label - x).abs() < 8.0, "bar {bar} drawn at {label}, its line at {x}");
    }
    let said = rig.status().join(" ");
    assert!(said.contains("The grid follows"), "{said}");
    rig.look_at("ruler-and-take", rig.app.layout().ruler.union(rig.item_rect(0, 0)));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project().props.tempo, moody_model::TempoMap::default());
}

#[test]
fn a_first_recording_with_the_click_off_has_the_grid_fitted_to_it_by_itself() {
    let mut rig = Rig::open("free-record", vec![free_wav("free-record.wav")]);
    rig.analysed();
    // The file as a recording onto the emptied track: its analysis is there already.
    let source = rig.app.session().project().sources[0].clone();
    rig.click(rig.at(3.0, 0, 0.6), NONE);
    rig.key(Key::Backspace, NONE);
    assert!(rig.items(0).is_empty());
    let track = rig.tracks()[0].id;
    let take = moody_core::Recorded { track, source, file_start: 0.0, from: 0.0, until: 15.0 };
    moody_core::add_recordings(rig.app.session_mut(), vec![take]).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Fit the grid to the take"));
    let said = rig.status().join(" ");
    assert!(said.contains("its first beat starts bar 2") && said.contains("⌘Z for the grid as it was"), "{said}");
    let x = rig.at(beats()[4], 0, 0.0).x;
    assert!((label_x(&rig, "3") - x).abs() < 8.0);
    rig.look("recorded-free");
}
