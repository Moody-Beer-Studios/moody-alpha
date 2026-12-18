//! MIDI in the window (I-1): an instrument track from the palette, its MIDI input on the
//! header, the empty item ⌥ draws, a recording from the simulated keyboard drawn as
//! notes, item edits on it, and the MIDI ports in the Audio panel.

use crate::rig::*;
use eframe::egui::{Key, Rect};
use moody_model::*;

const KEYS: &str = moody_engine::SIM_INPUT;

/// A window with the test plug-ins and an instrument track of the test synth below the
/// rig's audio track, selected.
fn instrument(test: &str) -> Rig {
    let mut rig = Rig::with_plugins(test, true, None);
    rig.palette("Add instrument track", &["Test Synth"]);
    rig.loaded();
    rig
}

#[test]
fn an_instrument_track_opens_its_instruments_window_from_its_header() {
    let mut rig = instrument("midi-open-instrument");
    assert_eq!(rig.head(0).instrument, None, "an audio track has no instrument to open");
    rig.look_at("button", rig.head(1).rect);
    // The test synth has no window, so the status line names what was asked to open. The
    // button is looked up once the track is no longer armed by being selected: its line of
    // buttons changes with that.
    rig.click(rig.head(0).name.center(), NONE);
    let button = rig.head(1).instrument.expect("the instrument track's button");
    rig.click(button.center(), NONE);
    assert_eq!(rig.app.message(), "“Test Synth” has no editor window to open");
    // From the menu, on the selected track; an audio track has none.
    rig.click(rig.head(0).name.center(), NONE);
    rig.app.run_menu("track.open_instrument");
    assert_eq!(rig.app.message(), "select a track with an instrument plug-in");
    rig.click(rig.head(1).name.center(), NONE);
    rig.app.run_menu("track.open_instrument");
    assert_eq!(rig.app.message(), "“Test Synth” has no editor window to open");
}

#[test]
fn the_palette_makes_an_instrument_track_whose_header_says_it_hears_midi() {
    let mut rig = Rig::with_plugins("midi-instrument-track", true, None);
    rig.key(Key::K, CMD);
    rig.text("Add instrument track");
    rig.key(Key::Enter, NONE);
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        [
            "Test Synth",
            "Piano",
            "Drum machine",
            "Drum machine, Boom kit",
            "Drum machine, Punch kit",
            "Drum machine, Tick kit",
            "Sampler",
            "Modular",
            "Modular sequencer",
            "No instrument"
        ],
        "the instruments, Moody's own, and none"
    );
    assert_eq!(
        rig.app.palette_notes().unwrap(),
        [
            "Moody · CLAP",
            "Moody's own: a grand modelled from its strings, no samples",
            "Moody's own: 16 pads, the Moody kit or samples",
            "After the deep analog machine of the early eighties: long booming kick, congas, clave",
            "After its harder successor: swept, driven kick, bright snappy snare",
            "After the small, bright analog box: short kick, crisp hats",
            "Moody's own: one sound over the keys",
            "Moody's own: a synth patched from nodes",
            "plays itself in the song's key, and a second Modular",
            "records MIDI, silent"
        ]
    );
    rig.key(Key::Enter, NONE);
    rig.loaded();
    let track = rig.tracks()[1].clone();
    assert_eq!(track.props.name, "Test Synth");
    assert!(track.takes_midi());
    assert_eq!(rig.texts_in(rig.head(1).input.unwrap()), ["MIDI"], "its input says MIDI");
    assert!(rig.texts().iter().all(|(_, t)| !t.contains("no instrument")), "it has one");
    // The input menu offers no input, then every port, and each (then the outputs and the maps).
    rig.click(rig.head(1).input.unwrap().center(), NONE);
    let rows = rig.app.input_menu();
    assert!(rows.len() > 3 && rig.texts_in(rows[3]) == ["→ Instrument"]);
    assert_eq!(rig.texts_in(rows[0]), ["No input"]);
    assert_eq!(rig.texts_in(rows[1]), ["All MIDI"]);
    assert_eq!(rig.texts_in(rows[2]), [KEYS]);
    rig.click(rows[2].center(), NONE);
    assert_eq!(rig.tracks()[1].props.midi_in.as_ref().and_then(|m| m.port.as_deref()), Some(KEYS));
    assert_eq!(rig.undo_title().as_deref(), Some("Set the MIDI tracks hear"));
    let input = rig.head(1).input.unwrap();
    let cut = |t: &str| t.ends_with('…') && KEYS.starts_with(t.trim_end_matches('…'));
    let drawn: Vec<Rect> =
        rig.texts().into_iter().filter(|(r, t)| input.contains(r.center()) && cut(t)).map(|(r, _)| r).collect();
    assert!(drawn.len() == 1 && drawn[0].right() <= input.right(), "a port's name cut to the room: {drawn:?} in {input:?}");
}

