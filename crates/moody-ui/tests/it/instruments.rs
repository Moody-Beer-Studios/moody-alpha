//! Moody's own instruments in the window (design page `#sampler`, `#piano`): the Drum
//! machine's pads, the Sampler's sound and the Piano's face in the detail column.

use crate::rig::*;
use eframe::egui::{Key, Modifiers};
use moody_model::PadSound;
use serde_json::json;

const NONE: Modifiers = Modifiers::NONE;

/// A rig with an audio track and an instrument track of `kind` under it, its fx open in the
/// mixer's detail column.
fn with_instrument(test: &str, kind: &str) -> Rig {
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav"))]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": kind })).unwrap();
    rig.frame(vec![], NONE);
    rig.open_mixer();
    rig.click(rig.strip(1).fx[0].1.center(), NONE);
    rig.wait(0.3);
    rig
}

fn pads(rig: &Rig) -> Vec<moody_model::Pad> {
    rig.tracks()[1].props.fx[0].pads.clone()
}

#[test]
fn a_drum_machine_shows_its_pads_and_a_click_selects_one_and_plays_its_key() {
    let mut rig = with_instrument("instruments-pads", "drums");
    let fx = rig.tracks()[1].props.fx[0].id;
    let params = rig.mixer().params.unwrap();
    let texts = rig.texts_in(params.rect);
    for want in ["Kick", "Snare", "Closed hat", "Shaker", "Pad 16", "Kick · C2", "Tune"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Snares"), "only the selected pad's rows: {texts:?}");
    rig.look_at("kit", params.rect);
    // Pad 3, the snare, is the third of the bottom row.
    let snare = rig.app.pad_rect(2).unwrap();
    rig.click(snare.center(), NONE);
    assert_eq!(rig.app.pad_shown(fx), 2);
    assert_eq!(rig.app.pads_played(), [38], "the snare's key is played");
    let heard = rig.app.hear_device(0.2);
    assert!(heard.iter().any(|x| x.abs() > 0.01), "the snare sounds through the track");
    let texts = rig.texts_in(rig.mixer().params.unwrap().rect);
    for want in ["Snare · D2", "Tune"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    rig.look_at("snare", rig.mixer().params.unwrap().rect);
}

#[test]
fn files_dropped_on_a_pad_are_its_sound_and_fill_the_empty_pads_after_it() {
    let mut rig = with_instrument("instruments-drop", "drums");
    let tracks = rig.tracks().len();
    let one = wav("Snap.wav");
    rig.drop_file(&one, rig.app.pad_rect(0).unwrap().center());
    assert_eq!(rig.tracks().len(), tracks, "the file is not a track");
    assert_eq!(pads(&rig)[0].sound, Some(PadSound::File(one.to_string_lossy().into_owned())));
    assert_eq!(pads(&rig)[0].name, "Snap");
    let texts = rig.texts_in(rig.mixer().params.unwrap().rect);
    assert!(!texts.iter().any(|t| t == "Drive"), "a sampled pad has no Character row: {texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("waveform · ")), "the pad's picture: {texts:?}");
    rig.look_at("sample", rig.mixer().params.unwrap().rect);
    rig.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(pads(&rig)[0].name, "Kick", "one undo step");
}

#[test]
fn a_pads_menu_renames_it_and_its_drum_grid_row_follows() {
    let mut rig = with_instrument("instruments-menu", "drums");
    let fx = rig.tracks()[1].props.fx[0].id;
    let pad = rig.app.pad_rect(12).unwrap();
    rig.right_click(pad.center(), NONE);
    assert_eq!(rig.app.pad_shown(fx), 12, "the pad is selected");
    let ids = rig.menu_ids();
    for want in ["drums.set_pad_sound", "drums.rename_pad", "drums.set_pad_key", "drums.set_pad_choke", "drums.clear_pad"] {
        assert!(ids.contains(&want), "{want} in {ids:?}");
    }
    rig.choose("Rename a pad…");
    rig.text("Shaker 2");
    rig.key(Key::Enter, NONE);
    assert_eq!(pads(&rig)[12].name, "Shaker 2");
    let map = rig.app.drum_map_of_track(rig.tracks()[1].id).unwrap();
    assert!(map.iter().any(|name| name == "Shaker 2"), "{map:?}");
    rig.right_click(rig.app.pad_rect(12).unwrap().center(), NONE);
    rig.choose("Empty a pad");
    assert_eq!(pads(&rig)[12].sound, None);
}

#[test]
fn a_sound_dropped_on_the_samplers_picture_is_what_it_plays_over_the_keys() {
    let mut rig = with_instrument("instruments-sampler", "sampler");
    let params = rig.mixer().params.unwrap();
    let texts = rig.texts_in(params.rect);
    assert!(texts.iter().any(|t| t == "drop a sound here, or click to choose one"), "{texts:?}");
    rig.look_at("empty", params.rect);
    let file = wav("Rhodes C3.wav");
    rig.drop_file(&file, params.view.unwrap().center());
    assert_eq!(rig.tracks().len(), 2, "the file is not a track");
    assert_eq!(rig.tracks()[1].props.fx[0].file.as_deref(), Some(file.to_string_lossy().as_ref()));
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    let texts = rig.texts_in(params.rect);
    assert!(texts.iter().any(|t| t.contains("Rhodes C3.wav · 4.00 s · root C4")), "{texts:?}");
    for want in ["Root", "Plays", "While held", "Attack", "start", "end"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    rig.look_at("sound", params.rect);
}

#[test]
fn an_item_sliced_from_its_menu_fills_a_drum_machine_whose_part_plays_the_slices() {
    let file = crate::window::transients::hits_wav("instruments-slice.wav", 0.6, 0.25);
    let mut rig = Rig::open("instruments-slice", vec![file.clone()]);
    rig.analysed();
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.right_click(rig.at(1.0, 0, 0.6), NONE);
    rig.choose("Slice to a drum machine");
    let tracks = rig.tracks();
    assert_eq!(tracks.len(), 2, "a track of its own");
    let pads = &tracks[1].props.fx[0].pads;
    let sliced = pads.iter().filter(|p| matches!(&p.sound, Some(PadSound::Slice { .. }))).count();
    assert_eq!(sliced, 14, "a pad a hit: {pads:?}");
    let Some(PadSound::Slice { file: path, .. }) = &pads[0].sound else { panic!() };
    assert_eq!(std::fs::canonicalize(path).unwrap(), std::fs::canonicalize(&file).unwrap(), "found from the project's folder");
    assert!(rig.items(0)[0].mute);
    assert_eq!(rig.undo_title().as_deref(), Some("Slice to a drum machine"));
    rig.look("sliced");
    rig.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(rig.tracks().len(), 1);
}

/// The rect of the selected pad's button `n`: Sound…, Sample…, Record…, Own track.
fn pad_tool(rig: &Rig, n: usize) -> eframe::egui::Rect {
    rig.mixer().params.unwrap().pad_tools[n].1
}

#[test]
fn a_drum_machines_window_shows_its_pads_beside_the_selected_pads_values_and_its_buttons() {
    let mut rig = with_instrument("instruments-window", "drums");
    let fx = rig.tracks()[1].props.fx[0].id;
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    let window = rig.app.fx_window(fx).unwrap();
    let (view, list) = (window.params.view.unwrap(), window.params.list);
    assert!(view.right() < list.left(), "the pads beside the values: {view:?} {list:?}");
    assert!(window.params.pad_tools.iter().all(|(_, r)| r.left() >= view.right()), "the buttons over the values");
    let texts = rig.texts_in(window.rect);
    assert!(texts.iter().any(|t| t.starts_with("level · ")), "the kick's picture: {texts:?}");
    for want in ["Sound…", "Sample…", "Record…", "Own track", "Kick · C2", "Tune"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    rig.look_at("window", window.rect.expand(6.0));
}

#[test]
fn own_track_plays_the_selected_pad_on_a_new_track_and_back_to_kit_takes_it_away() {
    let mut rig = with_instrument("instruments-out", "drums");
    let kit = rig.tracks()[1].id;
    rig.click(rig.app.pad_rect(2).unwrap().center(), NONE);
    rig.click(pad_tool(&rig, 3).center(), NONE);
    let tracks = rig.tracks();
    assert_eq!(tracks.len(), 3, "a track for the pad");
    assert_eq!(tracks[2].props.name, "Snare");
    assert_eq!(tracks[2].props.midi_in.as_ref().and_then(|m| m.track), Some(kit), "it hears the kit's MIDI");
    assert_eq!(pads(&rig)[2].out, Some(tracks[2].id));
    let texts = rig.texts_in(rig.mixer().params.unwrap().rect);
    assert!(texts.iter().any(|t| t == "Back to kit"), "{texts:?}");
    rig.look_at("out", rig.mixer().params.unwrap().rect);
    rig.click(pad_tool(&rig, 3).center(), NONE);
    assert_eq!(rig.tracks().len(), 2, "the pad's track is gone");
    assert_eq!(pads(&rig)[2].out, None);
}

#[test]
fn record_on_a_pad_records_the_inputs_until_stop_and_puts_the_take_on_the_pad() {
    let mut rig = with_instrument("instruments-record", "drums");
    rig.click(rig.app.pad_rect(5).unwrap().center(), NONE);
    rig.click(pad_tool(&rig, 2).center(), NONE);
    assert!(rig.texts_in(pad_tool(&rig, 2)).iter().any(|t| t == "Stop"), "{}", rig.app.message());
    rig.wait(0.5);
    rig.click(pad_tool(&rig, 2).center(), NONE);
    let Some(PadSound::File(path)) = pads(&rig)[5].sound.clone() else { panic!("{:?} {}", pads(&rig)[5], rig.app.message()) };
    assert!(std::path::Path::new(&path).exists(), "{path}");
    assert!(rig.texts_in(pad_tool(&rig, 2)).iter().any(|t| t == "Record…"));
}

#[test]
fn a_click_on_the_samplers_keys_plays_that_key_on_its_track() {
    let mut rig = with_instrument("instruments-keys", "sampler");
    rig.drop_file(&wav("Rhodes C3.wav"), rig.mixer().params.unwrap().view.unwrap().center());
    rig.wait(0.5);
    let view = rig.mixer().params.unwrap().view.unwrap();
    // The keys span the view's width under the sound: the fifteen white keys from C3, the
    // octave under the root's; G4 is the twelfth.
    let white = (view.width() - 4.0) / 15.0;
    rig.click(eframe::egui::pos2(view.left() + 2.0 + white * 11.5, view.bottom() - 8.0), NONE);
    assert_eq!(rig.app.pads_played().last(), Some(&67));
    let heard = rig.app.hear_device(0.3);
    assert!(heard.iter().any(|x| x.abs() > 0.01), "it sounds through the track");
    rig.look_at("keys", rig.mixer().params.unwrap().rect);
}

#[test]
fn a_piano_track_shows_the_pianos_settings_as_rows() {
    let mut rig = with_instrument("instruments-piano", "piano");
    assert_eq!(rig.tracks()[1].props.name, "Piano");
    assert!(!rig.texts().iter().any(|(_, t)| t.contains("has no instrument")), "the Piano plays its MIDI");
    let params = rig.mixer().params.unwrap();
    rig.look_at("rows", params.rect);
    // The column is narrow: the face on top, the rows under it scroll.
    let mut seen = rig.texts_in(params.rect);
    for _ in 0..4 {
        rig.move_to(params.rect.center(), NONE);
        let wheel = eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: eframe::egui::vec2(0.0, -120.0),
            modifiers: NONE,
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
        };
        rig.frame(vec![eframe::egui::Event::PointerMoved(params.rect.center()), wheel], NONE);
        seen.extend(rig.texts_in(rig.mixer().params.unwrap().rect));
    }
    for want in ["Hardness", "Room", "Sympathetic", "Phantoms", "Stretch", "Variation", "Action noise", "Level"] {
        assert!(seen.iter().any(|t| t == want), "{want} in {seen:?}");
    }
    rig.look_at("rows-scrolled", rig.mixer().params.unwrap().rect);
}

/// Where white key `white` (from A0, 0 to 51) of a Piano's face in `view` is, low on the key
/// where only the white keys are: the keys lie between a band for the dampers over them and
/// one for the names under them.
fn piano_white(view: eframe::egui::Rect, white: usize, part: f32) -> eframe::egui::Pos2 {
    let (top, bottom) = (view.top() + 7.0, view.bottom() - 11.0);
    let w = view.width() / 52.0;
    eframe::egui::pos2(view.left() + (white as f32 + 0.5) * w, top + (bottom - top) * part)
}
/// C4's white key, from A0.
const C4: usize = 23;

fn piano_readout(rig: &Rig) -> std::sync::Arc<moody_dsp::fx::Readout> {
    let fx = rig.tracks()[1].props.fx[0].id;
    rig.app.fx_readout(fx).expect("the piano's readout")
}

#[test]
fn a_pianos_window_shows_its_presets_keys_pedals_and_its_rows_in_three_groups() {
    let mut rig = with_instrument("instruments-piano-window", "piano");
    let fx = rig.tracks()[1].props.fx[0].id;
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    let window = rig.app.fx_window(fx).unwrap();
    let params = &window.params;
    let view = params.view.unwrap();
    assert!(view.width() > 600.0, "the 88 keys across the window: {view:?}");
    let pedals = params.pedals.iter().fold(eframe::egui::Rect::NOTHING, |a, (_, r)| a.union(*r));
    assert!(
        pedals.top() > view.bottom() && params.rows.iter().all(|(_, r)| r.left() > pedals.right()),
        "the pedals left of the rows"
    );
    let column = |name: &str| params.rows.iter().find(|(n, _)| *n == name).unwrap().1.left();
    assert_eq!(column("hardness"), column("noise"), "Touch in one column");
    assert!(column("hardness") < column("sympathetic") && column("sympathetic") < column("room"), "Touch, Strings, Room");
    assert!(window.rect.bottom() >= pedals.bottom(), "the window holds its pedals");
    let texts = rig.texts_in(window.rect);
    for want in [
        "Grand",
        "Bright",
        "Mellow",
        "Close",
        "Dry",
        "Soft",
        "Sostenuto",
        "Sustain",
        "CC 64",
        "C4",
        "Touch",
        "Strings",
        "Room",
        "Hardness",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    rig.look_at("window", window.rect.expand(6.0));
}

#[test]
fn a_key_pressed_on_the_pianos_face_sounds_until_let_go_and_lights_as_it_rings() {
    let mut rig = with_instrument("instruments-piano-key", "piano");
    let view = rig.mixer().params.unwrap().view.unwrap();
    let readout = piano_readout(&rig);
    let c4 = 60 - 21;
    rig.press(piano_white(view, C4, 0.9), NONE);
    let heard = rig.app.hear_device(0.3);
    assert!(heard.iter().any(|x| x.abs() > 0.01), "it sounds through the track");
    assert_eq!(readout.get(moody_dsp::fx::piano::STATES + c4) % 2.0, 1.0, "the key is down");
    assert!(readout.get(moody_dsp::fx::piano::LEVELS + c4) > 0.5, "and lit, pressed near its front");
    rig.frame(vec![], NONE);
    rig.look_at("held", view.expand(4.0));
    rig.release(piano_white(view, C4, 0.9), NONE);
    rig.app.hear_device(0.6);
    assert_eq!(readout.get(moody_dsp::fx::piano::STATES + c4), 0.0, "let go, its damper falls");
    assert!(readout.get(moody_dsp::fx::piano::LEVELS + c4) < 0.3, "and it fades");
    // The Sustain held: a key let go rings on, its damper and every other one up.
    let sustain = rig.mixer().params.unwrap().pedals.iter().find(|(cc, _)| *cc == 64).unwrap().1;
    // One pointer cannot hold a pedal and play: a click leaves the pedal down.
    rig.click(sustain.center(), NONE);
    rig.click(piano_white(view, C4 + 2, 0.9), NONE);
    rig.app.hear_device(0.6);
    assert_eq!(readout.get(moody_dsp::fx::piano::SUSTAIN), 1.0);
    assert!(readout.get(moody_dsp::fx::piano::LEVELS + c4 + 4) > 0.5, "E4 rings under the pedal");
    rig.frame(vec![], NONE);
    rig.look_at("pedalled", rig.mixer().params.unwrap().rect);
    rig.click(sustain.center(), NONE);
    rig.app.hear_device(0.1);
    assert_eq!(readout.get(moody_dsp::fx::piano::SUSTAIN), 0.0, "the next press lifts it");
    // Held longer than a click, it comes up when let go.
    rig.press(sustain.center(), NONE);
    rig.wait(0.5);
    rig.app.hear_device(0.05);
    assert_eq!(readout.get(moody_dsp::fx::piano::SUSTAIN), 1.0);
    rig.release(sustain.center(), NONE);
    rig.app.hear_device(0.1);
    assert_eq!(readout.get(moody_dsp::fx::piano::SUSTAIN), 0.0, "held, then let go");
}

#[test]
fn a_drag_across_the_pianos_keys_plays_each_key_it_passes() {
    let mut rig = with_instrument("instruments-piano-glissando", "piano");
    let view = rig.mixer().params.unwrap().view.unwrap();
    let readout = piano_readout(&rig);
    rig.press(piano_white(view, C4, 0.9), NONE);
    rig.move_to(piano_white(view, C4 + 1, 0.9), NONE);
    rig.move_to(piano_white(view, C4 + 2, 0.9), NONE);
    rig.app.hear_device(0.1);
    let down: Vec<usize> = (0..88).filter(|n| readout.get(moody_dsp::fx::piano::STATES + n) % 2.0 == 1.0).collect();
    assert_eq!(down, vec![64 - 21], "only the last key passed is down");
    for n in [60 - 21, 62 - 21, 64 - 21] {
        assert!(readout.get(moody_dsp::fx::piano::LEVELS + n) > 0.05, "key {n} was played");
    }
    rig.release(piano_white(view, C4 + 2, 0.9), NONE);
}

#[test]
fn a_piano_preset_sets_its_rows_as_one_undo_step_and_a_changed_row_marks_it() {
    let mut rig = with_instrument("instruments-piano-preset", "piano");
    let presets = rig.mixer().params.unwrap().presets.clone();
    let value = |rig: &Rig, name: &str| match &rig.tracks()[1].props.fx[0].kind {
        moody_model::FxKind::Builtin { params, .. } => params.get(name).copied(),
        _ => None,
    };
    rig.click(presets[4].1.center(), NONE);
    assert_eq!(value(&rig, "room"), Some(0.0), "Dry");
    let lit = rig.texts_in(presets[4].1);
    assert!(lit.iter().any(|t| t == "Dry"), "{lit:?}");
    rig.key(Key::Z, Modifiers::COMMAND);
    assert_ne!(value(&rig, "room"), Some(0.0), "one undo step takes it back");
    rig.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    let fx = rig.tracks()[1].props.fx[0].id.to_string();
    rig.app.session_mut().run("fx.set_param", json!({ "fx": fx, "param": "hardness", "value": 120.0 })).unwrap();
    rig.frame(vec![], NONE);
    assert!(rig.texts_in(presets[4].1).iter().any(|t| t == "Dry ·"), "a row changed since");
}

#[test]
fn what_is_played_on_the_pianos_face_while_recording_is_recorded_on_its_track_armed_or_not() {
    let mut rig = with_instrument("instruments-piano-record", "piano");
    let (audio, piano) = (rig.tracks()[0].id, rig.tracks()[1].id);
    rig.app.session_mut().view_mut().selection.tracks = [audio].into();
    rig.frame(vec![], NONE);
    assert!(!rig.tracks()[1].props.armed, "the piano is not armed");
    let params = rig.mixer().params.unwrap();
    let (view, sustain) = (params.view.unwrap(), params.pedals.iter().find(|(cc, _)| *cc == 64).unwrap().1);
    rig.key(Key::R, NONE);
    rig.wait(0.5);
    assert!(rig.app.recording());
    rig.click(sustain.center(), NONE);
    rig.wait(0.1);
    rig.press(piano_white(view, C4, 0.9), NONE);
    rig.wait(0.3);
    rig.release(piano_white(view, C4, 0.9), NONE);
    rig.wait(0.1);
    rig.click(sustain.center(), NONE);
    rig.wait(0.3);
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    let items = rig.items(1);
    let item = items.iter().find(|i| i.is_midi()).unwrap_or_else(|| panic!("a take on {piano:?}: {}", rig.app.message()));
    let clip = &item.midi().unwrap().clip;
    assert_eq!(clip.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), vec![60]);
    assert!(clip.notes[0].vel > 110, "pressed near its front: {}", clip.notes[0].vel);
    assert!(format!("{:?}", clip).contains("64"), "the pedal too: {clip:?}");
}
