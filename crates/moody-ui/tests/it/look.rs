//! Pictures of the window in the states most worth seeing. Each test renders through
//! wgpu, so a frame that cannot be drawn, or text no font has, fails here; the pictures
//! land in `target/tmp/look/<test>/` for anyone who wants to see them. They are also
//! the examples of how to look at the window from a test: see `rig/look.rs`.

use crate::rig::*;
use eframe::egui::{Key, Modifiers, Rect, Shape, vec2};

#[test]
fn the_timeline_draws_its_tracks_and_items() {
    let mut rig = Rig::new("look-timeline");
    rig.look("window");
    rig.look_at("first-item", rig.item_rect(0, 0));
    let header = rig.texts_in(rig.row_rect(0));
    assert!(header.contains(&"look-timeline-one".to_string()), "{header:?}");
    let top: Vec<String> = rig.texts_in(rig.app.layout().ruler).into_iter().take(3).collect();
    assert_eq!(top, ["1", "2", "3"]);
}

/// The marks in the ruler left to right: the height of each, and whether it stands at a number.
fn ruler_marks(rig: &Rig) -> Vec<f32> {
    let ruler = rig.app.layout().ruler;
    let mut marks: Vec<(f32, f32)> = rig
        .output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.width() == 1.0 && ruler.contains_rect(r.rect) => Some((r.rect.left(), r.rect.height())),
            _ => None,
        })
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks.into_iter().map(|(_, h)| h).collect()
}

#[test]
fn the_ruler_marks_its_numbered_bars_long_and_what_lies_between_short_clear_of_the_range() {
    for (theme, name) in [("theme = \"dark\"\n", "look-ruler-dark"), ("theme = \"light\"\n", "look-ruler-light")] {
        let mut rig = Rig::open_with_files(name, vec![wav("look-ruler.wav")], None, Some(theme));
        rig.stand_at(1.0);
        rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 3.0 })).unwrap();
        rig.quiet_frame();
        let ruler = rig.app.layout().ruler;
        // Every bar has its number: the marks between are the three other beats.
        assert_eq!(ruler_marks(&rig)[..5], [8.0, 4.0, 4.0, 4.0, 8.0]);
        let near = Rect::from_min_size(ruler.min - vec2(60.0, 6.0), vec2(620.0, 44.0));
        rig.look_at("beats", near);
        let band = rig.texts().into_iter().find(|(_, text)| text == "1.3").unwrap().0;
        for (at, text) in rig.texts() {
            if ["1", "2", "3"].contains(&text.as_str()) && ruler.contains(at.center()) {
                assert!(at.center().y + 4.0 <= band.center().y - 4.0, "{text} lies on the range's band");
            }
        }
        // Further out every other bar has one, and the bar between a short mark.
        for _ in 0..3 {
            rig.app.run_menu_with("view.zoom_out", serde_json::json!({}));
        }
        rig.quiet_frame();
        assert_eq!(ruler_marks(&rig)[..5], [8.0, 4.0, 8.0, 4.0, 8.0]);
        rig.look_at("bars", near);
    }
}

#[test]
fn the_palette_draws_over_the_dimmed_window() {
    let mut rig = Rig::new("look-palette");
    rig.key(Key::K, CMD);
    rig.text("tempo");
    rig.look("window");
    assert!(rig.texts().iter().any(|(_, text)| text == "Set tempo"));
}

#[test]
fn lanes_draw_their_rows_under_the_track_that_shows_what_plays() {
    let mut rig = Rig::new("look-takes");
    rig.record(0, 1.0, 3.0);
    rig.look("window");
    let rows: Vec<String> = rig.texts().into_iter().map(|(_, text)| text).collect();
    // Every lane has its own name, the first one too, and under them is the empty row.
    for name in ["Take 1", "Take 2", "New take"] {
        assert!(rows.iter().any(|text| text == name), "{name} is not drawn: {rows:?}");
    }
    assert!(!rows.iter().any(|text| text == "Main"), "there is no main lane: {rows:?}");
}

#[test]
fn a_pedal_track_draws_its_program_and_snapshot_as_named_blocks_under_the_sections() {
    let (mut rig, row, _, snapshot, expression) = crate::controllers::song("look-pedal");
    rig.stand_at(9.0);
    rig.look_at("pedal", crate::controllers::pedal_area(&rig, expression));
    assert_eq!(rig.texts_in(rig.auto_row(snapshot).rect), ["Clean", "Crunch", "Lead"]);
    // The header's menu: inputs, where the MIDI goes, the maps.
    rig.click(rig.head(row).name.center(), NONE);
    rig.click(rig.head(row).input.unwrap().center(), NONE);
    let rows = rig.app.input_menu();
    rig.look_at("menu", Rect::from_min_max(rows[0].min - vec2(10.0, 10.0), rows[rows.len() - 1].max + vec2(10.0, 10.0)));
}

#[test]
fn the_light_theme_draws() {
    let paths = vec![wav("look-light-one.wav")];
    let mut rig = Rig::open_with_files("look-light", paths, None, Some("theme = \"light\"\n"));
    rig.look("window");
}

