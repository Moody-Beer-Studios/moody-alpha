//! Playback, recording, the click track, meters, a lost device and input monitoring.

use super::*;

#[test]
fn a_glide_during_playback_moves_the_playhead_and_playback_follows_at_the_end() {
    let mut rig = Rig::new("glide");
    rig.key(Key::Space, NONE);
    let held = |pressed| {
        vec![Event::Key { key: Key::CloseBracket, physical_key: Some(Key::CloseBracket), pressed, repeat: false, modifiers: CMD }]
    };
    rig.frame(held(true), CMD);
    let mut last = rig.app.session().view().cursor;
    for _ in 0..30 {
        rig.frame(vec![], CMD);
        let now = rig.app.session().view().cursor;
        assert!(now > last, "the playhead glides on every frame and is not pulled back to where playback is");
        last = now;
    }
    assert!(last > 1.0, "half a second of gliding covered only {last} s");
    // Letting go sends playback to the playhead, which stays where it was put.
    rig.frame(held(false), NONE);
    rig.frame(vec![], NONE);
    assert!((rig.app.session().view().cursor - last).abs() < 0.1);
    rig.key(Key::Space, NONE);
}

#[test]
fn r_always_has_a_track_to_record_on_and_the_header_picks_its_input() {
    // A new idea starts with an armed track, and `R` takes it. These tests have no audio,
    // so the recording itself is refused, and said to be.
    let mut rig = Rig::open("record-empty", vec![]);
    assert!(a_new_idea(&rig));
    rig.key(Key::R, NONE);
    assert!(a_new_idea(&rig), "no other track");
    // In an empty project `R` makes an armed track.
    rig.app.empty_idea();
    rig.key(Key::R, NONE);
    let state: Vec<(&str, bool)> = rig.tracks().iter().map(|t| (t.props.name.as_str(), t.props.armed)).collect();
    assert_eq!(state, [("Audio 1", true)]);
    assert!(!rig.app.recording());
    assert!(rig.app.message().starts_with("cannot record"), "{}", rig.app.message());
    // With a track armed already, no other is added.
    rig.key(Key::R, NONE);
    assert_eq!(rig.tracks().len(), 1);

    // The input shown left of the four buttons opens a menu: no input, each input, then the
    // stereo pairs. With no device to ask, there are two inputs.
    let label = rig.head(0).input.unwrap().center();
    let input = |rig: &Rig| rig.tracks()[0].props.input.map(|i| (i.first, i.count));
    assert_eq!(input(&rig), None);
    rig.click(label, NONE);
    let rows = rig.app.input_menu();
    assert_eq!(rows.len(), 4);
    rig.click(rows[2].center(), NONE);
    assert_eq!(input(&rig), Some((2, 1)));
    assert!(rig.app.input_menu().is_empty(), "choosing closes the menu");
    rig.click(label, NONE);
    rig.click(rig.app.input_menu()[3].center(), NONE);
    assert_eq!(input(&rig), Some((1, 2)));
    assert_eq!(rig.app.session().undo_title(), Some("Set the input tracks record from"));

    // A press elsewhere, or Escape, closes the menu and does nothing else.
    let cursor = rig.app.session().view().cursor;
    rig.click(label, NONE);
    rig.click(rig.at(3.0, 0, -0.2), NONE);
    assert!(rig.app.input_menu().is_empty());
    assert_eq!(rig.app.session().view().cursor, cursor);
    rig.click(label, NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.input_menu().is_empty());
    assert_eq!(input(&rig), Some((1, 2)));
    assert!(rig.tracks()[0].props.armed);
}

#[test]
fn measuring_latency_needs_audio_and_a_stopped_transport() {
    const SHIFT_CMD: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: true, command: true };
    let mut rig = Rig::new("latency");
    rig.key(Key::L, SHIFT_CMD);
    assert_eq!(rig.app.message(), "cannot measure latency: audio is off");
    rig.key(Key::Space, NONE);
    rig.key(Key::L, SHIFT_CMD);
    assert_eq!(rig.app.message(), "stop the transport before measuring latency");
}

#[test]
fn c_adds_a_click_track_and_then_mutes_it() {
    let mut rig = Rig::new("click");
    rig.key(Key::C, NONE);
    let names: Vec<&str> = rig.tracks().iter().map(|t| t.props.name.as_str()).collect();
    assert_eq!(names, ["Click", "click-one", "click-two"]);
    assert!(rig.tracks()[0].is_click() && !rig.tracks()[0].props.mute);
    assert!(rig.items(0)[0].source().is_none());
    // A few frames draw its ticks: nothing looks for a source it does not have.
    rig.wait(0.05);
    rig.key(Key::C, NONE);
    assert!(rig.tracks()[0].props.mute);
    assert_eq!(rig.tracks().len(), 3);
}