#[test]
fn a_track_that_takes_midi_with_no_instrument_says_it_is_silent() {
    let mut rig = Rig::with_plugins("midi-no-instrument", true, None);
    rig.palette("Add instrument track", &["No instrument"]);
    let says = rig.texts().into_iter().any(|(_, t)| t.contains("has no instrument: its MIDI is silent"));
    assert!(says, "the status line says so");
}

/// The piece of the status line's message that says MIDI is silent, if it is drawn.
fn silent_said(rig: &Rig) -> Option<(Rect, String)> {
    let line = rig.app.layout().status;
    rig.texts().into_iter().find(|(r, t)| line.contains(r.center()) && t.contains("no instrument"))
}

#[test]
fn the_silent_midi_warning_hides_until_another_track_goes_silent() {
    let mut rig = Rig::with_plugins("midi-silent-hidden", true, None);
    rig.palette("Add instrument track", &["No instrument"]);
    rig.palette("Add instrument track", &["No instrument"]);
    let (at, text) = silent_said(&rig).expect("the status line says so");
    assert_eq!(text, "2 tracks have no instrument: their MIDI is silent");
    // A click on it offers an instrument for each, and to hide it.
    rig.click(at.center(), NONE);
    let names: Vec<String> = rig.tracks()[1..].iter().map(|t| t.props.name.clone()).collect();
    for name in &names {
        rig.menu_row(&format!("Give “{name}” an instrument…"));
    }
    rig.choose("Hide “no instrument” until another track goes silent");
    assert_eq!(silent_said(&rig), None, "hidden: {:?}", rig.texts_in(rig.app.layout().status));
    assert_eq!(rig.tracks().len(), 3, "the project is as it was");

    // Another track goes silent: it is said again, of all three.
    rig.palette("Add instrument track", &["No instrument"]);
    let (at, text) = silent_said(&rig).expect("said again");
    assert_eq!(text, "3 tracks have no instrument: their MIDI is silent");

    // An instrument from the message's menu goes at the start of that track's chain.
    rig.click(at.center(), NONE);
    rig.choose(&format!("Give “{}” an instrument…", names[0]));
    rig.text("Test Synth");
    rig.key(Key::Enter, NONE);
    rig.loaded();
    let given = rig.tracks()[1].props.fx.clone();
    assert!(
        matches!(&given[..], [slot] if matches!(&slot.kind, FxKind::Plugin { name, .. } if name == "Test Synth")),
        "{given:?}"
    );
    assert_eq!(silent_said(&rig).map(|(_, t)| t).as_deref(), Some("2 tracks have no instrument: their MIDI is silent"));

    // Hidden, then a track that had an instrument loses it: said again.
    rig.click(silent_said(&rig).unwrap().0.center(), NONE);
    rig.choose("Hide “no instrument” until another track goes silent");
    assert_eq!(silent_said(&rig), None);
    rig.key(Key::Z, CMD);
    assert!(rig.tracks()[1].props.fx.is_empty(), "the instrument is undone");
    assert_eq!(silent_said(&rig).map(|(_, t)| t).as_deref(), Some("3 tracks have no instrument: their MIDI is silent"));
}

#[test]
fn a_track_with_no_instrument_that_is_sent_to_and_has_no_midi_is_a_bus_and_says_nothing() {
    let mut rig = Rig::with_plugins("midi-no-instrument-bus", true, None);
    rig.palette("Add instrument track", &["No instrument"]);
    let silent = |rig: &Rig| rig.texts().into_iter().any(|(_, t)| t.contains("has no instrument"));
    assert!(silent(&rig), "not yet sent to");
    let ids = rig.track_ids();
    rig.on_track(0, "send.add", serde_json::json!({ "to": ids[1].to_string() }));
    assert!(!silent(&rig), "a return the audio track sends to: {:?}", rig.texts());
    // MIDI of its own on it, and it is an instrument track again that cannot be heard.
    rig.click(rig.at(2.0, 1, 0.5), ALT);
    assert!(rig.items(1)[0].is_midi());
    // Made on release, after that frame was drawn: the next one shows it.
    rig.frame(vec![], NONE);
    assert!(silent(&rig), "its MIDI is silent");
}

