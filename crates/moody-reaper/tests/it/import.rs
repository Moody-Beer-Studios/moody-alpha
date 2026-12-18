//! Projects REAPER wrote, made into Moody's.

use moody_model::{Colour, Content, ControlKind, Fade, FadeShape, Input, Item, Project, Track};
use moody_reaper::{Imported, Media, Rpp, import};
use std::path::{Path, PathBuf};

pub(crate) fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/reaper")
}

fn probe(path: &Path) -> Result<Media, String> {
    let r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let s = r.spec();
    Ok(Media {
        rate: s.sample_rate,
        channels: s.channels,
        frames: r.duration() as u64,
        hash: path.file_name().unwrap().to_string_lossy().into(),
        file: None,
    })
}

pub(crate) fn open(name: &str) -> Imported {
    let text = std::fs::read_to_string(dir().join(format!("{name}.rpp"))).unwrap();
    let imported = import(&Rpp::parse(&text).unwrap(), &dir(), &mut probe);
    // What it made is a document Moody reads back as it is.
    assert_eq!(Project::from_json(&imported.project.to_json()).unwrap(), imported.project, "{name}");
    imported
}

fn tracks(p: &Project) -> Vec<&Track> {
    p.all_tracks()
}

pub(crate) fn named<'a>(p: &'a Project, name: &str) -> &'a Track {
    tracks(p).into_iter().find(|t| t.props.name == name).unwrap_or_else(|| panic!("no track {name}"))
}

fn item<'a>(t: &'a Track, name: &str) -> (usize, &'a Item) {
    t.lanes
        .iter()
        .enumerate()
        .find_map(|(n, l)| l.items.iter().find(|i| i.name.as_deref() == Some(name)).map(|i| (n, i)))
        .unwrap()
}