#[test]
fn a_click_track_header_has_no_record_arm_or_input_and_its_place_does_nothing() {
    let mut rig = Rig::new("click-header");
    rig.key(Key::C, NONE);
    let (click, other) = (rig.head(0), rig.head(1));
    assert!(rig.tracks()[0].is_click() && click.two_lines);
    assert!(click.arm.is_none() && click.input.is_none());
    let header = |rig: &Rig, row| rig.row_rect(row).with_max_x(rig.app.layout().lanes.left());
    assert_eq!(rig.texts_in(header(&rig, 0)), ["Click", "M", "S"]);
    assert_eq!(rig.texts_in(header(&rig, 1)), ["click-header-one", "M", "S", "R"]);
    // It has no fx and no path either; what it keeps of line 1 lines up with the other tracks.
    assert!(click.fx.is_none() && click.io.is_none() && click.auto_rows.is_some(), "{click:?}");
    let xs = |r: Option<egui::Rect>| r.map(|r| (r.left(), r.right()));
    for n in 0..2 {
        assert_eq!(xs(Some(click.buttons[n])), xs(Some(other.buttons[n])));
    }
    assert_eq!((xs(click.pan), xs(Some(click.level))), (xs(other.pan), xs(Some(other.level))));
    // The other track armed has its input among its buttons.
    rig.arm(1, 1);
    let other = rig.head(1);

    // A press where R and the input would be arms nothing and opens no menu.
    let y = |r: egui::Rect| click.buttons[0].center().y + r.center().y - other.buttons[0].center().y;
    let (arm, input) = (other.arm.unwrap(), other.input.unwrap());
    rig.click(pos2(arm.center().x, y(arm)), NONE);
    rig.click(pos2(input.center().x, y(input)), NONE);
    assert!(rig.app.input_menu().is_empty());
    assert!(!rig.tracks()[0].props.armed);
    rig.toggle_arm(1);

    // Its mixer strip has no R either, and a press in its place says nothing.
    rig.key(Key::Num1, CMD);
    let (strip, beside) = (rig.strip(0), rig.strip(1));
    let buttons = |s: &moody_ui::StripLayout| s.buttons.unwrap().iter().fold(egui::Rect::NOTHING, |a, b| a.union(*b));
    let has_arm = |rig: &Rig, s: &moody_ui::StripLayout| rig.texts_in(buttons(s)).iter().any(|t| t == "R");
    assert!(!has_arm(&rig, &strip) && has_arm(&rig, &beside), "{:?}", rig.texts_in(buttons(&strip)));
    let message = rig.app.message().to_string();
    rig.click(strip.buttons.unwrap()[3].center(), NONE);
    assert_eq!(rig.app.message(), message);
    assert!(rig.tracks().iter().all(|t| !t.props.armed));
}

#[test]
fn a_click_track_armed_in_its_file_does_not_record() {
    let mut rig = Rig::new("click-armed");
    rig.key(Key::C, NONE);
    // As a project saved before arming a click was refused would have it.
    let mut track = rig.tracks()[0].clone();
    track.props.armed = true;
    let op = moody_model::Op::SetTrack { id: track.id, props: track.props };
    rig.app.session_mut().edit("Arm the click", |t| t.apply(op)).unwrap();
    rig.frame(vec![], NONE);
    // `R` finds no track to record on, so it makes one, as in an empty project.
    rig.key(Key::R, NONE);
    let names: Vec<&str> = rig.tracks().iter().filter(|t| t.props.armed).map(|t| t.props.name.as_str()).collect();
    assert_eq!(names, ["Click", "Audio 4"]);
}

#[test]
fn l_loops_the_range_else_the_whole_song() {
    let mut rig = Rig::new("loop");
    // No range: the song, from its start to where its last item ends.
    let end = rig.app.session().project().end();
    rig.key(Key::L, NONE);
    assert!(rig.app.looping());
    assert_eq!(rig.app.loop_span(), Some((0.0, end)));
    rig.key(Key::L, NONE);
    assert!(!rig.app.looping());
    // A range is looped instead, and the song again once it is cleared.
    rig.drag(rig.at(1.0, 0, 0.6), rig.at(2.0, 0, 0.6), PEN);
    rig.key(Key::L, NONE);
    assert!(near(rig.app.loop_span(), Some((1.0, 2.0))), "{:?}", rig.app.loop_span());
    rig.key(Key::L, NONE);
    assert!(!rig.app.looping());
    rig.key(Key::L, NONE);
    rig.click(rig.at(3.0, 0, 0.6), PEN);
    rig.wait(0.05);
    assert!(rig.app.looping());
    assert_eq!(rig.app.loop_span(), Some((0.0, end)));
}

#[test]
fn l_says_there_is_nothing_to_loop_in_an_empty_song() {
    let mut rig = Rig::open("loop-empty", vec![]);
    rig.key(Key::L, NONE);
    assert!(!rig.app.looping());
    assert_eq!(rig.app.message(), "nothing to loop");
}

#[test]
fn r_punches_in_at_the_playhead_or_the_range_with_the_pre_roll_before_it() {
    let test = "punch-plan";
    let mut rig = Rig::open_with_files(test, vec![wav("punch-plan.wav")], None, Some("pre_roll_bars = 1\n"));
    assert_eq!(rig.app.setting("post_roll").as_deref(), Some("0.5"));
    let plan = |rig: &Rig| {
        let p = rig.app.record_plan();
        (p.start, p.from, p.to)
    };
    let eq = |a: (f64, f64, Option<f64>), b: (f64, f64, Option<f64>)| {
        let to = match (a.2, b.2) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-3,
            (x, y) => x == y,
        };
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3 && to
    };
    // 120 bpm in 4/4: a bar is 2 s. At the start there is nothing to run in from.
    assert!(eq(plan(&rig), (0.0, 0.0, None)));
    rig.stand_at(6.0);
    assert!(eq(plan(&rig), (4.0, 6.0, None)), "{:?}", plan(&rig));
    // With a range the take is the range, and the pre-roll comes before its start.
    rig.drag(rig.at(8.0, 0, 0.6), rig.at(12.0, 0, 0.6), PEN);
    assert!(eq(plan(&rig), (6.0, 8.0, Some(12.0))), "{:?}", plan(&rig));
    // Pre-roll off.
    rig.write_config(test, "settings.toml", "pre_roll_bars = 0\n");
    assert!(eq(plan(&rig), (8.0, 8.0, Some(12.0))), "{:?}", plan(&rig));
    // Recording needs audio, which these tests do not have; asking is refused, politely.
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording() && !rig.app.pre_rolling());
    assert!(rig.app.message().starts_with("cannot record"), "{}", rig.app.message());
}