#[test]
fn option_click_makes_an_empty_midi_item_on_an_instrument_track_and_not_on_an_audio_one() {
    let mut rig = instrument("midi-draw");
    let before = rig.items(0).len();
    rig.click(rig.at(2.0, 1, 0.5), ALT);
    let items = rig.items(1);
    assert_eq!(items.len(), 1);
    assert!(items[0].is_midi() && (items[0].len - 2.0).abs() < 1e-9, "a bar at 120");
    assert_eq!(rig.undo_title().as_deref(), Some("Add an empty MIDI item"));
    rig.click(rig.at(8.0, 0, 0.5), ALT);
    assert_eq!(rig.items(0).len(), before, "the audio track gets no MIDI item");
}

#[test]
fn an_option_drag_makes_the_empty_midi_item_as_long_as_the_stretch_dragged() {
    let mut rig = instrument("midi-draw-drag");
    // To the right, the end snapped to the grid: 2 to 9 s, not the bar a click makes.
    rig.press(rig.at(2.0, 1, 0.5), ALT);
    assert!(rig.items(1).is_empty(), "nothing at the press: a bar only once it is let go as a click");
    rig.move_to(rig.at(5.0, 1, 0.5), ALT);
    rig.move_to(rig.at(9.04, 1, 0.5), ALT);
    rig.look_at("while-drawn", rig.row_rect(1));
    rig.release(rig.at(9.04, 1, 0.5), ALT);
    let items = rig.items(1);
    assert_eq!(items.len(), 1, "one item, however far the drag went");
    assert!(
        items[0].is_midi() && (items[0].start - 2.0).abs() < 1e-9 && (items[0].len - 7.0).abs() < 1e-9,
        "{:?}",
        (items[0].start, items[0].len)
    );
    assert_eq!(rig.undo_title().as_deref(), Some("Add an empty MIDI item"));
    rig.key(Key::Z, CMD);
    assert!(rig.items(1).is_empty(), "undone in one step");
    // To the left: from where the pointer went to where it was pressed.
    rig.drag(rig.at(8.0, 1, 0.5), rig.at(4.0, 1, 0.5), ALT);
    let items = rig.items(1);
    assert!((items[0].start - 4.0).abs() < 1e-9 && (items[0].len - 4.0).abs() < 1e-9, "{:?}", (items[0].start, items[0].len));
    rig.key(Key::Z, CMD);
    // Back where it was pressed: none.
    rig.press(rig.at(6.0, 1, 0.5), ALT);
    rig.move_to(rig.at(10.0, 1, 0.5), ALT);
    assert_eq!(rig.items(1).len(), 1, "grown under the hand");
    rig.move_to(rig.at(6.0, 1, 0.5), ALT);
    rig.release(rig.at(6.0, 1, 0.5), ALT);
    assert!(rig.items(1).is_empty(), "a drag back to the press makes nothing");
    // Escape while dragging: nothing is made.
    rig.press(rig.at(2.0, 1, 0.5), ALT);
    rig.move_to(rig.at(6.0, 1, 0.5), ALT);
    rig.key(Key::Escape, NONE);
    rig.release(rig.at(6.0, 1, 0.5), ALT);
    assert!(rig.items(1).is_empty(), "the drag was taken back");
}

/// Records two notes from the simulated keyboard on the instrument track, from 5 s.
fn record(rig: &mut Rig) -> Item {
    // Selected, it is armed.
    rig.app.session_mut().view_mut().selection.tracks = [rig.tracks()[1].id].into();
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    // Two bars of pre-roll at 120: four seconds; then the take.
    rig.wait(4.0);
    assert!(rig.app.recording());
    for (after, bytes) in [(0.25, [0x90, 60, 100]), (0.75, [0x80, 60, 0]), (0.5, [0x90, 67, 40]), (1.25, [0x80, 67, 0])] {
        assert!(rig.app.simulate_midi(KEYS, after, bytes));
    }
    rig.wait(1.5);
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    rig.items(1).into_iter().find(|i| i.is_midi()).expect("the take")
}