#[test]
fn the_built_ins_draw_their_pictures_while_the_simulated_device_plays() {
    let paths = vec![wav("look-builtins-one.wav"), wav("look-builtins-two.wav")];
    let mut rig = Rig::simulated("look-builtins", paths);
    for (row, kind) in [(0, "eq"), (0, "analyser"), (0, "loudness"), (1, "compressor"), (1, "limiter"), (1, "reverb")] {
        rig.on_track(row, "fx.add", serde_json::json!({ "kind": kind }));
    }
    let set = |rig: &mut Rig, row: usize, n: usize, values: &str| {
        let args = serde_json::json!({ "fx": rig.tracks()[row].props.fx[n].id.to_string(), "values": values });
        rig.app.session_mut().run("fx.set_params", args).unwrap();
    };
    set(&mut rig, 0, 0, "gain_2=6 freq_2=300 gain_4=-8 q_4=3 type_1=1 freq_1=60 gain_6=4");
    set(&mut rig, 1, 0, "threshold=-30");
    set(&mut rig, 1, 1, "ceiling=-30");
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.5);
    rig.wait(0.5);

    // The EQ with a handle held: the curve over the spectrum, the band's rows in sight.
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    let handle = rig.app.eq_handle(1).unwrap();
    rig.press(handle, Modifiers::NONE);
    rig.move_to(handle + vec2(30.0, -10.0), Modifiers::NONE);
    let params = rig.mixer().params.unwrap();
    rig.look_at("eq", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["EQ", "1", "6", "1k", "Band 2", "Frequency"] {
        assert!(texts.contains(&want.to_string()), "{want}: {texts:?}");
    }
    rig.release(handle + vec2(30.0, -10.0), Modifiers::NONE);
    rig.look_at("thumbnail", rig.strip(0).eq.expand(4.0));

    for (row, n, name, want) in [
        (0, 1, "analyser", "Peak hold"),
        (0, 2, "loudness", "LUFS"),
        (1, 0, "compressor", "Threshold"),
        (1, 1, "limiter", "Gain reduction"),
        (1, 2, "reverb", "Pre-delay"),
    ] {
        rig.click(rig.strip(row).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        assert!(texts.contains(&want.to_string()), "{name}: {texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("−0.0")), "{name} reads minus zero: {texts:?}");
    }
    rig.look("mixer");
}

#[test]
fn the_gate_the_delay_the_saturator_and_the_tuner_draw_what_they_do() {
    let paths = vec![wav("look-more-builtins-one.wav"), wav("look-more-builtins-two.wav")];
    let mut rig = Rig::simulated("look-more-builtins", paths);
    for (row, kind) in [(0, "gate"), (0, "delay"), (0, "saturator"), (1, "tuner")] {
        rig.on_track(row, "fx.add", serde_json::json!({ "kind": kind }));
    }
    let set = |rig: &mut Rig, row: usize, n: usize, values: &str| {
        let args = serde_json::json!({ "fx": rig.tracks()[row].props.fx[n].id.to_string(), "values": values });
        rig.app.session_mut().run("fx.set_params", args).unwrap();
    };
    // The sound falls from full scale to silence over 4 s: the gate opens, then shuts.
    set(&mut rig, 0, 0, "threshold=-6 hysteresis=3 release=30");
    set(&mut rig, 0, 1, "mode=1");
    set(&mut rig, 0, 2, "drive=12");
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    for (row, n, name, wants) in [
        (0, 0, "gate", &["Open", "Hysteresis", "now"][..]),
        (0, 1, "delay", &["1/8 D · 375 ms", "Ping-pong", "L ↑ R ↓"][..]),
        (0, 2, "saturator", &["Tape", "+12.0 dB", "Auto gain"][..]),
        (1, 0, "tuner", &["G", "4", "A = 440", "Reference"][..]),
    ] {
        rig.click(rig.strip(row).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
    // Two seconds on, the sound is under the gate's threshold: it has shut.
    rig.wait(1.0);
    rig.wait(1.0);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("gate-shut", params.rect);
    assert!(rig.texts_in(params.rect).contains(&"Closed".to_string()));
}

#[test]
fn the_delays_right_side_and_its_duck_draw_what_they_do() {
    let mut rig = Rig::simulated("look-delay-rows", vec![wav("look-delay-rows.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "delay" }));
    let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[0].id.to_string(), "values": "right=9 duck=100 diffuse=50" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("delay", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["1/8 D · 1/4", "L ↑ R ↓", "Ducked −24 dB", "Right"] {
        assert!(texts.iter().any(|t| t.contains(want)), "{want} in {texts:?}");
    }
    // The last rows are further down: the wheel over the rows brings them in.
    let wheel = eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -200.0),
        modifiers: Modifiers::NONE,
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![eframe::egui::Event::PointerMoved(params.rect.center()), wheel], Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("delay-last-rows", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["Duck", "100 %", "Diffuse", "50 %"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn the_tape_echo_draws_its_heads_and_says_when_it_runs_away() {
    let mut rig = Rig::simulated("look-tape-echo", vec![wav("look-tape-echo.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "tape" }));
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "tape" }));
    let set = |rig: &mut Rig, n: usize, values: &str| {
        let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[n].id.to_string(), "values": values });
        rig.app.session_mut().run("fx.set_params", args).unwrap();
    };
    set(&mut rig, 0, "feedback=60");
    set(&mut rig, 1, "feedback=110 heads=6 character=1");
    rig.open_mixer();
    for (n, name, wants) in [
        (0, "tape", &["heads 1 + 3 · 60 %", "wow", "Heads", "1 + 3", "Flutter"][..]),
        (1, "tape-runaway", &["Runaway · 110 %", "chorus", "1 + 2 + 3"][..]),
    ] {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t == want), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_pitch_delay_draws_each_repeat_a_step_further() {
    let mut rig = Rig::simulated("look-pitch-delay", vec![wav("look-pitch-delay.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "pitch_delay" }));
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "pitch_delay" }));
    let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[1].id.to_string(), "values": "pitch=1 feedback=70" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    for (n, name, wants) in
        [(0, "up", &["+12 st · 55 %", "+36", "Pitch"][..]), (1, "down", &["−7 st · 70 %", "−21", "−7 st"][..])]
    {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t == want), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_reverse_delay_draws_its_slices_swelling_backwards() {
    let mut rig = Rig::simulated("look-reverse-delay", vec![wav("look-reverse-delay.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "reverse_delay" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("reverse-delay", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["1/4 · 500 ms", "played", "Smooth", "25 %"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn the_multi_tap_draws_its_pattern_with_the_taps_to_each_side() {
    let mut rig = Rig::simulated("look-multi-tap", vec![wav("look-multi-tap.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "multi_tap" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("multi-tap", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["7 taps · 1/16", "L ↑  R ↓", "Swing", "−30 %"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn item_names_stand_in_a_strip_over_the_waveform_and_long_track_names_end_before_the_buttons() {
    let name = "look-names-a-rather-long-name-for-a-track";
    let mut rig = Rig::open("look-names", vec![wav(&format!("{name}.wav"))]);
    let lanes = rig.app.layout().lanes;
    rig.look_at("header", rig.row_rect(0).with_max_x(lanes.left()));
    rig.look_at("item-start", rig.item_rect(0, 0).with_max_x(rig.at(1.0, 0, 0.0).x));

    // The name stands in the strip across the item's top, which the waveform is drawn under.
    let item = rig.item_rect(0, 0);
    let label = rig.texts().into_iter().find(|(r, t)| t == name && r.left() >= lanes.left()).expect("the item's name is drawn").0;
    // The strip is 15 high; `item_rect` has a margin of 4 round the item.
    let strip = 15.0;
    assert!(label.top() >= item.top() + 4.0 && label.bottom() <= item.top() + 4.0 + 2.0 + strip, "{label:?} in {item:?}");
    let wave = rig.output.shapes.iter().find_map(|c| match &c.shape {
        Shape::Mesh(m) if !m.vertices.is_empty() => m.vertices.iter().map(|v| v.pos.y).reduce(f32::min),
        _ => None,
    });
    assert!(wave.unwrap() >= item.top() + 4.0 + 2.0 + strip, "the waveform is drawn over the item's name");

    // In the header the name is cut short with "…" before the mute button.
    let header: Vec<(Rect, String)> = rig.texts().into_iter().filter(|(r, _)| r.left() < lanes.left()).collect();
    let find = |text: &str| header.iter().find(|(_, t)| t == text).map(|(r, _)| *r).unwrap();
    assert!(find(name).right() + 4.0 <= find("M").left(), "{header:?}");
}

#[test]
fn automation_lanes_draw_under_their_track_beside_take_lanes() {
    let mut rig = Rig::new("look-automation");
    rig.record(0, 1.0, 3.0);
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(1, "pan");
    for (lane, points) in [(gain, [(0.5, 0.0), (1.5, -12.0), (2.5, -3.0)]), (pan, [(1.0, -1.0), (2.0, 0.0), (3.0, 1.0)])] {
        for (t, v) in points {
            let args = serde_json::json!({ "lane": lane.to_string(), "seconds": t, "value": v });
            rig.app.session_mut().run("automation.add_point", args).unwrap();
        }
    }
    rig.frame(vec![], Modifiers::NONE);
    rig.look("window");
    rig.look_at("pan", rig.auto_row(pan).head.union(rig.auto_row(pan).rect));
    assert_eq!(rig.texts_in(rig.auto_row(gain).head), ["Gain", "W", "0.0 dB"]);
    assert_eq!(rig.texts_in(rig.auto_row(pan).head), ["Pan", "W", "L100"]);
    // A track with lanes says its mode beside the automation's icon; one without has the
    // icon alone.
    let head = rig.head(0);
    rig.look_at("line-2-with-takes", head.rect);
    assert_eq!(rig.texts_in(head.automation.unwrap()), ["read"]);
    assert_eq!(head.automation.unwrap().left(), head.auto_rows.unwrap().right(), "{head:?}");
    assert!(head.automation.unwrap().right() < head.takes.unwrap().left(), "{head:?}");
}

#[test]
fn the_foot_of_the_track_list_names_the_set_and_counts_what_is_hidden() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut rig = Rig::with_tracks("look-hidden", &names);
    let ids: Vec<_> = rig.tracks().iter().map(|t| t.id).collect();
    for (n, title) in ["Drums", "Kick", "Snare", "Gtr L", "Gtr R", "Vox"].iter().enumerate() {
        rig.on_track(n, "track.rename", serde_json::json!({ "name": title }));
    }
    let run = |rig: &mut Rig, tracks: &[usize], action: &str| {
        rig.app.session_mut().view_mut().selection.tracks = tracks.iter().map(|n| ids[*n]).collect();
        let args =
            if action == "track.move_into" { serde_json::json!({ "parent": ids[0].to_string() }) } else { serde_json::json!({}) };
        rig.app.session_mut().run(action, args).unwrap();
    };
    run(&mut rig, &[1, 2], "track.move_into");
    rig.select_no_tracks();
    rig.toggle_arm(5);
    run(&mut rig, &[0, 3], "set.save");
    run(&mut rig, &[2], "track.hide");
    rig.frame(vec![], Modifiers::NONE);
    let foot = rig.app.layout().foot.unwrap();
    let near = Rect::from_min_max(foot.left_top() - vec2(0.0, 30.0), foot.right_bottom() + vec2(60.0, 0.0));
    rig.look_at("foot", near);
    // The set's name above, so that a long one cannot push the count out of sight.
    assert_eq!(rig.texts_in(foot), ["Drums + Gtr L · changed", "3 hidden · 1 armed", "Show all"]);
}

/// A MIDI track with three takes chosen in turn, a note of the first held over the first
/// cut, above an audio track chosen the same way (C-7); once in each theme.
#[test]
fn midi_takes_draw_their_notes_as_they_play_beside_audio_takes() {
    for (test, settings) in [("look-midi-comp", None), ("look-midi-comp-light", Some("theme = \"light\"\n"))] {
        let paths = vec![wav(&format!("{test}-keys.wav")), wav(&format!("{test}-vocal.wav"))];
        let mut rig = Rig::open_with_files(test, paths, None, settings);
        crate::window::midi_takes::midi_takes(&mut rig, 0);
        // The audio track: its item on three lanes, chosen at the same places.
        let (track, item) = (rig.tracks()[1].id, rig.items(1)[0].id.to_string());
        let s = rig.app.session_mut();
        for _ in 0..2 {
            s.run("lane.copy_item", serde_json::json!({ "item": item, "lane": "new" })).unwrap();
        }
        for (n, start, end) in [(0, 0.0, 1.0), (1, 1.0, 2.0), (2, 2.0, 4.0)] {
            let lane = s.project().track(track).unwrap().lanes[n].id.to_string();
            s.run("lanes.activate", serde_json::json!({ "lane": lane, "start": start, "end": end })).unwrap();
        }
        s.view_mut().takes_shown.insert(track);
        s.view_mut().selection = Default::default();
        rig.frame(vec![], Modifiers::NONE);
        let l = rig.app.layout();
        let both =
            Rect::from_min_max(rig.row_rect(0).min, eframe::egui::pos2(rig.at(4.4, 0, 0.0).x, l.lanes.top() + l.rows_height));
        rig.look_at("comps", both);
        let texts = rig.texts_in(both);
        for name in ["Take 1", "Take 2", "Take 3", "New take"] {
            assert_eq!(texts.iter().filter(|t| *t == name).count(), 2, "{name} on both tracks: {texts:?}");
        }
        // The MIDI track's own row, closer: the held note ends on the cut at 1 s.
        let comp = Rect::from_min_max(rig.at(0.0, 0, 0.0), rig.at(4.0, 0, 1.0)).expand(3.0);
        rig.look_at("midi-comp-row", comp);
    }
}

/// A file of four sung "words" with silence between them, a second each: so that what
/// lies behind a waveform can be seen between its words.
pub fn words(name: &str, pitch: f32) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let sample = |i: usize| {
        let t = (i % 48_000) as f32 / 48_000.0;
        let shape = if t < 0.7 { (t / 0.7 * std::f32::consts::PI).sin().powf(0.6) } else { 0.0 };
        (i as f32 * pitch).sin() * shape * 0.8
    };
    let samples: Vec<f32> = (0..48_000 * 4).flat_map(|i| [sample(i); 2]).collect();
    moody_engine::save_wav(&path, 48_000, &samples).unwrap();
    path
}

/// A track sung three times, the takes a little apart, with a stretch of the first take
/// chosen back and the end of the last take muted: three lanes, a choice, and a place
/// where nothing plays. The lanes are shown.
pub fn three_takes(test: &str, settings: Option<&str>) -> Rig {
    let mut rig = Rig::open_with_files(test, vec![words(&format!("{test}-one.wav"), 0.05)], None, settings);
    for (n, at) in [(2, 1.0), (3, 2.0)] {
        rig.drop_file(&words(&format!("{test}-{n}.wav"), 0.03 * n as f32), rig.at(at, 0, 0.5));
    }
    rig.settle();
    rig.swipe(rig.on_lane(2.0, 0, 0.5), rig.on_lane(3.0, 0, 0.5));
    let last = rig.tracks()[0].lanes[2].items.last().unwrap().clone();
    rig.click(rig.on_lane(last.start + 0.5, 2, 0.6), NONE);
    rig.key(Key::M, NONE);
    rig.key(Key::Escape, NONE);
    rig
}

/// Where a track with lanes is drawn: its own row and the rows under it, headers too.
fn lanes_rect(rig: &Rig, until: f64) -> Rect {
    let l = rig.app.layout();
    Rect::from_min_max(rig.row_rect(0).min, eframe::egui::pos2(rig.at(until, 0, 0.0).x, l.lanes.top() + l.rows_height))
}

/// Takes as lanes (DESIGN §7): shown, the row and the lanes are in each lane's colour;
/// hidden, the row is in the track's, with slanted lines where there is a choice; where
/// nothing plays, what lies muted beneath is dim on the row. No piece is named. Once in each
/// theme.
#[test]
fn a_track_with_takes_draws_what_plays_in_lane_colours_shown_and_in_its_own_hidden() {
    for (test, settings) in [("look-lanes", None), ("look-lanes-light", Some("theme = \"light\"\n"))] {
        let mut rig = three_takes(test, settings);
        rig.look_at("shown", lanes_rect(&rig, 6.5));
        let row = Rect::from_min_max(rig.at(0.0, 0, 0.0), rig.at(6.5, 0, 1.0));
        assert_eq!(rig.texts_in(row), Vec::<String>::new(), "pieces of a track with takes are not named");
        assert_eq!(rig.tracks()[0].stacked(), [(1.0, 5.0)]);
        rig.key(Key::T, NONE);
        rig.look_at("hidden", lanes_rect(&rig, 6.5));
        assert!(rig.head(0).takes.is_some(), "the folded track keeps its lanes button");
    }
}

/// A cut in the row of a track with takes lights up under the pointer, down through its
/// lanes; a crossfade at it is drawn as crossfades are; and a take dragged to another
/// track leaves the rows where they are until it is let go.
#[test]
fn a_cut_lights_up_under_the_pointer_and_a_take_dragged_to_another_track_moves_no_row_until_it_is_let_go() {
    let test = "look-cut";
    let paths = vec![words(&format!("{test}-a.wav"), 0.05), words(&format!("{test}-b.wav"), 0.04)];
    let mut rig = Rig::open_with_files(test, paths, None, None);
    rig.drop_file(&words(&format!("{test}-c.wav"), 0.07), rig.at(1.0, 0, 0.5));
    rig.settle();
    let around = |rig: &Rig| Rect::from_min_max(rig.at(0.3, 0, 0.0), rig.on_lane(2.0, 2, 0.0));
    let cut = rig.at(1.0, 0, 0.5);
    rig.move_to(cut + vec2(2.0, 0.0), NONE);
    rig.look_at("cut-lit", around(&rig));
    rig.drag(cut, cut + vec2(15.0, 0.0), ALT);
    rig.move_to(rig.at(5.5, 1, 0.5), NONE);
    rig.look_at("crossfade", around(&rig));
    assert!(rig.tracks()[0].cuts()[0].fade > 0.2);
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    let (height, to) = (rig.app.layout().rows_height, rig.at(3.0, 1, 0.5));
    rig.press(rig.on_lane(2.0, 1, 0.6), NONE);
    rig.move_to(to, NONE);
    rig.look_at("to-track-mid", lanes_rect(&rig, 6.5));
    assert_eq!(rig.app.layout().rows_height, height);
    assert!(rig.texts_in(lanes_rect(&rig, 6.5)).contains(&"New take".to_string()));
    rig.release(to, NONE);
    rig.move_to(rig.at(5.5, 1, 0.9), NONE);
    rig.look_at("to-track-after", lanes_rect(&rig, 6.5));
    // The track it left has one lane and folds; the one it landed on shows its two.
    let names = rig.texts_in(lanes_rect(&rig, 6.5));
    assert_eq!(names.iter().filter(|t| t.starts_with("Take ")).count(), 2, "{names:?}");
    assert_eq!(rig.tracks().iter().map(|t| t.lanes.len()).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn a_row_too_low_for_the_strip_draws_no_item_name() {
    let name = "look-low-row";
    let settings = "track_height = 24\n";
    let mut rig = Rig::open_on(name, vec![wav(&format!("{name}.wav"))], None, Some(settings), None);
    let lanes = rig.app.layout().lanes;
    rig.look_at("row", rig.row_rect(0));
    assert_eq!(rig.texts_in(rig.item_rect(0, 0).intersect(lanes)), Vec::<String>::new());
}

/// A lane heard alone (`S` in its header) is what the track's row shows, all of it, in
/// place of what plays (DESIGN §7).
#[test]
fn the_tracks_row_shows_the_lane_that_is_heard_alone() {
    let mut rig = Rig::new("look-alone");
    // A take from 1 to 3 s over the first item: it plays there, and take 1 is muted under it.
    rig.record(0, 1.0, 3.0);
    let pixel = |rig: &mut Rig, at: eframe::egui::Pos2| {
        let image = rig.render();
        *image.get_pixel((at.x * PIXELS_PER_POINT) as u32, (at.y * PIXELS_PER_POINT) as u32)
    };
    // At 2 s, the middle of the waveform's upper channel: in the row under the name's strip,
    // in the lane, which has no strip, a quarter down.
    let (row, lane) = (rig.at(2.0, 0, 0.42), rig.on_lane(0.5, 0, 0.25));
    let wave = pixel(&mut rig, lane);
    let plays = pixel(&mut rig, row);
    assert_ne!(plays, wave, "take 2, which has no waveform to speak of, plays there");
    rig.key(Key::T, NONE);
    let folded = pixel(&mut rig, row);
    rig.key(Key::T, NONE);
    rig.click(rig.in_take_head(0, "S"), NONE);
    rig.move_to(rig.at(8.0, 1, 0.5), NONE);
    rig.look_at("take-1-alone", lanes_rect(&rig, 4.5));
    assert_eq!(pixel(&mut rig, row), wave, "take 1's waveform, as in its lane where it plays");
    // With the lanes hidden it is in the track's colour; switched off, the row shows what
    // plays again.
    rig.key(Key::T, NONE);
    assert_ne!(pixel(&mut rig, row), folded, "take 1's waveform there, not take 2's bare body");
    rig.key(Key::T, NONE);
    rig.click(rig.in_take_head(0, "S"), NONE);
    rig.move_to(rig.at(8.0, 1, 0.5), NONE);
    assert_eq!(pixel(&mut rig, row), plays);
}

#[test]
fn the_settings_window_draws_its_places_and_what_is_in_them_over_the_dimmed_window() {
    let settings = "snap_distance = 12\nmonitoring = \"tape\"\nglow = 1\n";
    let devices = vec![moody_engine::SimSpec::new("Speakers", 2, 2), moody_engine::SimSpec::new("Studio Interface", 8, 8)];
    let mut rig = Rig::with_devices("look-settings", vec![wav("look-settings-one.wav")], devices);
    rig.write_config("look-settings", "settings.toml", settings);
    rig.wait(1.5);
    rig.key(Key::Comma, CMD);
    let show = |rig: &mut Rig, place: &str| {
        let rect = rig.app.settings_layout().unwrap().place_rect(place).unwrap();
        rig.click(rect.center(), NONE);
    };
    show(&mut rig, "Timeline");
    rig.look("section");
    let frame = rig.app.settings_layout().unwrap().frame;
    let drawn = rig.texts_in(frame);
    for text in [
        "Timeline",
        "Snap distance",
        "default: 8",
        "Reset",
        "settings.toml: \"glow\" is not a setting (the palette lists them all under Setting)",
    ] {
        assert!(drawn.contains(&text.to_string()), "{text} is not drawn: {drawn:?}");
    }
    show(&mut rig, "Audio");
    rig.look("audio");
    rig.click(rig.settings_row("audio.output").control.center(), NONE);
    rig.look("audio-list");
    rig.key(Key::Escape, NONE);
    show(&mut rig, "Project");
    rig.look("project");
    rig.text("rate");
    rig.look("search");
    rig.key(Key::Backspace, CMD);
    show(&mut rig, "Keys");
    rig.text("split");
    rig.key(Key::Enter, NONE);
    rig.key(Key::M, NONE);
    rig.look("keys");
    let drawn = rig.texts_in(frame);
    assert!(drawn.iter().any(|text| text.starts_with("M is Mute or unmute items and, in the editor,")), "{drawn:?}");
    rig.key(Key::Escape, NONE);
    rig.key(Key::Backspace, CMD);
    rig.write_config("look-settings", "settings.toml", "theme = \"light\"\nsnap_distance = 12\n");
    show(&mut rig, "Recording");
    rig.look("light");
}

#[test]
fn an_item_with_a_gain_line_draws_it_thin_over_its_waveform_drawn_through_it() {
    let mut rig = Rig::new("look-gain-line");
    let item = rig.tracks()[0].lanes[0].items[0].clone();
    let id = item.id.to_string();
    for (at, db) in [(1.0, 0.0), (1.3, -18.0), (2.3, -18.0), (2.6, 0.0), (3.2, 0.0), (3.25, -150.0)] {
        let at = item.start + at;
        rig.app.session_mut().run("item.add_gain_point", serde_json::json!({"item": id, "at": at, "db": db})).unwrap();
    }
    rig.frame(Vec::new(), NONE);
    rig.look_at("item", rig.item_rect(0, 0));
}

#[test]
fn a_tooltip_waits_for_the_pointer_to_rest_and_goes_when_it_leaves() {
    let mut rig = Rig::new("look-tip-rest");
    let looping = rig.app.layout().bar.looping;
    let tip = |rig: &Rig| rig.texts().into_iter().any(|(_, text)| text == "transport.toggle_loop");
    rig.move_to(looping.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(!tip(&rig), "not before the pointer has rested");
    rig.wait(1.0);
    rig.frame(vec![], NONE);
    assert!(tip(&rig));
    rig.move_to(rig.app.layout().lanes.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(!tip(&rig), "gone once the pointer has left");
}

#[test]
fn the_headers_the_strips_and_the_panels_buttons_name_themselves_in_a_tooltip() {
    let mut rig = Rig::new("look-tips");
    let tip = |rig: &mut Rig, at: eframe::egui::Pos2| {
        rig.move_to(at, NONE);
        rig.wait(1.0);
        rig.frame(vec![], NONE);
        rig.frame(vec![], NONE);
        rig.texts().into_iter().map(|(_, text)| text).collect::<Vec<String>>()
    };
    let says = |texts: &[String], parts: &[&str]| {
        for part in parts {
            assert!(texts.iter().any(|t| t == part), "{part:?} is not in the tooltip: {texts:?}");
        }
    };
    let mute = rig.head(0).buttons[0];
    says(&tip(&mut rig, mute.center()), &["Mute or unmute tracks", "track.toggle_mute"]);
    rig.wait(0.5);
    rig.look_at("header", mute.expand2(vec2(40.0, 10.0)).with_max_y(mute.bottom() + 60.0).with_max_x(mute.right() + 200.0));
    rig.open_mixer();
    let phase = rig.strip(0).buttons.expect("the strip has buttons")[0];
    says(&tip(&mut rig, phase.center()), &["Invert or restore track polarity", "track.toggle_phase"]);
    rig.wait(0.5);
    rig.look_at("strip", phase.expand2(vec2(40.0, 10.0)).with_max_y(phase.bottom() + 60.0).with_max_x(phase.right() + 260.0));
    let close = rig.mixer().close;
    says(&tip(&mut rig, close.center()), &["Close the mixer", "view.toggle_mixer"]);
    let window = rig.mixer().window;
    says(&tip(&mut rig, window.center()), &["Panel in a window of its own", "view.undock_panel"]);
    // Gone once the pointer has left.
    rig.move_to(rig.app.layout().lanes.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(!rig.texts().iter().any(|(_, t)| t == "view.undock_panel"));
}

/// An item's menu with its Transients submenu open beside it, once in each theme.
#[test]
fn an_items_menu_opens_a_submenu_beside_it() {
    for (test, settings) in [("look-submenu", None), ("look-submenu-light", Some("theme = \"light\"\n"))] {
        let paths = vec![wav(&format!("{test}.wav"))];
        let mut rig = Rig::open_with_files(test, paths, None, settings);
        rig.wait(1.0);
        rig.right_click(rig.at(1.0, 0, 0.6), Modifiers::NONE);
        rig.move_to(rig.menu_row("Transients"), Modifiers::NONE);
        rig.wait(0.2);
        let (menu, sub) = (rig.app.context_menu_rect().unwrap(), rig.app.context_submenu_rect().expect("it opened"));
        assert!(rig.texts_in(sub).contains(&"Split items at transients".to_string()));
        rig.look_at("menu", menu.union(sub).expand(12.0));
    }
}

#[test]
fn the_shimmer_and_a_frozen_reverb_draw_what_they_do() {
    let paths = vec![wav("look-reverbs-one.wav")];
    let mut rig = Rig::simulated("look-reverbs", paths);
    for kind in ["shimmer", "reverb", "shimmer"] {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
    }
    let set = |rig: &mut Rig, n: usize, values: &str| {
        let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[n].id.to_string(), "values": values });
        rig.app.session_mut().run("fx.set_params", args).unwrap();
    };
    set(&mut rig, 1, "freeze=1 modulation=30");
    set(&mut rig, 2, "freeze=1 pitch=0 shimmer=70");
    rig.open_mixer();
    for (n, name, wants) in [
        (0, "shimmer", &["+12 st · 45 %", "+12", "+24", "Pitch", "+12 st"][..]),
        (1, "reverb-frozen", &["Frozen", "Modulation", "30 %"][..]),
        (2, "shimmer-down-frozen", &["Frozen", "−12 st · 70 %", "−24"][..]),
    ] {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_gated_reverb_draws_the_length_its_note_gives() {
    let mut rig = Rig::simulated("look-gated", vec![wav("look-gated-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "gated" }));
    let args =
        serde_json::json!({ "fx": rig.tracks()[0].props.fx[0].id.to_string(), "values": "note=6 threshold=-40 length=600" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.3);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("gated", params.rect);
    let texts = rig.texts_in(params.rect);
    // Whether it is open at this frame depends on when the hit fell, so only the length is asserted.
    for want in ["1/8 · 250 ms", "Threshold", "Length", "600 ms"] {
        assert!(texts.iter().any(|t| t.contains(want)), "{want} in {texts:?}");
    }
}

#[test]
fn the_plate_draws_its_decay_and_holds_it_frozen() {
    let mut rig = Rig::simulated("look-plate", vec![wav("look-plate-one.wav")]);
    for _ in 0..2 {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": "plate" }));
    }
    let id = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].id.to_string();
    let args = serde_json::json!({ "fx": id(&rig, 1), "values": "freeze=1" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    for (n, name, wants) in [(0, "plate", &["lows", "Bandwidth", "12.0 kHz"][..]), (1, "plate-frozen", &["Frozen"][..])] {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_reverse_reverb_draws_its_swells_and_their_length() {
    let mut rig = Rig::simulated("look-reverse", vec![wav("look-reverse-one.wav")]);
    for _ in 0..2 {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": "reverse" }));
    }
    let id = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].id.to_string();
    let args = serde_json::json!({ "fx": id(&rig, 1), "values": "note=9 curve=1" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    for (n, name, wants) in
        [(0, "reverse", &["500 ms", "2.0 s", "Swell"][..]), (1, "reverse-even-quarter", &["1/4 · 500 ms", "Even"][..])]
    {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_convolution_draws_its_response_and_how_long_it_plays() {
    let mut rig = Rig::simulated("look-convolution", vec![wav("look-convolution-one.wav")]);
    for _ in 0..2 {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": "convolution" }));
    }
    let id = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].id.to_string();
    let args = serde_json::json!({ "fx": id(&rig, 1), "values": "response=2 length=50" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.5);
    for (n, name, wants) in [
        (0, "convolution", &["Hall", "3.20 s", "Stretch"][..]),
        (1, "convolution-church-half", &["Church", "2.75 s", "5.5 s"][..]),
    ] {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_spring_draws_its_repeats_as_chirps() {
    let mut rig = Rig::simulated("look-spring", vec![wav("look-spring-one.wav")]);
    for _ in 0..2 {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": "spring" }));
    }
    let id = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].id.to_string();
    let args = serde_json::json!({ "fx": id(&rig, 1), "values": "springs=0 tension=100 drip=100" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    for (n, name, wants) in
        [(0, "spring", &["3 springs · ", "Drip", "Tension"][..]), (1, "spring-one-taut", &["1 spring · "][..])]
    {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(name, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in wants {
            assert!(texts.iter().any(|t| t.contains(want)), "{name}: {want} in {texts:?}");
        }
    }
}

#[test]
fn the_cloud_draws_its_grains_as_they_sound() {
    let mut rig = Rig::simulated("look-cloud", vec![wav("look-cloud-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "cloud" }));
    let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[0].id.to_string(), "values": "pitch=4 density=60" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.5);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("cloud", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["120 ms · 60/s", "now", "1.5 s ago", "Density", "Octaves"] {
        assert!(texts.iter().any(|t| t.contains(want)), "{want} in {texts:?}");
    }
}

#[test]
fn the_granular_delay_draws_its_grains_around_each_repeat() {
    let mut rig = Rig::simulated("look-granular-delay", vec![wav("look-granular-delay-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "granular_delay" }));
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.6);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    rig.look_at("granular-delay", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["1/8 D · 60 ms grains", "now", "1.5 s ago", "+12", "Scatter", "±12"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn the_stutter_draws_its_slice_repeated_while_held() {
    let mut rig = Rig::simulated("look-stutter", vec![wav("look-stutter-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "stutter" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.1);
    let params = rig.mixer().params.unwrap();
    assert!(rig.texts_in(params.rect).iter().any(|t| t == "Hold off: passes the sound"));
    rig.look_at("stutter-off", params.rect);
    let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[0].id.to_string(), "values": "hold=1 fall=2 fade=8" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.wait(0.1);
    rig.look_at("stutter", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["Held · 1/16 · 80 %", "½ bar", "Hold", "Gate", "−½ st"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn a_wav_dropped_on_the_convolutions_picture_is_its_response() {
    let mut rig = Rig::simulated("look-convolution-file", vec![wav("look-convolution-file-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "convolution" }));
    let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[0].id.to_string(), "values": "response=5" });
    rig.app.session_mut().run("fx.set_params", args).unwrap();
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("convolution-no-file", params.rect);
    assert!(rig.texts_in(params.rect).iter().any(|t| t == "Drop a WAV file here"), "{:?}", rig.texts_in(params.rect));
    let file = wav("Cathedral.wav");
    rig.drop_file(&file, params.view.unwrap().center());
    assert_eq!(rig.tracks().len(), 1, "the file is not a track");
    assert_eq!(rig.tracks()[0].props.fx[0].file.as_deref(), Some(file.to_string_lossy().as_ref()));
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("convolution-file", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["Cathedral.wav", "4.0 s", "File"] {
        assert!(texts.iter().any(|t| t.contains(want)), "{want} in {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Drop a WAV file here"), "{texts:?}");
    // Undo gives the picture back its hint.
    rig.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(rig.tracks()[0].props.fx[0].file, None);
}

#[test]
fn the_modulation_effects_draw_their_sweeps_and_the_tremolo_its_bar() {
    let mut rig = Rig::simulated("look-modulation", vec![wav("look-modulation-one.wav")]);
    let wants: [(&str, &str, &[&str]); 5] = [
        ("chorus", "", &["2 voices · 0.8 Hz", "18 ms", "Voices"]),
        ("flanger", "", &["+60 % · 0.2 Hz", "Manual"]),
        ("phaser", "stages=3", &["8 stages · 0.5 Hz", "20 kHz", "Centre"]),
        ("vibrato", "depth=100 rise=500", &["±100 cents · 5.5 Hz", "Rise"]),
        ("tremolo", "mode=1", &["1/8 · 70 % · Harmonic", "1 bar"]),
    ];
    rig.open_mixer();
    for (n, (kind, values, want)) in wants.into_iter().enumerate() {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
        if !values.is_empty() {
            let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[n].id.to_string(), "values": values });
            rig.app.session_mut().run("fx.set_params", args).unwrap();
        }
        rig.wait(0.1);
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.1);
        let params = rig.mixer().params.unwrap();
        rig.look_at(kind, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in want {
            assert!(texts.iter().any(|t| t == want), "{kind}: {want} in {texts:?}");
        }
        rig.key(Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn the_drives_draw_their_curve_and_their_tone() {
    let mut rig = Rig::simulated("look-drives", vec![wav("look-drives-one.wav")]);
    let wants: [(&str, &str, &[&str]); 3] = [
        ("overdrive", "", &["Mids up", "tone", "Tight", "300 Hz"]),
        ("distortion", "clip=2", &["Op-amp", "Clip"]),
        ("fuzz", "octave=1 bias=60 gate=-90", &["Octave · bias 60 %", "Off"]),
    ];
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    for (n, (kind, values, want)) in wants.into_iter().enumerate() {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
        if !values.is_empty() {
            let args = serde_json::json!({ "fx": rig.tracks()[0].props.fx[n].id.to_string(), "values": values });
            rig.app.session_mut().run("fx.set_params", args).unwrap();
        }
        rig.wait(0.3);
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.3);
        let params = rig.mixer().params.unwrap();
        rig.look_at(kind, params.rect);
        let texts = rig.texts_in(params.rect);
        for want in want {
            assert!(texts.iter().any(|t| t == want), "{kind}: {want} in {texts:?}");
        }
        rig.key(Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn the_cab_draws_its_two_responses_and_takes_a_wav_dropped_as_response_a() {
    let mut rig = Rig::simulated("look-cab", vec![wav("look-cab-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "cab" }));
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("cab", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["A 2×12 open · B 4×12 closed, 30 %", "Blend", "7.00 kHz", "80.0 Hz"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    let file = wav("Green 4x12.wav");
    rig.drop_file(&file, params.view.unwrap().center());
    assert_eq!(rig.tracks().len(), 1, "the file is not a track");
    let slot = &rig.tracks()[0].props.fx[0];
    assert_eq!(slot.file.as_deref(), Some(file.to_string_lossy().as_ref()));
    let moody_model::FxKind::Builtin { params: values, .. } = &slot.kind else { panic!() };
    assert_eq!(values.get("response_a"), Some(&(moody_dsp::fx::cab::FILE as f64)));
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("cab-file", params.rect);
    let texts = rig.texts_in(params.rect);
    assert!(texts.iter().any(|t| t == "A Green 4x12 · B 4×12 closed, 30 %"), "{texts:?}");
}

#[test]
fn the_amp_draws_its_voice_and_tone_and_takes_a_nam_file_dropped_as_its_capture() {
    let mut rig = Rig::simulated("look-amp", vec![wav("look-amp-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "amp" }));
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("amp", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["Moody Crunch", "Moody's own · click for a .nam capture", "Presence", "Sag"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    // A capture of the simplest kind: an impulse response, as a .nam file.
    let file = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("Plexi crunch.nam");
    let nam = r#"{"version":"0.5.4","architecture":"Linear","config":{"receptive_field":2,"bias":false},"weights":[0.5,0.25],"sample_rate":48000}"#;
    std::fs::write(&file, nam).unwrap();
    rig.drop_file(&file, params.view.unwrap().center());
    assert_eq!(rig.tracks().len(), 1, "the file is not a track");
    let slot = &rig.tracks()[0].props.fx[0];
    assert_eq!(slot.file.as_deref(), Some(file.to_string_lossy().as_ref()));
    let moody_model::FxKind::Builtin { params: values, .. } = &slot.kind else { panic!() };
    assert_eq!(values.get("model"), Some(&(moody_dsp::fx::amp::CAPTURE as f64)));
    rig.wait(0.5);
    let params = rig.mixer().params.unwrap();
    rig.look_at("amp-capture", params.rect);
    let texts = rig.texts_in(params.rect);
    for want in ["Plexi crunch.nam", "neural capture · Linear · 48 kHz", "Capture"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
}

#[test]
fn the_wah_the_octaver_and_the_synth_draw_their_pictures() {
    let mut rig = Rig::simulated("look-guitar-pitch", vec![wav("look-guitar-pitch-one.wav")]);
    for kind in ["wah", "octaver", "synth"] {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
    }
    rig.open_mixer();
    rig.key(Key::Space, Modifiers::NONE);
    // The synth hears what the octaver before it gives it: the sound an octave down.
    let wants: [&[&str]; 3] = [
        &["Pedal · 1.05 kHz", "100 Hz", "6 kHz", "Peak"],
        &["−2 oct", "−1 oct", "dry", "+1 oct", "Analog · one note at a time"],
        &["G3 → G2", "Saw · octave −1", "Cutoff"],
    ];
    for (n, want) in wants.into_iter().enumerate() {
        rig.click(rig.strip(0).fx[n].1.center(), Modifiers::NONE);
        rig.wait(0.5);
        let params = rig.mixer().params.unwrap();
        rig.look_at(["wah", "octaver", "synth"][n], params.rect);
        let texts = rig.texts_in(params.rect);
        for want in want {
            assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
        }
    }
}

#[test]
fn a_pedal_board_shows_the_sound_going_through_its_ports_and_what_its_dynamics_turn_down() {
    let mut rig = Rig::simulated("look-board-flow", vec![wav("look-board-flow-one.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id.to_string();
    let run = |rig: &mut Rig, id: &str, args: serde_json::Value| rig.app.session_mut().run(id, args).unwrap();
    run(
        &mut rig,
        "board.add_node",
        serde_json::json!({ "fx": fx, "kind": "compressor", "x": 80.0, "y": 120.0, "into": "in>out" }),
    );
    run(
        &mut rig,
        "board.add_node",
        serde_json::json!({ "fx": fx, "kind": "overdrive", "x": 320.0, "y": 120.0, "into": "2>out" }),
    );
    run(&mut rig, "board.add_node", serde_json::json!({ "fx": fx, "kind": "chorus", "x": 320.0, "y": 24.0, "into": "" }));
    run(
        &mut rig,
        "fx.set_params",
        serde_json::json!({ "fx": fx, "values": "gate=1 gate_threshold=-30 n2.threshold=-20 n2.ratio=3" }),
    );
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), Modifiers::NONE);
    rig.key(Key::Space, Modifiers::NONE);
    rig.wait(0.6);
    let id: moody_model::FxId = fx.parse().unwrap();
    let canvas = rig.app.fx_window(id).unwrap().params.board.unwrap().canvas;
    rig.look_at("flow", canvas);
    let close = Rect::from_min_size(canvas.min + vec2(0.0, 90.0), vec2(500.0, 110.0));
    rig.look_at("ports", close);
    // In pushed up: its port and what follows go over to the meter's hot and clip colours.
    run(&mut rig, "fx.set_params", serde_json::json!({ "fx": fx, "values": "in_gain=12" }));
    rig.wait(0.6);
    rig.look_at("hot", close);
}

#[test]
fn a_pedal_board_s_window_of_its_own_has_one_bar_as_a_plug_in_s_has() {
    let mut rig = Rig::new("look-board-bar");
    rig.app.set_title_bar(true);
    rig.own_windows();
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), Modifiers::NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), Modifiers::NONE);
    let title = rig.windows().into_iter().find(|w| w.starts_with("Pedal board")).unwrap();
    rig.enter(&title);
    let fx = rig.tracks()[0].props.fx[0].id;
    let window = rig.app.fx_window(fx).unwrap();
    let top = Rect::from_min_size(window.rect.min, vec2(window.rect.width(), 90.0));
    // The name and the track once each, in the bar.
    let said = rig.texts_in(top);
    assert_eq!(said.iter().filter(|t| t.as_str() == "Pedal board").count(), 1, "{said:?}");
    assert_eq!(said.iter().filter(|t| t.starts_with("look-board-bar")).count(), 1, "{said:?}");
    rig.look_at("bar", top);
}