#[test]
fn space_stops_and_puts_the_playhead_back_where_playback_started_and_enter_stops_in_place() {
    let mut rig = Rig::simulated("stop-return", vec![wav("stop-return.wav")]);
    assert_eq!(rig.app.shortcut("transport.stop_and_return").as_deref().map(str::is_empty), Some(false));
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing());
    run(&mut rig, 1.0);
    assert!(rig.cursor() > 1.2, "{}", rig.cursor());
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing());
    assert_eq!(rig.cursor(), 1.0);
    // Enter stops the other way: where the playhead is.
    rig.key(Key::Space, NONE);
    run(&mut rig, 0.5);
    let played = rig.cursor();
    rig.key(Key::Enter, NONE);
    assert!(!rig.app.playing());
    assert!((rig.cursor() - played).abs() < 0.06, "{}", rig.cursor());
    // Stopped, Enter does nothing: the playhead stays where it was put.
    rig.playhead_to(2.0);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.cursor(), 2.0);
    // Starting again remembers the new place.
    rig.playhead_to(0.5);
    rig.key(Key::Space, NONE);
    run(&mut rig, 0.5);
    rig.key(Key::Space, NONE);
    assert_eq!(rig.cursor(), 0.5);
}

#[test]
fn a_click_in_the_ruler_while_playing_is_where_space_stops_and_returns_to() {
    let mut rig = Rig::simulated("stop-return-to-click", vec![wav("stop-return-to-click.wav")]);
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    let clicked = jump_while_playing(&mut rig, 3.0);
    assert!(rig.app.playing(), "the click plays on from where it was put");
    run(&mut rig, 0.5);
    assert!(rig.cursor() > clicked + 0.3, "{}", rig.cursor());
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing());
    assert_eq!(rig.cursor(), clicked);
    // Enter still stops where the playhead is.
    rig.key(Key::Space, NONE);
    jump_while_playing(&mut rig, 2.0);
    run(&mut rig, 0.5);
    let played = rig.cursor();
    rig.key(Key::Enter, NONE);
    assert!((rig.cursor() - played).abs() < 0.06, "{}", rig.cursor());
}

#[test]
fn with_the_setting_off_space_stops_in_place_and_enter_returns() {
    let test = "stop-stays";
    let settings = Some("stop_returns = \"off\"\n");
    let mut rig = Rig::open_on(test, vec![wav(&format!("{test}.wav"))], None, settings, Some(moody_engine::Drive::Stepped));
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    run(&mut rig, 0.5);
    let played = rig.cursor();
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing() && (rig.cursor() - played).abs() < 0.06, "{}", rig.cursor());
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    let clicked = jump_while_playing(&mut rig, 3.0);
    run(&mut rig, 0.5);
    rig.key(Key::Enter, NONE);
    assert!(!rig.app.playing());
    assert_eq!(rig.cursor(), clicked, "Enter returns to the place clicked while playing");
}

/// Clicks the playhead to `secs` in the ruler while playing, and gives the stepped device
/// a moment to take the jump: until then the playhead shows where the device was.
fn jump_while_playing(rig: &mut Rig, secs: f64) -> f64 {
    rig.click(rig.on_ruler(secs, 0.15), CMD);
    rig.wait(0.05);
    assert!((rig.cursor() - secs - 0.05).abs() < 0.02, "{}", rig.cursor());
    secs
}

#[test]
fn a_playhead_leaving_the_view_to_the_left_pages_back_to_the_right_edge() {
    let mut rig = Rig::new("page-back");
    // Content far to the right, so that the view may go there.
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    rig.app.session_mut().run("item.move_by", serde_json::json!({ "seconds": 100.0 })).unwrap();
    // Right a bar at a time, to just after the view has paged twice: where the pages fall
    // depends on how wide the lanes are.
    let mut pages = 0;
    while pages < 2 {
        let before = rig.app.layout().scroll_t;
        rig.key(Key::CloseBracket, NONE);
        pages += (rig.app.layout().scroll_t != before) as usize;
        assert!(rig.app.session().view().cursor < 90.0, "the view never paged");
    }
    let (view, share) = (rig.app.layout().lanes.width() / rig.app.layout().pps as f32, |rig: &Rig| {
        let l = rig.app.layout();
        (rig.app.session().view().cursor - l.scroll_t) * l.pps / l.lanes.width() as f64
    });
    assert!(share(&rig) < 0.1, "going right the playhead comes in near the left edge, at {}", share(&rig));
    let scroll = rig.app.layout().scroll_t;
    assert!(scroll > view as f64);
    // Back a bar at a time: nothing moves until the playhead is off the left edge.
    loop {
        rig.key(Key::OpenBracket, NONE);
        if rig.app.session().view().cursor < scroll {
            break;
        }
        assert_eq!(rig.app.layout().scroll_t, scroll);
    }
    assert!((share(&rig) - 0.95).abs() < 0.01, "going left it comes in near the right edge, at {}", share(&rig));
    assert_eq!(rig.app.session().undo_title(), Some("Move items"), "paging is no edit");
    // Never before time zero: back at the start the view is at the start.
    for _ in 0..40 {
        rig.key(Key::OpenBracket, NONE);
    }
    assert_eq!((rig.app.session().view().cursor, rig.app.layout().scroll_t), (0.0, 0.0));
}