#[test]
fn a_recording_from_the_keyboard_lands_the_notes_and_is_one_undo_step() {
    let mut rig = instrument("midi-record");
    let item = record(&mut rig);
    assert_eq!(rig.undo_title().as_deref(), Some("Record"));
    assert!((item.start - 5.0).abs() < 1e-9, "from the punch-in: {}", item.start);
    let midi = item.midi().unwrap();
    let tempo = rig.tempo();
    let heard = midi.heard(item.start, item.end(), &tempo);
    assert_eq!(heard.iter().map(|(_, _, n)| n.pitch).collect::<Vec<_>>(), [60, 67]);
    let latency = moody_engine::sim::OUTPUT_LATENCY_NS as f64 / 1e9;
    // Played a quarter second into the take, less the output's latency.
    assert!((heard[0].0 - (5.25 - latency)).abs() < 0.01, "{:?}", heard[0]);
    assert!((heard[1].1 - (6.25 - latency)).abs() < 0.01);
    assert_eq!(heard[1].2.vel, 40);
    rig.key(Key::Z, CMD);
    assert!(rig.items(1).iter().all(|i| !i.is_midi()), "undone in one step");
}

#[test]
fn a_recording_from_the_keyboard_shows_its_notes_while_it_is_made() {
    let mut rig = instrument("midi-record-live");
    let track = rig.tracks()[1].id;
    rig.app.session_mut().view_mut().selection.tracks = [track].into();
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(4.0);
    assert!(rig.app.recording());
    rig.wait(0.1);
    assert!(rig.app.recording_span(track).is_some(), "the recording's area grows on a MIDI track too");
    for (after, bytes) in [(0.25, [0x90, 60, 100]), (0.75, [0x80, 60, 0]), (0.5, [0x90, 67, 40])] {
        assert!(rig.app.simulate_midi(KEYS, after, bytes));
    }
    rig.wait(1.0);
    let live = rig.app.live_notes(track);
    assert_eq!(live.iter().map(|n| n.2.pitch).collect::<Vec<_>>(), [60, 67], "both, before the recording is stopped");
    let (_, until) = rig.app.recording_span(track).unwrap();
    assert!(
        (live[1].1 - until).abs() < 0.05,
        "the note still held reaches the playhead, as of the last frame: {:?} {until}",
        live[1]
    );
    // A frame drawn from what the last one read: the rig's wait jumps the clock.
    rig.frame(vec![], NONE);
    rig.look_at("live", rig.row_rect(1));
    rig.wait(0.5);
    assert!(rig.app.live_notes(track)[1].1 > live[1].1, "and grows with it");
    assert!(rig.app.simulate_midi(KEYS, 0.0, [0x80, 67, 0]));
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    assert!(rig.app.live_notes(track).is_empty(), "the item has them now");
    assert!(rig.items(1).iter().any(|i| i.is_midi()));
}

#[test]
fn a_drum_track_s_midi_is_drawn_as_the_drum_grid_s_hits_while_recorded_and_after() {
    let mut rig = instrument("midi-record-drums");
    let track = rig.tracks()[1].id;
    rig.app.session_mut().view_mut().selection.tracks = [track].into();
    rig.app.session_mut().run("track.set_drum_map", serde_json::json!({ "map": "General MIDI" })).unwrap();
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(4.1);
    // Kick and hats on the beats, a snare on two and four.
    for beat in 0..4 {
        let at = 0.1 + beat as f64 * 0.25;
        let hits: &[u8] = if beat % 2 == 0 { &[36, 42] } else { &[38, 42] };
        for &pitch in hits {
            assert!(rig.app.simulate_midi(KEYS, at, [0x90, pitch, 100 - 20 * (beat % 2) as u8]));
            assert!(rig.app.simulate_midi(KEYS, at + 0.05, [0x80, pitch, 0]));
        }
    }
    rig.wait(1.2);
    assert_eq!(rig.app.live_notes(track).len(), 8);
    rig.look_at("live", rig.row_rect(1));
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    let item = rig.items(1).into_iter().find(|i| i.is_midi()).expect("the take");
    assert_eq!(item.midi().unwrap().clip.notes.len(), 8);
    rig.look_at("item", rig.row_rect(1));
}