fn offset(i: &Item) -> f64 {
    match &i.content {
        Content::Audio { offset, .. } => *offset,
        _ => panic!("not audio"),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn an_item_keeps_its_place_gain_fades_offset_and_colour() {
    let i = open("items");
    let t = named(&i.project, "Items");
    assert_eq!(t.props.colour, Some(Colour(255, 0, 0)));
    let (_, a) = item(t, "A gains fades offset");
    assert_eq!((a.start, a.len, offset(a)), (2.0, 0.6, 0.25));
    // Item 0.5 times take 0.25.
    assert!(near(a.gain_db, 20.0 * 0.125f64.log10()));
    assert_eq!(a.fade_in, Fade { len: 0.1, shape: FadeShape::ReaperSlowStart, bend: -0.4 });
    assert_eq!(a.fade_out, Fade { len: 0.2, shape: FadeShape::ReaperSCurve, bend: 0.0 });
    assert_eq!(a.colour, Some(Colour(10, 200, 30)));
    assert!(item(t, "B muted").1.mute);
    assert_eq!(i.project.sources.len(), 2);
}

#[test]
fn the_takes_of_an_item_go_onto_lanes_and_only_the_chosen_one_plays() {
    let i = open("items");
    let t = named(&i.project, "Items");
    let (first, one) = item(t, "C take 1");
    let (second, two) = item(t, "C take 2 active");
    assert_eq!((first, one.mute), (0, true));
    assert_eq!((second, two.mute), (1, false));
}

#[test]
fn a_reversed_take_plays_the_same_stretch_of_its_file_backwards() {
    let i = open("items");
    let (_, d) = item(named(&i.project, "Items"), "D reversed");
    // SOFFS 0.25 from the end of a 1 s file, for 0.75 s: the first 0.75 s.
    assert!(d.reversed);
    assert!(near(offset(d), 0.0));
}

#[test]
fn what_an_item_does_that_moody_cannot_is_reported() {
    let report = open("items").report.join("\n");
    assert!(report.contains("A gains fades offset on Items has a pan"), "{report}");
    assert!(!report.contains("E rate 1.5") && !report.contains("F pitch +3"), "{report}");
}

#[test]
fn a_play_rate_is_a_warp_and_a_pitch_a_transpose() {
    let i = open("items");
    let t = named(&i.project, "Items");
    // 0.5 s at 1.5 times the speed, the pitch following it: the first 0.75 s of the file.
    let (_, e) = item(t, "E rate 1.5");
    assert!(e.varispeed);
    let m = e.warp.markers();
    assert_eq!(m.len(), 2);
    assert!(near(m[0].at, 0.0) && near(m[0].src, 0.0) && near(m[1].at, 0.5) && near(m[1].src, 0.75));
    let (_, f) = item(t, "F pitch +3");
    assert!(f.warp.is_empty() && !f.varispeed && f.transpose == 3.0);
}

#[test]
fn stretch_markers_are_warp_markers_in_the_items_frame() {
    let i = open("song");
    let t = named(&i.project, "Stretched");
    let pairs = |name: &str| {
        let (_, it) = item(t, name);
        it.warp.markers().iter().map(|m| ((m.at * 1e9).round() / 1e9, (m.src * 1e9).round() / 1e9)).collect::<Vec<_>>()
    };
    // Before the first marker and after the last the take plays at its rate: the item's edges
    // are pinned where that puts them.
    assert_eq!(pairs("A markers"), [(0.0, 0.1), (0.3, 0.4), (0.6, 0.62), (0.8, 0.82)]);
    // A marker's place is in the take's time: 0.2 s at 1.25 is 0.16 s of the item.
    assert_eq!(pairs("B markers rate 1.25"), [(0.0, 0.1), (0.16, 0.3), (0.4, 0.55), (0.6, 0.8)]);
    assert_eq!(pairs("C rate 0.8"), [(0.1, 0.1), (0.7, 0.58)]);
    assert!(item(t, "A markers").1.varispeed);
}

#[test]
fn a_frozen_folders_tracks_are_muted_and_its_render_plays() {
    let i = open("song");
    let folder = named(&i.project, "Frozen folder");
    assert!(!folder.props.mute);
    assert_eq!(item(folder, "Freeze 1").1.start, 6.0);
    assert!(named(&i.project, "Inside").props.mute);
    let report = i.report.join("\n");
    assert!(report.contains("Frozen folder is frozen in Reaper"), "{report}");
    assert!(report.contains("Inside goes nowhere in Reaper"), "{report}");
}

#[test]
fn a_frozen_track_keeps_its_items_and_fx_and_hands_on_its_render_from_its_first_item() {
    let i = open("song");
    let t = named(&i.project, "Frozen track");
    assert!(t.props.freeze.as_ref().is_some_and(|f| f.key.is_empty()), "keyed by the caller once the file is there");
    assert_eq!(item(t, "Kept").1.start, 7.0);
    assert_eq!(t.props.fx.len(), 1);
    assert_eq!(i.renders.len(), 1);
    assert_eq!((i.renders[0].track, i.renders[0].at), (t.id, 7.0));
    assert!(i.renders[0].file.ends_with("Audio/frozen-track.wav"));
    // Its render is no source of the project's: no item plays it.
    assert!(i.project.sources.iter().all(|s| !s.path.ends_with("frozen-track.wav")));
}

#[test]
fn a_track_with_no_name_is_called_by_its_number_and_a_takes_effects_are_reported() {
    let i = open("song");
    let t = named(&i.project, "Track 2");
    assert_eq!(t.lanes[0].items.len(), 1);
    assert!(i.report.iter().any(|l| l.contains("ReaEQ") && l.contains("Take fx on Track 2")), "{:?}", i.report);
    // `Audio/…` as Reaper writes it, with no `.` in the path.
    assert!(i.project.sources.iter().all(|s| !s.path.contains("/./")));
}

#[test]
fn the_mix_comes_across_with_folders_and_sends() {
    let i = open("mix");
    let p = &i.project;
    assert!(near(p.props.master.gain_db, -2.0));
    let top: Vec<_> = p.tracks.iter().map(|t| t.props.name.as_str()).collect();
    assert_eq!(
        top,
        [
            "Folder A (soloed)",
            "Bus post-fader -3 dB",
            "Bus pre-fx -9 dB",
            "Bus pre-fader post-fx -12 dB, pan -0.7",
            "Soloed in place"
        ]
    );
    let folder = &p.tracks[0];
    assert!(folder.props.solo);
    assert_eq!(folder.children.last().unwrap().props.name, "Folder B");
    assert_eq!(folder.children.last().unwrap().children[0].props.name, "Inner, closes both");
    let v = named(p, "Vol -6 pan 0.4");
    assert!(near(v.props.gain_db, -6.0) && v.props.pan == 0.4);
    assert!(named(p, "No master send").props.mute);
    assert!(named(p, "Muted").props.mute && named(p, "Phase inverted").props.phase && named(p, "Soloed in place").props.solo);
    assert_eq!(named(p, "Armed, input 3/4").props.input, Some(Input { first: 3, count: 2 }));
    let sends = &named(p, "Sends, -1 dB").props.sends;
    let to = |n: &str| named(p, n).id;
    let got: Vec<_> = sends.iter().map(|s| (s.to, (s.gain_db * 1e6).round() / 1e6, s.pre)).collect();
    assert_eq!(
        got,
        [
            (to("Bus post-fader -3 dB"), -3.0, false),
            (to("Bus pre-fx -9 dB"), -9.0, true),
            (to("Bus pre-fader post-fx -12 dB, pan -0.7"), -12.0, true)
        ]
    );
    let report = i.report.join("\n");
    for said in [
        "No master send goes nowhere in Reaper",
        "Four channels has more than two",
        "before its effects in Reaper",
        "has a pan, which Moody's sends",
    ] {
        assert!(report.contains(said), "{report}");
    }
}

#[test]
fn the_tempo_map_keeps_reapers_even_ramps_and_its_signatures_on_their_bars() {
    let i = open("tempo");
    let map = &i.project.props.tempo;
    let points: Vec<_> = map.points().iter().map(|p| (p.beat, p.bpm, p.ramp, p.per_second)).collect();
    // 140 at bar 5 ramping evenly in time to 90 at bar 9 (8.348 s later); then 7/8 and 6/8.
    assert_eq!(
        points,
        [(0.0, 120.0, false, false), (16.0, 140.0, true, true), (32.0, 90.0, false, false), (42.5, 90.0, false, false)]
    );
    let sigs: Vec<_> = map.signatures().iter().map(|s| (s.bar, s.beats_per_bar, s.beat_unit)).collect();
    assert_eq!(sigs, [(0, 4, 4), (8, 7, 8), (11, 6, 8)]);
    // Where Reaper put the point, Moody's map puts its beat.
    assert!((map.secs_at(32.0) - 16.347826086957).abs() < 1e-9);
}

#[test]
fn markers_and_regions_become_sections() {
    let i = open("tempo");
    let s: Vec<_> = i.project.props.sections.iter().map(|s| (s.name.as_str(), s.start, s.len, s.colour)).collect();
    assert_eq!(
        s,
        [
            ("Intro", 0.0, 0.0, None),
            ("Verse", 4.0, 16.0, None),
            ("Hit", 7.3, 0.0, Some(Colour(0, 128, 255))),
            ("Chorus", 20.0, 6.0, Some(Colour(200, 50, 150)))
        ]
    );
}

#[test]
fn a_midi_item_keeps_its_notes_and_controllers() {
    let i = open("midi");
    let t = named(&i.project, "MIDI");
    assert!(t.props.midi_in.is_some());
    let m = t.lanes[0].items[0].midi().unwrap();
    let notes: Vec<_> = m.clip.notes.iter().map(|n| (n.at, n.len, n.pitch, n.vel, n.ch, n.mute)).collect();
    // The script placed them by the project's quarter notes; the item starts on the second.
    let q = 960;
    assert_eq!(
        notes,
        [
            (0, q, 60, 127, 0, false),
            (q, q / 2, 64, 90, 0, false),
            (3 * q / 2, q / 4, 67, 45, 1, false),
            (2 * q, 7 * q, 48, 1, 1, false),
            (13 * q / 2, 5 * q / 8, 72, 64, 0, true),
            (10 * q, 7 * q / 2, 55, 100, 0, false)
        ]
    );
    let kinds: Vec<_> = m.clip.controls.iter().map(|c| (c.at, c.ch, c.kind, c.value)).collect();
    assert!(kinds.contains(&(0, 0, ControlKind::Program { bank: None }, 5)), "{kinds:?}");
    assert!(kinds.contains(&(3 * q, 0, ControlKind::Pressure, 77)), "{kinds:?}");
    assert!(kinds.contains(&(2 * q, 1, ControlKind::PitchBend, 32 << 7)), "{kinds:?}");
    assert!(kinds.iter().all(|k| k.2 != ControlKind::Cc(123)), "Reaper's closing all-notes-off is not an event");
}

#[test]
fn a_midi_items_name_is_not_system_exclusive_and_each_event_counts_its_delta() {
    let i = open("meta");
    let m = named(&i.project, "Meta").lanes[0].items[0].midi().unwrap();
    // The system exclusive message 480 ticks in comes between the note's start and end.
    let notes: Vec<_> = m.clip.notes.iter().map(|n| (n.at, n.len, n.pitch)).collect();
    assert_eq!(notes, [(0, 960, 60)]);
    let report = i.report.join("\n");
    assert!(report.contains("The MIDI item Sysex on Meta holds 2 system exclusive messages"), "{report}");
    assert!(!open("midi").report.iter().any(|l| l.contains("system exclusive")));
}

#[test]
fn fixed_lanes_keep_their_lanes_and_only_the_lanes_that_play_are_heard() {
    let i = open("lanes");
    let t = named(&i.project, "Lanes");
    assert_eq!(t.lanes.len(), 4);
    assert_eq!(t.lanes[0].name, "C1");
    let heard: Vec<_> = t.played(None).into_iter().map(|p| p.item.name.unwrap()).collect();
    assert_eq!(heard, ["item 1 take 2", "item 2 take 3"]);
}

#[test]
fn envelopes_are_reported_until_they_come_across() {
    assert!(open("env").report.iter().any(|l| l.contains("VOLENV2")));
}