#[test]
fn a_stop_that_goes_back_out_of_sight_shows_the_playhead_near_the_left_edge() {
    let mut rig = Rig::simulated("stop-back-left", vec![wav("stop-back-left.wav")]);
    let share = |rig: &Rig| {
        let l = rig.app.layout();
        (rig.app.session().view().cursor - l.scroll_t) * l.pps / l.lanes.width() as f64
    };
    let l = rig.app.layout();
    let from = l.scroll_t + 0.5 * l.lanes.width() as f64 / l.pps;
    rig.playhead_to(from);
    rig.key(Key::Space, NONE);
    while rig.app.layout().scroll_t <= from {
        rig.wait(0.2);
    }
    rig.key(Key::Space, NONE);
    rig.frame(vec![], NONE);
    assert!((rig.app.session().view().cursor - from).abs() < 1e-6);
    assert!(share(&rig) > 0.0 && share(&rig) < 0.1, "near the left edge, at {}", share(&rig));
}

#[test]
fn previous_section_while_playing_steps_back_past_the_section_it_is_in() {
    let mut rig = Rig::simulated("section-back-playing", vec![wav("section-back-playing.wav")]);
    for (name, bar) in [("A", 1), ("B", 3), ("C", 5)] {
        rig.app.session_mut().run("section.add", serde_json::json!({ "name": name, "at_bar": bar, "bars": 2 })).unwrap();
    }
    let (a, b, c) = (section_start(&rig, 0), section_start(&rig, 1), section_start(&rig, 2));
    // Each step a second after the last, well past the grace: the playhead has moved on.
    let step = |rig: &mut Rig| {
        rig.wait(1.0);
        rig.key(Key::OpenBracket, ALT);
        rig.wait(0.02);
        rig.cursor() - 0.02
    };
    rig.playhead_to(c);
    rig.key(Key::Space, NONE);
    let at = step(&mut rig);
    assert!((at - c).abs() < 0.01, "first to the start of the section it is in: {at}");
    // Within the grace a step back counts the playhead as still on that start.
    rig.key(Key::OpenBracket, ALT);
    rig.wait(0.02);
    assert!((rig.cursor() - 0.02 - b).abs() < 0.01, "then on to the one before: {}", rig.cursor());
    rig.key(Key::OpenBracket, ALT);
    rig.wait(0.02);
    assert!((rig.cursor() - 0.02 - a).abs() < 0.01, "and the one before that: {}", rig.cursor());
}

fn section_start(rig: &Rig, n: usize) -> f64 {
    let mut starts: Vec<f64> = rig.app.session().project().props.sections.iter().map(|s| s.start).collect();
    starts.sort_by(f64::total_cmp);
    starts[n]
}

#[test]
fn a_playing_track_shows_its_output_level_and_a_muted_one_none() {
    let paths = vec![flat("meter-loud.wav", 0.25), flat("meter-muted.wav", 0.5)];
    let mut rig = Rig::simulated("meter-play", paths);
    rig.on_track(1, "track.toggle_mute", serde_json::json!({}));
    rig.select_no_tracks();
    assert!(!rig.meter(0).lit(), "nothing is shown before anything plays");
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    let loud = rig.meter(0);
    assert!(!loud.input && loud.channels == 2, "{loud:?}");
    assert!(loud.db.iter().all(|db| within(*db, -12.0, 1.0)), "{loud:?}");
    assert!(within(loud.hold[0], -12.0, 1.0), "{loud:?}");
    assert!(!rig.meter(1).lit(), "{:?}", rig.meter(1));
    assert!(rig.app.meters_lit());

    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert!(rig.meter(0).db[0] > -20.0, "the bar falls, it does not drop: {:?}", rig.meter(0));
    // Frames come a few at a time in a second, as in the window.
    for _ in 0..8 {
        rig.wait(0.25);
    }
    assert!(rig.meter(0).db[0] < -45.0, "{:?}", rig.meter(0));
    for _ in 0..8 {
        rig.wait(0.25);
    }
    assert!(!rig.meter(0).lit(), "{:?}", rig.meter(0));
    assert!(!rig.app.meters_lit(), "a quiet window has nothing to redraw for");
}

#[test]
fn an_armed_track_shows_the_level_of_its_input_channel() {
    let mut rig = Rig::simulated("meter-input", vec![flat("meter-input.wav", 0.1), flat("meter-input2.wav", 0.1)]);
    rig.arm(0, 1);
    rig.arm(1, 2);
    // Input is open while a track is armed; the plucks come every half second.
    for _ in 0..4 {
        rig.wait(0.25);
    }
    let (one, two) = (rig.meter(0), rig.meter(1));
    assert!(one.input && two.input && one.channels == 1, "{one:?} {two:?}");
    assert!(within(one.hold[0], -6.0, 1.0), "{one:?}");
    assert!(within(two.hold[0], -18.0, 1.0), "{two:?}");
}

#[test]
fn a_sample_at_full_scale_lights_the_clip_mark_for_two_seconds() {
    let mut rig = Rig::simulated("meter-clip", vec![flat("meter-clip.wav", 1.0)]);
    assert!(!rig.meter(0).clip);
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    assert!(rig.meter(0).clip, "{:?}", rig.meter(0));
    rig.key(Key::Space, NONE);
    // The stop fades out over 10 ms, which the meter reads at its next frame.
    rig.wait(0.05);
    rig.wait(0.95);
    assert!(rig.meter(0).clip, "still lit a second on");
    rig.wait(1.5);
    assert!(!rig.meter(0).clip, "gone after two seconds");
}