#[test]
fn a_recording_round_a_loop_from_the_keyboard_keeps_a_take_for_each_pass_played() {
    let mut rig = instrument("midi-loop-record");
    rig.app.session_mut().view_mut().selection.tracks = [rig.tracks()[1].id].into();
    rig.app.session_mut().view_mut().range = Some((5.0, 6.0));
    rig.frame(vec![], NONE);
    rig.key(Key::L, NONE);
    rig.key(Key::R, NONE);
    // Four seconds of pre-roll, then the loop: a note in the first pass, one in the
    // second, and one in the third, which is stopped half way.
    for (after, bytes) in [
        (4.25, [0x90, 60, 100]),
        (4.5, [0x80, 60, 0]),
        (5.25, [0x90, 64, 100]),
        (5.5, [0x80, 64, 0]),
        (6.2, [0x90, 67, 100]),
        (6.3, [0x80, 67, 0]),
    ] {
        assert!(rig.app.simulate_midi(KEYS, after, bytes));
    }
    for _ in 0..65 {
        rig.wait(0.1);
    }
    assert!(rig.app.recording() && (rig.cursor() - 5.5).abs() < 0.02, "{}", rig.cursor());
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    assert_eq!(rig.undo_title().as_deref(), Some("Record"));
    let tempo = rig.tempo();
    let track = rig.tracks()[1];
    let lanes: Vec<(f64, f64, bool, Vec<u8>)> = track
        .lanes
        .iter()
        .map(|l| {
            let i = &l.items[0];
            let pitches = i.midi().unwrap().heard(i.start, i.end(), &tempo).iter().map(|n| n.2.pitch).collect();
            (i.start, (i.end() * 10.0).round() / 10.0, i.mute, pitches)
        })
        .collect();
    assert_eq!(lanes, [(5.0, 6.0, true, vec![60]), (5.0, 6.0, false, vec![64]), (5.0, 5.5, true, vec![67])]);
    let played: Vec<u8> = track.played_midi(None, &tempo).notes.iter().map(|n| n.note.pitch).collect();
    assert_eq!(played, [64], "the last pass played to the end is heard");
    rig.key(Key::Z, CMD);
    assert!(rig.items(1).is_empty(), "undone in one step");
}

#[test]
fn a_midi_item_is_split_trimmed_and_moved_like_any_item() {
    let mut rig = instrument("midi-edit");
    let item = record(&mut rig);
    rig.app.session_mut().view_mut().selection.items = [item.id].into();
    rig.app.session_mut().view_mut().cursor = 5.5;
    rig.frame(vec![], NONE);
    rig.palette("Split items at cursor", &[]);
    let items: Vec<Item> = rig.items(1).into_iter().filter(|i| i.is_midi()).collect();
    assert_eq!(items.len(), 2);
    let tempo = rig.tempo();
    let pitches =
        |i: &Item| i.midi().unwrap().heard(i.start, i.end(), &tempo).iter().map(|(_, _, n)| n.pitch).collect::<Vec<_>>();
    assert_eq!(pitches(&items[0]), [60, 67], "both start before the split");
    assert!(pitches(&items[1]).is_empty());
    // The right piece dragged by its body a second later.
    let middle = (items[1].start + items[1].end()) * 0.5;
    rig.drag(rig.at(middle, 1, 0.6), rig.at(middle + 1.0, 1, 0.6), NONE);
    let moved = rig.items(1).into_iter().find(|i| i.id == items[1].id).unwrap();
    assert!((moved.start - (items[1].start + 1.0)).abs() < 0.05, "{} from {}", moved.start, items[1].start);
}

/// What the timeline shows of the instrument track's row.
fn row(rig: &Rig) -> Rect {
    rig.row_rect(1)
}

#[test]
fn a_recorded_midi_item_is_drawn_as_notes_with_its_name() {
    let mut rig = instrument("midi-drawn");
    record(&mut rig);
    rig.frame(vec![], NONE);
    let r = rig.item_rect(1, 0);
    assert_eq!(rig.texts_in(r), ["MIDI"], "an item with no name of its own says what it is");
    let _ = row(&rig);
}

#[test]
fn the_settings_window_s_audio_lists_the_midi_ports() {
    let mut rig = instrument("midi-audio-panel");
    rig.app.run_menu("audio.panel");
    rig.frame(vec![], NONE);
    // They are under the devices: the last lines of the place.
    for _ in 0..12 {
        rig.key(Key::ArrowDown, NONE);
    }
    assert_eq!(rig.texts_in(rig.settings_row("audio.midi_inputs").rect), ["MIDI inputs", KEYS]);
    assert_eq!(rig.texts_in(rig.settings_row("audio.midi_outputs").rect), ["MIDI outputs", moody_engine::SIM_OUTPUT]);
}