#[test]
fn the_waveform_of_a_recording_grows_and_gives_way_to_the_item() {
    let drive = Some(moody_engine::Drive::Stepped);
    let paths = vec![flat("meter-rec.wav", 0.1)];
    let mut rig = Rig::open_on("meter-record", paths, None, Some("pre_roll_bars = 0\npost_roll = 0\n"), drive);
    rig.arm(0, 1);
    let track = rig.tracks()[0].id;
    rig.app.session_mut().view_mut().cursor = 2.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    assert!(rig.app.recording());
    rig.wait(1.0);
    let first = rig.app.live_bins(track);
    assert!((900..=1100).contains(&first), "{first} bins after a second");
    rig.wait(1.0);
    let second = rig.app.live_bins(track);
    assert!(second > first + 900, "{first} then {second}");
    let (from, until) = rig.app.recording_span(track).expect("the recording area");
    assert!(from >= 2.0 - 1e-6 && until > from + 1.5, "{from} {until}");
    assert!(rig.app.live_start(track).is_some_and(|start| (start - 2.0).abs() < 0.05), "{:?}", rig.app.live_start(track));

    rig.key(Key::R, NONE);
    rig.wait(4.0);
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while rig.app.loading() > 0 && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.frame(vec![], NONE);
    }
    rig.frame(vec![], NONE);
    assert!(!rig.app.recording());
    assert!(rig.items(0).len() >= 2, "the recording is an item: {:?}", rig.items(0));
    assert_eq!(rig.app.live_bins(track), 0, "the live bins are gone");
}

#[test]
fn a_recording_shows_its_waveform_when_the_input_is_on_another_clock_than_the_output() {
    // As ALSA's streams are: each counts from its own start, so the engine cannot place
    // what was heard by what was playing.
    let devices = vec![moody_engine::SimSpec::new("Built-in", 2, 2).input_clock_behind(5.0)];
    let (paths, settings, drive) =
        (vec![flat("other-clock.wav", 0.1)], Some("post_roll = 0\n"), Some(moody_engine::Drive::Stepped));
    let mut rig = Rig::open_full("record-other-clock", paths, None, settings, drive, Some(devices));
    rig.arm(0, 1);
    let track = rig.tracks()[0].id;
    rig.key(Key::R, NONE);
    assert!(rig.app.recording());
    rig.wait(1.0);
    assert!(rig.app.live_bins(track) > 900, "{} bins after a second", rig.app.live_bins(track));
    // Where the take will go: where the transport started.
    assert_eq!(rig.app.live_start(track), Some(0.0));
    rig.key(Key::R, NONE);
    rig.settle();
    assert!(!rig.app.recording());
    let recorded = rig.items(0).into_iter().find(|i| i.start.abs() < 1e-9 && (i.len - 1.0).abs() < 0.05);
    assert!(recorded.is_some(), "the take lies from 0: {:?}", rig.items(0));
}

/// Steps the device `secs` on, a frame of the window every tenth of a second.
fn run(rig: &mut Rig, secs: f64) {
    for _ in 0..(secs * 10.0).round() as usize {
        rig.wait(0.1);
    }
}

#[test]
fn recording_round_a_loop_makes_a_take_of_every_pass_and_the_last_whole_one_plays() {
    let drive = Some(moody_engine::Drive::Stepped);
    let paths = vec![flat("loop-rec.wav", 0.1)];
    let mut rig = Rig::open_on("loop-record", paths, None, Some("pre_roll_bars = 1\npost_roll = 0\n"), drive);
    rig.arm(0, 1);
    let track = rig.tracks()[0].id;
    rig.app.session_mut().view_mut().range = Some((2.0, 3.0));
    rig.frame(vec![], NONE);
    rig.key(Key::L, NONE);
    assert!(rig.app.looping());
    rig.key(Key::R, NONE);
    assert!(rig.app.recording() && rig.app.pre_rolling(), "a bar of pre-roll before the first pass");
    assert!(rig.cursor() < 0.1, "from two seconds before the loop: {}", rig.cursor());
    // The pre-roll and half the first pass.
    run(&mut rig, 2.5);
    assert!(rig.app.recording_span(track).is_some_and(|(from, until)| from == 2.0 && (until - 2.5).abs() < 0.02));
    // Round twice, and 0.4 s into the third pass: no pre-roll again, and no punch-out.
    run(&mut rig, 1.9);
    assert!(rig.app.recording() && rig.app.looping());
    assert!((rig.cursor() - 2.4).abs() < 0.02, "{}", rig.cursor());
    let (from, until) = rig.app.recording_span(track).unwrap();
    assert!(from == 2.0 && (until - 2.4).abs() < 0.02, "the pass being played: {from} {until}");
    // The waveform so far is that of this pass: its file's first frame lies two passes back.
    let start = rig.app.live_start(track).unwrap();
    assert!((start - (0.0 - 2.0)).abs() < 0.05, "{start}");
    rig.key(Key::L, NONE);
    assert!(rig.app.looping(), "the loop stays as it is while recording");

    rig.key(Key::R, NONE);
    rig.settle();
    assert!(!rig.app.recording() && !rig.app.playing());
    assert_eq!(rig.undo_title().as_deref(), Some("Record"));
    // What was there (three seconds) is cut at the loop's start and muted from there; a
    // lane a pass under it, the second pass playing, the stopped one kept. Each is
    // (start, end, plays).
    let near = |a: f64, b: f64| (a - b).abs() < 0.02;
    let shape = rig.shape(0);
    assert_eq!(shape.len(), 4, "{shape:?}");
    assert_eq!(shape[0].iter().map(|p| p.2).collect::<Vec<_>>(), [true, false], "{shape:?}");
    for (lane, (end, plays)) in shape[1..].iter().zip([(3.0, false), (3.0, true), (2.4, false)]) {
        assert_eq!(lane.len(), 1, "{shape:?}");
        assert!(lane[0].0 == 2.0 && near(lane[0].1, end) && lane[0].2 == plays, "{shape:?}");
    }
    assert_eq!(rig.heard(0).iter().map(|p| p.2).collect::<Vec<_>>(), [0, 2]);
    // One file: each pass a loop's length further into it, to the frame.
    let items: Vec<Item> = rig.tracks()[0].lanes[1..].iter().map(|l| l.items[0].clone()).collect();
    let frame = |i: &Item| (i.offset().unwrap() * 48_000.0).round() as i64;
    assert!(items.iter().all(|i| i.source() == items[0].source()));
    assert_eq!((frame(&items[1]) - frame(&items[0]), frame(&items[2]) - frame(&items[1])), (48_000, 48_000));
    assert!(rig.app.session().view().takes_shown.contains(&track), "the lanes show");
    for name in ["Take 2", "Take 3", "Take 4"] {
        assert!(rig.shows(name), "{name}");
    }
    // One undo step for the whole recording.
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
    assert_eq!(rig.items(0).len(), 1);
}

#[test]
fn meters_leave_a_quiet_window_to_sleep() {
    let mut rig = Rig::simulated("meter-quiet", vec![flat("meter-quiet.wav", 0.25)]);
    for _ in 0..4 {
        rig.wait(0.25);
    }
    assert!(!rig.app.meters_lit());
    assert!(!rig.meter(0).lit());
}

#[test]
fn unplugging_the_device_while_playing_pauses_where_the_audio_stopped_and_waits_for_it() {
    let mut rig = Rig::simulated("lost-play", vec![flat("lost-play.wav", 0.25)]);
    assert!(!rig.shows(WAITING));
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    rig.app.run_menu("sim.unplug");
    rig.wait(0.1);
    assert!(!rig.app.playing(), "the transport is paused");
    assert_eq!(rig.cursor(), 1.0, "the playhead stops where the audio did");
    assert!(rig.app.message().starts_with("the audio output went away; paused at"), "{}", rig.app.message());
    for _ in 0..8 {
        rig.wait(0.25);
    }
    assert!(rig.shows(WAITING), "{:?}", rig.texts());
    assert_eq!(rig.cursor(), 1.0);
    // The project stays open and editable.
    rig.on_track(0, "track.rename", serde_json::json!({ "name": "still here" }));
    assert_eq!(rig.track_names()[0], "still here");
    assert!(rig.meter(0).db[0] < -45.0, "the meters fall, as when stopped: {:?}", rig.meter(0));
    // Space does not start what cannot be heard.
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing());
    assert_eq!(rig.app.message(), WAITING);

    rig.app.run_menu("sim.plug");
    rig.wait(0.1);
    // The input too, which the selected track, armed, had open: it is said last.
    assert!(rig.app.message().starts_with("input: Simulated"), "{}", rig.app.message());
    rig.wait(0.5);
    assert!(!rig.shows(WAITING));
    assert!(!rig.app.playing(), "a device that is back does not start playing by itself");
    assert_eq!(rig.cursor(), 1.0);
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing());
    rig.wait(0.5);
    assert!((rig.cursor() - 1.5).abs() < 0.06, "it plays on from there: {}", rig.cursor());
}

#[test]
fn unplugging_the_device_while_recording_keeps_the_take_where_it_was_played() {
    let drive = Some(moody_engine::Drive::Stepped);
    let paths = vec![flat("lost-rec.wav", 0.1)];
    let mut rig = Rig::open_on("lost-record", paths, None, Some("pre_roll_bars = 0\npost_roll = 0\n"), drive);
    rig.arm(0, 1);
    let track = rig.tracks()[0].id;
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    assert!(rig.app.live_bins(track) > 900);
    rig.app.run_menu("sim.unplug");
    rig.wait(0.1);
    assert!(!rig.app.recording() && !rig.app.playing());
    assert!(rig.app.message().contains("the recording so far was kept"), "{}", rig.app.message());
    assert_eq!(rig.cursor(), 6.0);
    settle(&mut rig);
    let items = rig.items(0);
    assert_eq!(items.len(), 2, "{items:?}");
    let take = &items[1];
    assert!((take.start - 5.0).abs() < 1e-6, "{take:?}");
    // What came in, up to the input latency short of where the audio stopped.
    assert!(take.len > 0.98 && take.len <= 1.0, "{take:?}");
    assert_eq!(rig.app.live_bins(track), 0, "no live waveform is left behind");
    assert!(rig.tracks()[0].props.armed, "the track stays armed");
    assert!(rig.shows(WAITING) && rig.shows(NO_INPUT), "{:?}", rig.texts());

    rig.app.run_menu("sim.plug");
    rig.wait(0.1);
    rig.wait(0.1);
    assert!(!rig.shows(WAITING) && !rig.shows(NO_INPUT), "{:?}", rig.texts());
    assert!(!rig.app.playing() && !rig.app.recording());
}

#[test]
fn losing_the_input_while_recording_keeps_the_take_and_pauses_playback() {
    let drive = Some(moody_engine::Drive::Stepped);
    let paths = vec![flat("lost-input-rec.wav", 0.1)];
    let mut rig = Rig::open_on("lost-input-record", paths, None, Some("pre_roll_bars = 0\npost_roll = 0\n"), drive);
    rig.arm(0, 1);
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(0.5);
    rig.app.run_menu("sim.unplug_input");
    rig.wait(0.1);
    assert!(!rig.app.recording() && !rig.app.playing(), "the performer has lost their input: everything stops");
    assert!(rig.app.message().starts_with("the audio input went away; the recording so far was kept"), "{}", rig.app.message());
    settle(&mut rig);
    assert_eq!(rig.items(0).len(), 2);
    assert!(rig.shows(NO_INPUT) && !rig.shows(WAITING));
}

#[test]
fn a_lost_input_leaves_armed_tracks_armed_and_is_opened_again_once_it_is_back() {
    let mut rig = Rig::simulated("lost-input", vec![flat("lost-input.wav", 0.1)]);
    rig.arm(0, 1);
    for _ in 0..4 {
        rig.wait(0.25);
    }
    assert!(within(rig.meter(0).hold[0], -6.0, 1.0), "{:?}", rig.meter(0));
    rig.app.run_menu("sim.unplug_input");
    rig.wait(0.1);
    assert_eq!(rig.app.message(), "the audio input went away");
    for _ in 0..12 {
        rig.wait(0.25);
    }
    assert!(rig.tracks()[0].props.armed);
    assert!(rig.shows(NO_INPUT) && !rig.shows(WAITING), "{:?}", rig.texts());
    assert!(rig.meter(0).db[0] <= -59.0, "the meter falls to nothing: {:?}", rig.meter(0));

    rig.app.run_menu("sim.plug");
    rig.wait(0.1);
    assert!(rig.app.message().starts_with("input: Simulated"), "{}", rig.app.message());
    for _ in 0..4 {
        rig.wait(0.25);
    }
    assert!(!rig.shows(NO_INPUT));
    assert!(within(rig.meter(0).hold[0], -6.0, 1.0), "{:?}", rig.meter(0));
}

#[test]
fn the_simulated_device_has_commands_to_unplug_it_only_when_it_is_simulated() {
    let mut rig = Rig::simulated("sim-commands", vec![flat("sim-commands.wav", 0.1)]);
    let menus = rig.app.menus();
    let transport = menus.iter().find(|m| m.title == "Transport").unwrap();
    let ids: Vec<&str> = transport
        .lines()
        .into_iter()
        .filter_map(|i| match i {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(ids.ends_with(&["sim.unplug", "sim.unplug_input", "sim.plug"]), "{ids:?}");
    assert!(menus.iter().all(|m| m.title != "More"));
    rig.key(Key::K, CMD);
    assert!(rig.app.palette().unwrap().contains(&"sim.unplug"));
    rig.key(Key::Escape, NONE);

    let plain = Rig::new("sim-commands-plain");
    let everything: Vec<String> = plain.app.menus().iter().flat_map(|m| &m.items).map(|i| format!("{i:?}")).collect();
    assert!(everything.iter().all(|i| !i.contains("sim.")));
}

#[test]
fn an_armed_track_hears_its_input_only_with_its_monitor_on_and_tape_style_by_default() {
    // A file from when monitoring was off, tape or always for all armed tracks.
    let mut rig = monitored("monitor-off", "monitoring = \"off\"\n");
    assert_eq!(rig.app.setting("monitoring").as_deref(), Some("tape"), "off reads as tape");
    assert!(within(loudest(&rig.listen(1.0)), 0.5, 0.02), "armed and monitoring: stopped, the input");
    monitor(&mut rig, 0);
    rig.wait(0.1);
    assert_eq!(loudest(&rig.listen(1.0)), 0.0, "armed alone, nothing is heard");
    rig.key(Key::Space, NONE);
    assert!(within(loudest(&rig.listen(1.0)), 0.1, 0.001), "only the item");
    rig.key(Key::Space, NONE);

    // Disarmed by hand the monitor goes too: armed again, the track is silent.
    monitor(&mut rig, 0);
    rig.toggle_arm(0);
    rig.toggle_arm(0);
    rig.wait(0.1);
    assert!(!rig.tracks()[0].props.monitor);
    assert_eq!(loudest(&rig.listen(1.0)), 0.0);
    let mut fresh = monitored("monitor-default", "");
    assert_eq!(fresh.app.setting("monitoring").as_deref(), Some("tape"));
    assert!(within(loudest(&fresh.listen(1.0)), 0.5, 0.02));
}

#[test]
fn always_monitoring_hears_an_armed_track_stopped_and_playing() {
    let mut rig = monitored("monitor-always", "monitoring = \"always\"\n");
    assert!(within(loudest(&rig.listen(1.0)), 0.5, 0.02));
    rig.key(Key::Space, NONE);
    assert!(loudest(&rig.listen(1.0)) > 0.55, "the input and the item");
    rig.toggle_arm(0);
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert_eq!(loudest(&rig.listen(1.0)), 0.0, "a track that is not armed hears nothing");
}

#[test]
fn tape_monitoring_hears_the_input_stopped_and_punched_in_and_the_track_otherwise() {
    let mut rig = monitored("monitor-tape", "monitoring = \"tape\"\npre_roll_bars = 1\npost_roll = 0\n");
    assert!(within(loudest(&rig.listen(1.0)), 0.5, 0.02), "stopped, the input");
    rig.key(Key::Space, NONE);
    assert!(within(loudest(&rig.listen(1.0)), 0.1, 0.001), "playing, only the item");
    rig.key(Key::Space, NONE);

    // From 2 s, with a bar of pre-roll from 0 s.
    rig.app.session_mut().view_mut().cursor = 2.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    assert!(rig.app.pre_rolling());
    let pre = rig.listen(2.0);
    assert!(within(loudest(&pre), 0.1, 0.001), "the pre-roll hears the item, not the input");
    let punched = rig.listen(0.9);
    assert!(within(loudest(&punched), 0.5, 0.02), "punched in, the input");
    let silent = punched.iter().filter(|s| **s == 0.0).count();
    assert!(silent > 48_000 / 10, "the item under the recording is silent: {silent} silent samples");
    rig.key(Key::R, NONE);
    settle(&mut rig);
    assert!(!rig.app.recording());
    rig.wait(0.1);
    assert!(within(loudest(&rig.listen(1.0)), 0.5, 0.02), "stopped again, the input");
}

#[test]
fn the_monitoring_setting_takes_only_its_two_modes() {
    let rig = Rig::open_with_files("monitor-setting", vec![wav("monitor-setting.wav")], None, Some("monitoring = \"loud\"\n"));
    assert_eq!(rig.app.settings_problems(), ["monitoring: it must be one of tape, always; tape is used"]);
}

/// The start is counted to the first frame shown after the project and the audio output
/// were opened, not to the first frame's beginning: the window once said 2 ms for a start
/// that stayed blank far longer. It is told in the settings window's Audio.
#[test]
fn the_start_is_measured_to_the_first_frame_shown_after_opening() {
    let mut rig = Rig::new("startup-steps");
    let steps: Vec<&str> = rig.app.startup().iter().map(|s| s.0).collect();
    assert_eq!(steps, ["window", "settings", "first frame", "project", "audio", "built", "shown"]);
    let times: Vec<f32> = rig.app.startup().iter().map(|s| s.1).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
    let shown = format!("start {:.0} ms", times[6]);
    assert!(!rig.texts().iter().any(|t| t.1.contains("start ")), "the status line does not say it");
    rig.app.run_menu("audio.panel");
    rig.frame(vec![], NONE);
    let told = rig.settings_row("audio.now.window").value;
    assert!(told.ends_with(&shown), "the settings window says {shown}: {told}");
}

#[test]
fn taps_on_the_tempo_in_the_top_bar_set_it_as_one_undo_step() {
    let mut rig = Rig::new("tap-tempo");
    let bpm = |rig: &Rig| rig.app.session().project().props.tempo.bpm_at(0.0);
    let at = |rig: &Rig| rig.app.layout().bar.tempo.center();
    assert_eq!(bpm(&rig), 120.0);
    let before = rig.app.session().undo_title().map(str::to_string);
    // One tap says nothing yet; from the second on the pace is taken, in whole beats a
    // minute, from the presses (a click in the rig takes a little time of its own).
    let first = rig.time;
    rig.click(at(&rig), NONE);
    assert_eq!(bpm(&rig), 120.0);
    let mut last = first;
    for _ in 0..4 {
        rig.wait(0.4);
        last = rig.time;
        rig.click(at(&rig), NONE);
    }
    let tapped = (60.0 * 4.0 / (last - first)).round();
    assert!(tapped > 120.0 && tapped <= 150.0, "{tapped}");
    assert_eq!(bpm(&rig), tapped);
    assert!(rig.texts_in(rig.app.layout().bar.tempo).contains(&format!("{tapped:.0}")), "the bar says the tempo");
    rig.key(Key::Z, CMD);
    assert_eq!(bpm(&rig), 120.0);
    assert_eq!(rig.app.session().undo_title().map(str::to_string), before, "a run of taps is one step");
    // After a pause a tap starts a new run: it does not count from the old one.
    rig.wait(3.0);
    rig.click(at(&rig), NONE);
    assert_eq!(bpm(&rig), 120.0);
    rig.wait(0.3);
    rig.palette("Tap tempo", &[]);
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    assert!(bpm(&rig) != tapped && bpm(&rig) != 120.0, "{}", bpm(&rig));
}

#[test]
fn taps_on_the_field_of_a_tempo_point_set_that_point_and_the_field_says_so() {
    let mut rig = Rig::new("tap-tempo-point");
    // A second point at bar 3; the playhead stays at the start, in the first one's stretch.
    rig.double_click(rig.in_tempo(5.0 * 60.0));
    assert_eq!(rig.tempo().points().len(), 2);
    rig.wait(1.0);
    let point = rig
        .texts()
        .into_iter()
        .filter(|(r, text)| text == "120" && rig.app.layout().tempo.contains_rect(*r))
        .map(|(r, _)| r.center())
        .max_by(|a, b| a.x.total_cmp(&b.x));
    let point = point.unwrap();
    rig.double_click(point);
    assert_eq!(rig.app.lane_text(), Some("120"));
    rig.wait(1.0);
    for _ in 0..4 {
        rig.click(point, NONE);
        rig.wait(0.75);
    }
    let points = rig.tempo().points().to_vec();
    assert_eq!(points[0].bpm, 120.0, "the point at the playhead is left alone");
    assert!(points[1].bpm < 80.0 && points[1].bpm > 60.0, "{}", points[1].bpm);
    assert_eq!(rig.app.lane_text().map(str::to_string), Some(format!("{:.0}", points[1].bpm)));
    // Enter keeps what was tapped.
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tempo().points()[1].bpm, points[1].bpm);
}
