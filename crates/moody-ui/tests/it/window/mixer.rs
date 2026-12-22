//! The mixer (X-1): strips, faders, pan, the fx chain, sends and meters.

use super::*;

#[test]
fn cmd_1_shows_the_mixer_under_the_timeline_which_gives_up_the_space() {
    let mut rig = Rig::new("mixer-toggle");
    let before = rig.app.layout().lanes;
    assert!(rig.app.mixer_layout().is_none());
    rig.open_mixer();
    let zone = rig.mixer().zone;
    let after = rig.app.layout().lanes;
    assert!(after.bottom() < before.bottom() - 200.0, "{before:?} {after:?}");
    // Under the lanes are the master's and the monitor's pinned rows, then the zone.
    let pins = rig.app.layout().pinned.expect("the pinned rows").rect;
    assert_eq!(pins.top(), after.bottom());
    assert!((zone.top() - pins.bottom()).abs() < 2.0, "the zone is right under the timeline: {zone:?} {pins:?}");
    assert_eq!(rig.mixer().strips.len(), 3, "two tracks and the master");
    assert!(rig.texts_in(zone).contains(&"Master".to_string()));
    rig.key(Key::Num1, CMD);
    assert!(!rig.app.mixer_shown() && rig.app.mixer_layout().is_none());
    assert_eq!(rig.app.layout().lanes, before);
    // It is in the View menu, with its key.
    let view = rig.app.menus().into_iter().find(|m| m.title == "View").unwrap();
    assert!(view.lines().into_iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "view.toggle_mixer", .. })));
    assert_eq!(rig.app.shortcut("view.toggle_mixer"), Some(keys("⌘1")));
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "showing it is no edit");
}

#[test]
fn dragging_the_top_edge_of_the_mixer_resizes_it_and_the_project_remembers_it() {
    let mut rig = Rig::new("mixer-height");
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    rig.open_mixer();
    let zone = rig.mixer().zone;
    let grip = pos2(zone.center().x, zone.top() + 2.0);
    rig.drag(grip, grip - vec2(0.0, 80.0), NONE);
    let taller = rig.mixer().zone;
    assert!((taller.height() - zone.height() - 80.0).abs() < 1.0, "{zone:?} {taller:?}");
    // No further than leaves the timeline its room.
    let grip = pos2(zone.center().x, taller.top() + 2.0);
    rig.drag(grip, pos2(grip.x, 10.0), NONE);
    assert!(rig.mixer().zone.top() >= 300.0, "{:?}", rig.mixer().zone);
    rig.drag(pos2(grip.x, rig.mixer().zone.top() + 2.0), grip, NONE);
    assert!((rig.mixer().zone.height() - taller.height()).abs() < 1.0);
    rig.wait(1.5);

    let reopened = Rig::open("mixer-height", vec![store.dir().to_path_buf()]);
    assert!(reopened.app.mixer_shown());
    assert!((reopened.mixer().zone.height() - taller.height()).abs() < 1.0);
    drop(reopened);

    // A double click on the edge puts the default height back.
    let top = pos2(grip.x, rig.mixer().zone.top() + 2.0);
    rig.double_click(top);
    assert!((rig.mixer().zone.height() - zone.height()).abs() < 1.0);
}

#[test]
fn a_fader_drag_sets_the_gain_as_one_undo_step_and_a_double_click_resets_it() {
    let mut rig = Rig::new("mixer-fader");
    rig.open_mixer();
    let strip = rig.strip(1);
    drag_fader(&mut rig, &strip, 0.0, 30.0, NONE);
    let want = moody_ui::fader_db(moody_ui::fader_pos(0.0) + 30.0 / travel(&strip) as f64);
    assert!((rig.gain(1) - want).abs() < 0.01 && want > 1.0, "{} {want}", rig.gain(1));
    assert_eq!(rig.gain(0), 0.0);
    assert_eq!(rig.selected_track_ids(), [rig.track_ids()[1]], "the fader's track is selected");
    assert_eq!(rig.undo_title(), Some("Set track gain".into()));
    // The level under the fader says the same.
    let shown = format!("{:+.1} dB", rig.gain(1));
    assert!(rig.texts_in(strip.level).contains(&shown), "{:?}", rig.texts_in(strip.level));

    rig.key(Key::Z, CMD);
    assert_eq!(rig.gain(1), 0.0);
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "the drag was one step");

    // ⇧ makes the same drag a tenth as far.
    drag_fader(&mut rig, &strip, 0.0, 30.0, SHIFT);
    let fine = moody_ui::fader_db(moody_ui::fader_pos(0.0) + 3.0 / travel(&strip) as f64);
    assert!((rig.gain(1) - fine).abs() < 0.01, "{} {fine}", rig.gain(1));

    // Down to the foot is silence, shown as −∞.
    let cap = rig.fader_cap(&strip, rig.gain(1));
    rig.drag(cap, pos2(cap.x, strip.fader.bottom() + 40.0), NONE);
    assert!(rig.gain(1) <= -149.0, "{}", rig.gain(1));
    assert!(rig.texts_in(strip.level).contains(&"−∞ dB".to_string()));

    rig.wait(1.0);
    rig.double_click(rig.fader_cap(&strip, rig.gain(1)));
    assert_eq!(rig.gain(1), 0.0);
    // A click alone is no edit.
    rig.wait(1.0);
    let title = rig.undo_title();
    rig.click(rig.fader_cap(&strip, 0.0), NONE);
    assert_eq!(rig.undo_title(), title);
}

#[test]
fn shift_pressed_and_let_go_while_dragging_a_fader_or_a_pan_makes_it_finer_from_there_without_a_jump() {
    let mut rig = Rig::new("mixer-shift-mid-drag");
    rig.open_mixer();
    let strip = rig.strip(1);
    // Up 10 plain, 20 with ⇧ (as 2), 10 plain: as 22 plain all the way.
    let cap = rig.fader_cap(&strip, 0.0);
    rig.press(cap, NONE);
    rig.move_to(cap - vec2(0.0, 10.0), NONE);
    rig.move_to(cap - vec2(0.0, 10.0), SHIFT);
    let before = rig.gain(1);
    rig.move_to(cap - vec2(0.0, 30.0), SHIFT);
    rig.move_to(cap - vec2(0.0, 30.0), NONE);
    rig.move_to(cap - vec2(0.0, 40.0), NONE);
    rig.release(cap - vec2(0.0, 40.0), NONE);
    let want = moody_ui::fader_db(moody_ui::fader_pos(0.0) + 22.0 / travel(&strip) as f64);
    assert!((rig.gain(1) - want).abs() < 0.01, "{} {want}", rig.gain(1));
    assert!(before > 0.5, "the plain part counted in full: {before}");
    assert_eq!(rig.undo_title(), Some("Set track gain".into()));

    // The strip's pan: right 13 plain, 13 with ⇧, back 13 plain.
    let pan = rig.strip(1).pan.unwrap().center();
    rig.press(pan, NONE);
    rig.move_to(pan + vec2(13.0, 0.0), NONE);
    let plain = rig.tracks()[1].props.pan;
    rig.move_to(pan + vec2(13.0, 0.0), SHIFT);
    rig.move_to(pan + vec2(26.0, 0.0), SHIFT);
    rig.move_to(pan + vec2(26.0, 0.0), NONE);
    rig.move_to(pan + vec2(13.0, 0.0), NONE);
    rig.release(pan + vec2(13.0, 0.0), NONE);
    let got = rig.tracks()[1].props.pan;
    assert!((got - plain * 0.1).abs() < 1e-3 && plain > 0.1, "{got} for a tenth of {plain}");
}

#[test]
fn shift_pressed_and_let_go_while_dragging_a_send_or_a_parameter_makes_it_finer_from_there_without_a_jump() {
    let (mut rig, a, _) = two_utilities("mixer-shift-mid-drag-rows");
    let ids = rig.track_ids();
    rig.on_track(0, "send.add", serde_json::json!({ "to": ids[1].to_string() }));
    let send = |rig: &Rig| rig.tracks()[0].props.sends[0].gain_db;

    // A send: left 10 plain, 20 with ⇧, 10 plain, as 22 plain all the way.
    let row = rig.strip(0).sends[0].1;
    let [down_was, down_is, up_was, up_is] = rig.drag_shift_mid_way(row.center(), vec2(-10.0, 0.0), send);
    assert_eq!((down_was, up_was), (down_is, up_is), "⇧ pressed or let go moves nothing");
    assert!(down_was < -0.5 && up_was < down_was, "{down_was} then {up_was}");
    let want = moody_ui::fader_db(moody_ui::fader_pos(0.0) - 22.0 / row.width() as f64);
    assert!((send(&rig) - want).abs() < 0.01, "{} {want}", send(&rig));
    assert_eq!(rig.undo_title(), Some("Set send level".into()));

    // A built-in's parameter: right 10 plain, 20 with ⇧, 10 plain.
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    assert_eq!(rig.app.open_fx(), Some(a));
    let gain = rig.mixer().params.unwrap().rows[0].1;
    let value = |rig: &Rig| param(rig, "gain").unwrap_or(0.0);
    let [down_was, down_is, up_was, up_is] = rig.drag_shift_mid_way(gain.center(), vec2(10.0, 0.0), value);
    assert_eq!((down_was, up_was), (down_is, up_is), "⇧ pressed or let go moves nothing");
    let want = 22.0 / gain.width() as f64 * 84.0;
    assert!((value(&rig) - want).abs() < 0.01, "{} {want}", value(&rig));
    assert_eq!(rig.undo_title(), Some("Set fx parameter".into()));
}

#[test]
fn the_strip_follows_a_level_set_anywhere_else() {
    let mut rig = Rig::new("mixer-same");
    rig.open_mixer();
    rig.on_track(0, "track.set_gain", serde_json::json!({ "db": -6.0 }));
    rig.on_track(0, "track.set_pan", serde_json::json!({ "pan": 0.25 }));
    let strip = rig.strip(0);
    let texts = rig.texts_in(strip.rect);
    assert!(texts.contains(&"−6.0 dB".to_string()) && texts.contains(&"R25".to_string()), "{texts:?}");
    let cap = rig.fader_cap(&strip, -6.0);
    let y = cap.y;
    assert!(y > rig.fader_cap(&strip, 0.0).y, "the cap stands lower");
}

#[test]
fn a_level_typed_under_the_fader_is_set_and_escape_leaves_it() {
    let mut rig = Rig::new("mixer-type");
    rig.open_mixer();
    let strip = rig.strip(0);
    rig.click(strip.level.center(), NONE);
    assert_eq!(rig.app.level_typed(), Some("0.0"));
    rig.text("-12,5");
    assert_eq!(rig.app.level_typed(), Some("-12,5"), "typing replaces it");
    rig.key(Key::Enter, NONE);
    assert_eq!((rig.gain(0), rig.app.level_typed()), (-12.5, None));
    assert_eq!(rig.undo_title(), Some("Set track gain".into()));

    rig.click(strip.level.center(), NONE);
    rig.text("-inf");
    rig.key(Key::Enter, NONE);
    assert!(rig.gain(0) <= -149.0);

    rig.click(strip.level.center(), NONE);
    rig.text("3");
    rig.key(Key::Escape, NONE);
    assert!(rig.gain(0) <= -149.0, "Escape keeps what there was");
    // A key typed into the field runs nothing else: S would split.
    rig.click(strip.level.center(), NONE);
    rig.text("s");
    rig.key(Key::S, NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.items(0).len(), 1);
    // A click elsewhere sets what was typed.
    rig.click(strip.level.center(), NONE);
    rig.text("2");
    rig.click(rig.strip(1).name.center(), NONE);
    assert_eq!(rig.gain(0), 2.0);
}

#[test]
fn pan_is_dragged_and_a_double_click_centres_it() {
    let mut rig = Rig::new("mixer-pan");
    rig.open_mixer();
    let pan = rig.strip(0).pan.unwrap();
    let mid = pos2(pan.left() + (pan.width() - 28.0) * 0.5, pan.center().y);
    rig.drag(mid, mid - vec2(13.0, 0.0), NONE);
    let pan_of = |rig: &Rig| rig.tracks()[0].props.pan;
    assert!((pan_of(&rig) + 0.5).abs() < 0.01, "{}", pan_of(&rig));
    assert_eq!(rig.undo_title(), Some("Set track pan".into()));
    assert!(rig.texts_in(pan).contains(&"L50".to_string()));
    rig.wait(1.0);
    rig.double_click(mid);
    assert_eq!(pan_of(&rig), 0.0);
}

#[test]
fn polarity_mute_solo_and_arm_are_switched_from_the_strip() {
    let mut rig = Rig::new("mixer-buttons");
    rig.open_mixer();
    let buttons = rig.strip(1).buttons.unwrap();
    for button in &buttons[..3] {
        rig.click(button.center(), NONE);
    }
    let props = &rig.tracks()[1].props;
    assert!(props.phase && props.mute && props.solo && props.armed, "armed as the track the buttons selected");
    // R is its track's alone: it disarms the selected one, and arms another without selecting it.
    rig.click(buttons[3].center(), NONE);
    assert!(!rig.tracks()[1].props.armed);
    rig.click(rig.strip(0).buttons.unwrap()[3].center(), NONE);
    assert!(rig.tracks()[0].props.armed);
    assert_eq!(rig.app.session().view().selection.tracks.iter().copied().collect::<Vec<_>>(), [rig.tracks()[1].id]);
    assert!(!rig.tracks()[0].props.mute);
    rig.click(buttons[0].center(), NONE);
    assert!(!rig.tracks()[1].props.phase);
    assert_eq!(rig.undo_title(), Some("Invert or restore track polarity".into()));
}

#[test]
fn the_plus_row_adds_utility_through_the_palette() {
    let mut rig = Rig::new("mixer-add-fx");
    rig.open_mixer();
    rig.click(rig.strip(1).fx_add.center(), NONE);
    let built_ins = [
        "EQ",
        "Compressor",
        "Limiter",
        "Gate",
        "Saturator",
        "Reverb",
        "Shimmer",
        "Plate",
        "Spring",
        "Gated reverb",
        "Reverse reverb",
        "Convolution",
        "Cloud",
        "Delay",
        "Tape echo",
        "Pitch delay",
        "Reverse delay",
        "Multi-tap",
        "Granular delay",
        "Stutter",
        "Overdrive",
        "Distortion",
        "Fuzz",
        "Chorus",
        "Flanger",
        "Phaser",
        "Vibrato",
        "Tremolo",
        "Amp",
        "Cab",
        "Wah",
        "Octaver",
        "Synth",
        "Drum machine",
        "Sampler",
        "Piano",
        "Pedal board",
        "Utility",
        "Tuner",
        "Analyser",
        "Loudness",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(rig.app.palette_choices(), Some(built_ins.clone()), "Moody's own, what a strip needs most first");
    // A search for a sort of effect finds each of that sort, by the note that names it.
    rig.text("reverb");
    let reverbs = ["Reverb", "Shimmer", "Plate", "Spring", "Gated reverb", "Reverse reverb", "Convolution", "Cloud"];
    let found = rig.app.palette_choices().unwrap();
    for reverb in reverbs {
        assert!(found.iter().any(|f| f == reverb), "{reverb} in {found:?}");
    }
    assert!(!found.iter().any(|f| f == "Delay" || f == "EQ"), "{found:?}");
    rig.look_at("reverbs", rig.app.palette_rect().unwrap());
    for _ in 0.."reverb".len() {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("delay");
    let found = rig.app.palette_choices().unwrap();
    for delay in ["Delay", "Tape echo", "Pitch delay", "Reverse delay", "Multi-tap", "Granular delay", "Stutter"] {
        assert!(found.iter().any(|f| f == delay), "{delay} in {found:?}");
    }
    assert!(!found.iter().any(|f| f == "Reverb" || f == "EQ"), "{found:?}");
    for _ in 0.."delay".len() {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("util");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    let fx = &rig.tracks()[1].props.fx;
    assert_eq!(fx.len(), 1);
    assert_eq!(fx[0].kind, moody_model::FxKind::builtin("utility"));
    assert!(rig.tracks()[0].props.fx.is_empty(), "only on the strip's own track");
    assert!(rig.texts_in(rig.strip(1).fx_area).contains(&"Utility".to_string()));
    // On the master too, and from the menu bar, where the kind is chosen as well.
    rig.click(rig.master().fx_add.center(), NONE);
    rig.text("util");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.session().project().props.master.fx.len(), 1);
    rig.app.run_menu("fx.add");
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_choices(), Some(built_ins));
}

#[test]
fn a_click_on_its_switch_bypasses_an_fx_and_a_drag_reorders_the_chain() {
    let (mut rig, a, b) = two_utilities("mixer-fx-order");
    let rows = rig.strip(0).fx;
    rig.click(moody_ui::bypass_switch(rows[0].1).center(), NONE);
    assert_eq!(chain(&rig, 0), [(a, true), (b, false)]);
    assert_eq!(rig.app.open_fx(), None, "the switch does not open the parameters");
    rig.click(moody_ui::bypass_switch(rows[0].1).center(), NONE);
    assert_eq!(chain(&rig, 0), [(a, false), (b, false)]);

    rig.drag(rows[0].1.center(), pos2(rows[1].1.center().x, rows[1].1.bottom() + 2.0), NONE);
    assert_eq!(chain(&rig, 0), [(b, false), (a, false)]);
    assert_eq!(rig.undo_title(), Some("Move fx".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig, 0), [(a, false), (b, false)]);
    // Dragged onto another strip it goes into that chain.
    let other = rig.strip(1).fx_add;
    rig.drag(rows[0].1.center(), other.center() - vec2(0.0, 6.0), NONE);
    assert_eq!((chain(&rig, 0), chain(&rig, 1)), (vec![(b, false)], vec![(a, false)]));
}

/// The kinds of a chain with their bypass, by the built-ins' names.
fn kinds(fx: &[moody_model::FxSlot]) -> Vec<(&str, bool)> {
    fx.iter().map(|slot| (slot.kind.name(), slot.bypass)).collect()
}

#[test]
fn an_option_drag_copies_an_fx_with_its_settings_to_another_strip_as_one_undo_step() {
    let (mut rig, a, b) = two_utilities("mixer-fx-copy");
    rig.app.run_menu_with("fx.set_param", serde_json::json!({ "fx": a.to_string(), "param": "gain", "value": -6.0 }));
    rig.app.run_menu_with("fx.toggle_bypass", serde_json::json!({ "fx": a.to_string() }));
    rig.wait(0.0);
    let source = rig.tracks()[0].props.fx[0].clone();
    assert_eq!(param(&rig, "gain"), Some(-6.0));
    let steps = rig.app.session().revision();
    let row = rig.strip(0).fx[0].1;
    rig.drag(row.center(), rig.strip(1).fx_add.center() - vec2(0.0, 6.0), ALT);
    assert_eq!(chain(&rig, 0), [(a, true), (b, false)], "the source stays");
    let copy = rig.tracks()[1].props.fx[0].clone();
    assert_eq!((&copy.kind, copy.bypass), (&source.kind, true), "its parameters and its bypass");
    assert!(copy.id != a, "a slot of its own");
    assert_eq!(rig.tracks()[0].props.fx[0], source);
    assert_eq!((rig.undo_title(), rig.app.session().revision()), (Some("Copy fx".into()), steps + 1));
    assert!(rig.app.message().is_empty(), "{}", rig.app.message());
    // The copy's row is drawn on the other strip.
    assert_eq!(rig.texts_in(rig.strip(1).fx[0].1), ["Utility"]);
    rig.key(Key::Z, CMD);
    assert!(rig.tracks()[1].props.fx.is_empty(), "undo removes the copy");
    assert_eq!(rig.tracks()[0].props.fx[0], source);
}

#[test]
fn an_option_drag_puts_the_copy_where_the_marker_is_or_last_when_let_go_elsewhere_on_the_strip() {
    let (mut rig, ..) = two_utilities("mixer-fx-copy-place");
    rig.on_track(1, "fx.add", serde_json::json!({ "kind": "compressor" }));
    rig.on_track(1, "fx.add", serde_json::json!({ "kind": "eq" }));
    // Read where things are before each drag: a longer chain may fold the EQ thumbnail.
    let from = |rig: &Rig| rig.strip(0).fx[0].1.center();
    let rows = rig.strip(1).fx;
    // Between the two: the line between their rows.
    rig.drag(from(&rig), pos2(rows[1].1.center().x, rows[1].1.top()), ALT);
    assert_eq!(kinds(&rig.tracks()[1].props.fx), [("compressor", false), ("utility", false), ("eq", false)]);
    // Before the first.
    let rows = rig.strip(1).fx;
    rig.drag(from(&rig), pos2(rows[0].1.center().x, rows[0].1.top() + 2.0), ALT);
    assert_eq!(kinds(&rig.tracks()[1].props.fx)[..2], [("utility", false), ("compressor", false)]);
    // Over the strip but not over its fx (its fader): last.
    rig.drag(from(&rig), rig.strip(1).fader.center(), ALT);
    assert_eq!(rig.tracks()[1].props.fx.len(), 5);
    assert_eq!(kinds(&rig.tracks()[1].props.fx)[4], ("utility", false));
    assert_eq!(rig.tracks()[0].props.fx.len(), 2, "the source's chain is as it was");
}

#[test]
fn an_option_drag_within_a_strip_duplicates_the_fx_also_right_beside_itself() {
    let (mut rig, a, b) = two_utilities("mixer-fx-copy-same");
    let steps = rig.app.session().revision();
    let rows = rig.strip(0).fx;
    // Where a plain drag changes nothing: the fx's own lower edge.
    let beside = pos2(rows[0].1.center().x, rows[0].1.bottom());
    rig.drag(rows[0].1.center(), beside, NONE);
    assert_eq!((chain(&rig, 0), rig.app.session().revision()), (vec![(a, false), (b, false)], steps), "no move there");
    rig.drag(rows[0].1.center(), beside, ALT);
    let now = chain(&rig, 0);
    assert_eq!((now.len(), now[0], now[2]), (3, (a, false), (b, false)));
    assert_eq!(rig.undo_title(), Some("Copy fx".into()));
    // And at the end of its chain.
    rig.drag(rows[0].1.center(), rig.strip(0).fx_add.center(), ALT);
    let now = chain(&rig, 0);
    assert_eq!((now.len(), now[0], now[2]), (4, (a, false), (b, false)));
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig, 0), [(a, false), (b, false)]);
}

#[test]
fn an_option_drag_copies_an_fx_onto_the_master_and_onto_a_folder() {
    let mut rig = Rig::with_tracks("mixer-fx-copy-master", &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.on_track(2, "fx.add", serde_json::json!({ "kind": "compressor" }));
    rig.open_mixer();
    let from = rig.strip(2).fx[0].1.center();
    rig.drag(from, rig.master().fx_add.center() - vec2(0.0, 6.0), ALT);
    assert_eq!(kinds(&rig.app.session().project().props.master.fx), [("compressor", false)]);
    assert_eq!(rig.undo_title(), Some("Copy fx".into()));
    assert_eq!(rig.texts_in(rig.master().fx[0].1), ["Compressor"]);
    rig.drag(from, rig.strip(0).fx_add.center() - vec2(0.0, 6.0), ALT);
    assert_eq!(kinds(&rig.tracks()[0].props.fx), [("compressor", false)], "the folder's own chain");
    assert_eq!(rig.tracks()[2].props.fx.len(), 1);
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert!(rig.app.session().project().props.master.fx.is_empty() && rig.tracks()[0].props.fx.is_empty());
}

#[test]
fn escape_cancels_the_copy_of_an_fx_and_the_option_key_counts_as_it_is_let_go() {
    let (mut rig, a, b) = two_utilities("mixer-fx-copy-escape");
    let steps = rig.app.session().revision();
    let from = rig.strip(0).fx[0].1.center();
    let to = rig.strip(1).fx_add.center() - vec2(0.0, 6.0);
    rig.press(from, ALT);
    rig.move_to(to, ALT);
    // While it is carried, a tag by the pointer says it is a copy.
    let tag = egui::Rect::from_min_size(to, vec2(90.0, 30.0));
    let tagged = |rig: &Rig| rig.texts_in(tag).contains(&"+ Utility".to_string());
    assert!(tagged(&rig), "{:?}", rig.texts_in(tag));
    rig.key(Key::Escape, NONE);
    rig.release(to, ALT);
    assert_eq!((chain(&rig, 0), chain(&rig, 1)), (vec![(a, false), (b, false)], vec![]));
    assert_eq!(rig.app.session().revision(), steps);
    assert!(!tagged(&rig), "the tag goes with the drag");
    // ⌥ let go before the fx is: a move, as a plain drag.
    rig.press(from, ALT);
    rig.move_to(to, ALT);
    rig.move_to(to, NONE);
    assert!(!tagged(&rig), "a move has no tag");
    rig.release(to, NONE);
    assert_eq!((chain(&rig, 0), chain(&rig, 1)), (vec![(b, false)], vec![(a, false)]));
    assert_eq!(rig.undo_title(), Some("Move fx".into()));
    // ⌥ pressed on the way: a copy.
    let from = rig.strip(0).fx[0].1.center();
    rig.press(from, NONE);
    rig.move_to(to, NONE);
    rig.move_to(to, ALT);
    rig.release(to, ALT);
    assert_eq!((chain(&rig, 0), rig.tracks()[1].props.fx.len()), (vec![(b, false)], 2));
    assert_eq!(rig.undo_title(), Some("Copy fx".into()));
}

#[test]
fn the_monitor_takes_no_fx_dragged_from_a_strip_and_the_status_line_says_why() {
    let (mut rig, a, b) = two_utilities("mixer-fx-copy-monitor");
    let steps = rig.app.session().revision();
    let from = rig.strip(0).fx[0].1.center();
    let monitor = rig.mixer().monitor;
    for (mods, what) in [(ALT, "copied"), (NONE, "moved")] {
        rig.drag(from, monitor.fx_add.center(), mods);
        let why = format!("the monitor's fx are this machine's, not the project's: none is {what} there, its + adds one");
        assert_eq!(rig.app.message(), why);
        rig.wait(0.0);
        assert!(rig.shows(&why), "it is on the status line: {:?}", rig.status());
        assert!(rig.app.monitor_fx().is_empty());
        assert_eq!((chain(&rig, 0), rig.app.session().revision()), (vec![(a, false), (b, false)], steps));
    }
}

#[test]
fn an_fx_is_removed_and_bypassed_from_its_context_menu() {
    let (mut rig, a, b) = two_utilities("mixer-fx-menu");
    let row = rig.strip(0).fx[1].1;
    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids(), ["fx.open_window", "fx.replace", "fx.toggle_bypass", "fx.remove"]);
    rig.choose("Open its window");
    assert_eq!(rig.app.fx_windows(), [b]);
    rig.right_click(row.center(), NONE);
    rig.choose("Bypass fx or turn it back on");
    assert_eq!(chain(&rig, 0), [(a, false), (b, true)]);
    rig.right_click(row.center(), NONE);
    rig.choose("Remove fx");
    assert_eq!(chain(&rig, 0), [(a, false)]);
    assert_eq!(rig.undo_title(), Some("Remove fx".into()));
    // A right click elsewhere on the strip is the track's menu, and on the master its own.
    rig.right_click(rig.strip(1).name.center(), NONE);
    assert!(rig.menu_ids().contains(&"track.toggle_phase") && rig.menu_ids().contains(&"send.add"));
    assert_eq!(rig.selected_track_ids(), [rig.track_ids()[1]]);
    rig.key(Key::Escape, NONE);
    rig.right_click(rig.master().fader.center(), NONE);
    assert_eq!(rig.menu_ids(), ["master.set_gain", "fx.add", "track.set_output", "track.toggle_hidden"]);
}

#[test]
fn a_parameter_drag_changes_the_stored_value_and_one_undo_restores_it() {
    let (mut rig, a, _) = two_utilities("mixer-params");
    let row = rig.strip(0).fx[0].1;
    rig.click(row.center(), NONE);
    assert_eq!(rig.app.open_fx(), Some(a));
    let params = rig.mixer().params.expect("the parameters are open");
    let names: Vec<&str> = params.rows.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["gain", "width", "mono", "phase_left", "phase_right"]);
    let texts = rig.texts_in(params.rect);
    for want in ["Utility", "Gain", "0.0 dB", "Width", "100 %", "Mono", "Off"] {
        assert!(texts.contains(&want.to_string()), "{want} is not shown: {texts:?}");
    }
    let gain = params.rows[0].1;
    rig.drag(gain.center(), gain.center() + vec2(30.0, 0.0), NONE);
    let want = 30.0 / gain.width() as f64 * 84.0;
    assert!((param(&rig, "gain").unwrap() - want).abs() < 0.01, "{:?} {want}", param(&rig, "gain"));
    assert_eq!(rig.undo_title(), Some("Set fx parameter".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(param(&rig, "gain"), None, "back to the default it never stored");
    assert_eq!(rig.undo_title(), Some("Add fx".into()));

    // A double click is the default; a toggle is a button.
    rig.drag(gain.center(), gain.center() - vec2(40.0, 0.0), NONE);
    rig.wait(1.0);
    rig.double_click(gain.center());
    assert_eq!(param(&rig, "gain"), Some(0.0));
    rig.click(params.rows[2].1.center(), NONE);
    assert_eq!(param(&rig, "mono"), Some(1.0));
    assert!(rig.texts_in(rig.mixer().params.unwrap().rect).contains(&"On".to_string()));

    // A second click on the name closes them, as Escape does.
    rig.click(row.center(), NONE);
    assert_eq!(rig.app.open_fx(), None);
    rig.click(row.center(), NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.open_fx(), None);
}

#[test]
fn a_send_is_added_from_the_plus_row_and_its_level_and_place_are_changed() {
    let mut rig = Rig::with_tracks("mixer-send", &["a", "b", "c"]);
    rig.open_mixer();
    let ids = rig.track_ids();
    rig.click(rig.strip(0).send_add.unwrap().center(), NONE);
    assert_eq!(rig.app.palette_choices(), Some(vec!["mixer-send-b".to_string(), "mixer-send-c".to_string()]));
    rig.text("c");
    rig.key(Key::Enter, NONE);
    let sends = rig.tracks()[0].props.sends.clone();
    assert_eq!((sends.len(), sends[0].to, sends[0].gain_db, sends[0].pre), (1, ids[2], 0.0, false));
    assert!(rig.texts_in(rig.strip(0).rect).contains(&"mixer-send-c".to_string()));

    let row = rig.strip(0).sends[0].1;
    rig.drag(row.center(), row.center() - vec2(20.0, 0.0), NONE);
    let level = rig.tracks()[0].props.sends[0].gain_db;
    let want = moody_ui::fader_db(moody_ui::fader_pos(0.0) - 20.0 / row.width() as f64);
    assert!((level - want).abs() < 0.01 && level < -3.0, "{level} {want}");
    assert_eq!(rig.undo_title(), Some("Set send level".into()));

    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids(), ["send.toggle_pre", "send.toggle_mute", "send.remove"]);
    rig.choose("Take send before or after the fader");
    assert!(rig.tracks()[0].props.sends[0].pre);
    rig.right_click(row.center(), NONE);
    rig.choose("Mute or unmute send");
    assert!(rig.tracks()[0].props.sends[0].mute);
    // A track that sends to "c" is not offered "c"'s own sends back.
    rig.click(rig.strip(2).send_add.unwrap().center(), NONE);
    assert_eq!(rig.app.palette_choices(), Some(vec!["mixer-send-b".to_string()]));
    rig.key(Key::Escape, NONE);
    rig.right_click(row.center(), NONE);
    rig.choose("Remove send");
    assert!(rig.tracks()[0].props.sends.is_empty());
}

#[test]
fn the_master_fader_sets_the_master_gain() {
    let mut rig = Rig::new("mixer-master");
    rig.open_mixer();
    let master = rig.master();
    assert!(master.pan.is_none() && master.buttons.is_none() && master.send_add.is_none());
    drag_fader(&mut rig, &master, 0.0, -40.0, NONE);
    let gain = rig.app.session().project().props.master.gain_db;
    let want = moody_ui::fader_db(moody_ui::fader_pos(0.0) - 40.0 / travel(&master) as f64);
    assert!((gain - want).abs() < 0.01 && gain < -6.0, "{gain} {want}");
    assert_eq!(rig.undo_title(), Some("Set master gain".into()));
    assert!(rig.texts_in(master.level).contains(&format!("{:+.1} dB", gain).replace('-', "−")));
    assert!(rig.selected_track_ids().is_empty(), "the master is no track to select");
}

#[test]
fn meters_in_the_mixer_show_tracks_a_folder_and_the_master_on_the_simulated_device() {
    let paths = vec![flat("mixer-meter-bus.wav", 0.1), flat("mixer-meter-a.wav", 0.25)];
    let mut rig = Rig::simulated("mixer-meters", paths);
    let ids = rig.track_ids();
    rig.on_track(1, "track.move_into", serde_json::json!({ "parent": ids[0].to_string() }));
    rig.select_no_tracks();
    rig.open_mixer();
    assert!(!rig.app.master_meter().lit());
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    // The folder is a bus: the sum of its own audio and its track's.
    let (bus, child, master) = (rig.meter(0), rig.meter(1), rig.app.master_meter());
    assert!(child.db[0] > -13.0 && child.db[0] < -11.0, "{child:?}");
    assert!(bus.db[0] > child.db[0] + 1.0, "{bus:?} {child:?}");
    assert!((master.db[0] - bus.db[0]).abs() < 0.5, "{master:?} {bus:?}");
    assert!(rig.app.meters_lit());
    rig.key(Key::Space, NONE);
    // The stop fades out over 10 ms, which the meters read at their next frame.
    rig.wait(0.05);
    rig.wait(1.0);
    rig.wait(1.0);
    rig.wait(1.0);
    rig.wait(1.0);
    assert!(!rig.app.master_meter().lit() && !rig.app.meters_lit());
}

#[test]
fn strips_scroll_sideways_when_they_do_not_fit_and_the_master_stays() {
    let names: Vec<String> = (0..18).map(|n| format!("t{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut rig = Rig::with_tracks("mixer-scroll", &names);
    rig.open_mixer();
    let layout = rig.mixer();
    assert!(layout.content_w > layout.area.width());
    let (first, last, master) = (rig.strip(0).rect, rig.strip(17).rect, rig.master().rect);
    assert!(last.left() > layout.area.right(), "the last strip is out of sight");
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -2000.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    let over = first.center();
    rig.move_to(over, NONE);
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
    let scrolled = rig.mixer();
    assert!((scrolled.scroll_x - (layout.content_w - layout.area.width())).abs() < 0.5, "as far as it goes and no further");
    let last_now = rig.strip(17).rect;
    assert!(last_now.right() <= scrolled.area.right() && last_now.left() < last.left());
    assert_eq!(rig.master().rect, master);
    assert!(rig.texts_in(scrolled.area).contains(&"mixer-scroll-t17".to_string()));
    // A strip scrolled under the master cannot be pressed through it.
    let hidden = rig.strip(0).rect;
    assert!(hidden.right() < scrolled.area.left());
}

#[test]
fn clicking_a_strip_name_selects_its_track_and_its_strip_is_marked() {
    let mut rig = Rig::with_tracks("mixer-select", &["a", "b", "c"]);
    rig.open_mixer();
    let ids = rig.track_ids();
    rig.click(rig.strip(1).name.center(), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    rig.click(rig.strip(2).name.center(), CMD);
    assert_eq!(rig.selected_track_ids(), [ids[1], ids[2]]);
    // And a click on a header is seen in the mixer, which has no selection of its own.
    rig.click(rig.header(0, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
    // A button of a selected strip works on all the selected tracks, as on a header.
    rig.click(rig.strip(2).name.center(), CMD);
    rig.click(rig.strip(0).buttons.unwrap()[1].center(), NONE);
    assert!(rig.tracks()[0].props.mute && rig.tracks()[2].props.mute && !rig.tracks()[1].props.mute);
}

#[test]
fn a_folders_tracks_sit_beside_it_in_its_group_also_when_it_is_folded() {
    let mut rig = Rig::with_tracks("mixer-group", &["a", "b", "c", "d"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.open_mixer();
    let groups = rig.mixer().groups;
    assert_eq!(groups.len(), 1);
    let (folder, rect) = groups[0];
    assert_eq!(folder, ids[0]);
    assert!(rect.top() >= rig.mixer().line.bottom(), "the group stays under the panel's line and its buttons");
    for row in 0..3 {
        assert!(rect.contains_rect(rig.strip(row).rect), "strip {row} is in the group");
    }
    assert!(!rect.intersects(rig.strip(3).rect));
    // Folded in the timeline, the folder's tracks still have their strips: the mix needs them.
    rig.on_track(0, "track.toggle_folded", serde_json::json!({}));
    assert_eq!(rig.app.layout().rows.len(), 2);
    assert_eq!(rig.mixer().strips.len(), 5);
}

#[test]
fn a_strip_with_more_fx_than_fit_says_how_many_more_and_its_list_scrolls() {
    let mut rig = Rig::new("mixer-fx-more");
    for _ in 0..10 {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    }
    rig.open_mixer();
    let strip = rig.strip(0);
    let shown = strip.fx.len();
    assert!(shown < 10 && strip.fx_hidden == 10 - shown, "{shown} {}", strip.fx_hidden);
    let more = format!("{} more", 10 - shown);
    assert!(rig.texts_in(strip.fx_add).contains(&more), "{:?}", rig.texts_in(strip.fx_add));
    // The wheel over the list scrolls it, and not the strips.
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -1000.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.move_to(strip.fx_area.center(), NONE);
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
    let scrolled = rig.strip(0);
    let last = rig.tracks()[0].props.fx[9].id;
    assert_eq!(scrolled.fx_first, 10 - shown);
    assert_eq!(scrolled.fx.last().map(|(id, _)| *id), Some(last), "the last is in sight");
    assert_eq!(rig.mixer().scroll_x, 0.0);
    // A slot scrolled into sight is worked on as any other: its menu removes it.
    let row = scrolled.fx.last().unwrap().1;
    rig.right_click(row.center(), NONE);
    rig.choose("Remove fx");
    assert!(rig.tracks()[0].props.fx.iter().all(|s| s.id != last));
}

#[test]
fn the_monitor_s_name_stands_at_the_height_of_the_master_s() {
    let mut rig = Rig::new("mixer-monitor-name");
    rig.open_mixer();
    let mixer = rig.mixer();
    let master = mixer.strips.iter().find(|s| s.track.is_none()).unwrap().name;
    let monitor = mixer.monitor.name;
    let texts = rig.texts();
    let y =
        |name: &str, foot: egui::Rect| texts.iter().find(|(r, t)| t == name && foot.contains(r.center())).unwrap().0.center().y;
    assert!((y("Master", master) - y("Monitor", monitor)).abs() < 1.0);
}

#[test]
fn the_monitor_fx_list_scrolls_to_its_last_fx_however_many_are_not_in_sight() {
    let mut rig = Rig::new("mixer-monitor-fx-more");
    for _ in 0..16 {
        rig.app.run_menu_with("monitor.add_fx", serde_json::json!({ "kind": "utility" }));
    }
    rig.open_mixer();
    let monitor = rig.mixer().monitor;
    // Enough out of sight that a row height off by two points loses one at the end.
    assert!(monitor.fx_hidden >= 5, "{} shown, {} more", monitor.fx.len(), monitor.fx_hidden);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -10_000.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.move_to(monitor.fx_area.center(), NONE);
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
    let scrolled = rig.mixer().monitor;
    let last = rig.app.monitor_fx().last().unwrap().id;
    assert_eq!(scrolled.fx_first, monitor.fx_hidden);
    assert_eq!(scrolled.fx.last().map(|(id, _)| *id), Some(last), "the last is in sight");
    assert_eq!(rig.mixer().scroll_x, 0.0);
}

#[test]
fn escape_during_a_fader_drag_puts_the_gain_back_with_no_undo_step() {
    let mut rig = Rig::new("mixer-fader-escape");
    rig.open_mixer();
    let strip = rig.strip(1);
    let cap = rig.fader_cap(&strip, 0.0);
    rig.press(cap, NONE);
    rig.move_to(cap - vec2(0.0, 30.0), NONE);
    assert!(rig.gain(1) > 1.0, "the drag is heard as it goes: {}", rig.gain(1));
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.gain(1), 0.0);
    // The button is still down: the drag does not start again.
    rig.move_to(cap - vec2(0.0, 40.0), NONE);
    rig.release(cap - vec2(0.0, 40.0), NONE);
    assert_eq!(rig.gain(1), 0.0);
    assert_eq!(rig.undo_title(), Some("Import audio".into()));
    // The master's name has the master's menu too.
    rig.right_click(rig.master().name.center(), NONE);
    assert_eq!(rig.menu_ids(), ["master.set_gain", "fx.add", "track.set_output", "track.toggle_hidden"]);
}

#[test]
fn escape_during_a_drag_of_the_monitor_fader_puts_the_level_back() {
    let mut rig = Rig::new("mixer-monitor-escape");
    rig.open_mixer();
    let at = rig.mixer().monitor.fader.center();
    let before = rig.app.monitor_state().0;
    rig.press(at, NONE);
    rig.move_to(at + vec2(0.0, 20.0), NONE);
    assert!(rig.app.monitor_state().0 < before, "the drag is heard as it goes");
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.monitor_state().0, before);
    // The button is still down: the drag does not start again.
    rig.move_to(at + vec2(0.0, 30.0), NONE);
    rig.release(at + vec2(0.0, 30.0), NONE);
    assert_eq!(rig.app.monitor_state().0, before);
}

#[test]
fn path_shows_the_selected_track_and_what_its_sound_goes_through_and_stays_under_the_pointer() {
    let mut rig = Rig::with_tracks("mixer-path", &["guitars", "left", "right", "verb", "drums"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(1, 0.5), rig.header(0, 0.5), NONE);
    rig.drag(rig.header(2, 0.5), rig.header(0, 0.5), NONE);
    rig.on_track(1, "send.add", serde_json::json!({ "to": ids[3].to_string() }));
    rig.palette("Mixer shows", &["Path"]);
    assert!(rig.app.mixer_shown(), "choosing what it shows opens it");
    let strips = |rig: &Rig| rig.mixer().strips.iter().map(|s| (s.track, s.why)).collect::<Vec<_>>();
    let path = [(Some(ids[0]), Some("folder")), (Some(ids[1]), None), (Some(ids[3]), Some("send")), (None, None)];
    assert_eq!(strips(&rig), path);
    assert_eq!(rig.texts_in(rig.strip(0).rect).first().map(String::as_str), Some("FOLDER"));
    assert!(rig.texts_in(rig.strip(3).rect).contains(&"SEND".to_string()));
    rig.look_at("path", rig.mixer().zone);

    // Selecting a strip selects its track, and no strip moves under the pointer.
    rig.click(rig.strip(3).name.center(), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[3]]);
    assert_eq!(strips(&rig), path);
    // Selected in the timeline, the path is that track's: Drums goes to the master alone.
    // (Its header lies under the mixer in a window this high.)
    rig.app.session_mut().view_mut().selection.tracks = [ids[4]].into();
    rig.frame(vec![], NONE);
    assert_eq!(strips(&rig), [(Some(ids[4]), None), (None, None)]);
    rig.select_no_tracks();
    assert!(rig.texts_in(rig.mixer().area).iter().any(|text| text.starts_with("Path shows the strips")));
    rig.look_at("no-path", rig.mixer().zone);

    rig.palette("Mixer shows", &["Shown"]);
    assert_eq!(rig.mixer().strips.len(), 6, "every track shown, and the master");
    assert!(rig.mixer().strips.iter().all(|s| s.why.is_none()));

    // A track's menu shows its path, and so does a strip's: of that strip then.
    rig.key(Key::Num1, CMD);
    assert!(!rig.app.mixer_shown());
    rig.right_click(rig.header(1, 0.5), NONE);
    rig.choose("Show its path in the mixer");
    rig.frame(vec![], NONE);
    assert_eq!(strips(&rig), path);
    rig.right_click(rig.strip(3).name.center(), NONE);
    rig.choose("Show its path in the mixer");
    rig.frame(vec![], NONE);
    assert_eq!(strips(&rig), [(Some(ids[3]), None), (None, None)]);
}

#[test]
fn in_path_the_master_is_a_strip_only_when_something_on_the_path_goes_to_it() {
    let mut rig = Rig::with_tracks("mixer-path-master", &["bass", "keys", "cue"]);
    let ids = rig.track_ids();
    rig.on_track(2, "track.set_output", serde_json::json!({ "to": "3-4" }));
    rig.palette("Mixer shows", &["Path"]);
    let strips = |rig: &Rig| rig.mixer().strips.iter().map(|s| s.track).collect::<Vec<_>>();
    // Cue goes to outputs of its own: its path ends with it.
    rig.app.session_mut().view_mut().selection.tracks = [ids[2]].into();
    rig.frame(vec![], NONE);
    assert_eq!(strips(&rig), [Some(ids[2])]);
    let mixer = rig.mixer();
    assert!(mixer.area.right() > mixer.monitor.rect.left() - 20.0, "the strips have the master's room");
    rig.look_at("no-master", mixer.zone);
    // Bass with it goes to the master, so the master is there again.
    rig.app.session_mut().view_mut().selection.tracks = [ids[0], ids[2]].into();
    rig.frame(vec![], NONE);
    assert_eq!(strips(&rig), [Some(ids[0]), Some(ids[2]), None]);
    // Nothing selected: no strips, and no master.
    rig.select_no_tracks();
    assert!(strips(&rig).is_empty());
    // Shown always has the master.
    rig.palette("Mixer shows", &["Shown"]);
    assert_eq!(strips(&rig).last(), Some(&None));
}

#[test]
fn the_mixers_line_chooses_what_it_shows_and_its_cross_and_the_status_lines_buttons_hide_and_show_the_panels() {
    let mut rig = Rig::with_tracks("mixer-line", &["bass", "keys"]);
    let ids = rig.track_ids();
    let button = |rig: &Rig, name: &str| {
        let l = rig.app.layout();
        if name == "Mixer" { l.status_mixer } else { l.status_editor }.expect("the status line has no such button")
    };
    assert_eq!(rig.texts_in(button(&rig, "Mixer")), ["Mixer"]);
    assert_eq!(rig.texts_in(button(&rig, "Editor")), ["Editor"]);

    // The status line's buttons show a panel, put the other in its place, and hide it again.
    rig.click(button(&rig, "Mixer").center(), NONE);
    assert!(rig.app.mixer_shown());
    rig.look_at("status", rig.app.layout().status);
    rig.click(button(&rig, "Editor").center(), NONE);
    assert!(!rig.app.mixer_shown() && rig.app.lower_zone().is_some(), "the Editor took the zone");
    assert!(rig.texts_in(rig.app.lower_zone().unwrap()).iter().any(|t| t.starts_with("Select an item to edit it")));
    rig.look_at("editor-line", rig.app.lower_zone().unwrap());
    rig.click(button(&rig, "Editor").center(), NONE);
    assert!(rig.app.lower_zone().is_none());

    // The mixer's line: Shown and Path, whose path it is, and the cross.
    rig.click(button(&rig, "Mixer").center(), NONE);
    rig.click(rig.header(1, 0.5), NONE);
    let line = rig.mixer().line;
    assert_eq!(rig.texts_in(line), ["Shown", "Path"]);
    rig.click(rig.mixer().shows[1].center(), NONE);
    assert_eq!(rig.mixer().strips.iter().map(|s| s.track).collect::<Vec<_>>(), [Some(ids[1]), None]);
    assert_eq!(rig.texts_in(rig.mixer().line), ["Shown", "Path", "of mixer-line-keys"]);
    rig.look_at("line", rig.mixer().zone);
    rig.click(rig.mixer().shows[0].center(), NONE);
    assert_eq!(rig.mixer().strips.len(), 3);
    rig.click(rig.mixer().close.center(), NONE);
    assert!(!rig.app.mixer_shown(), "the cross hides the panel");
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "none of it is an edit");
}

#[test]
fn a_double_click_on_a_built_in_opens_its_window_which_is_the_columns_panel_and_v_shows_and_hides_them() {
    let mut rig = Rig::with_tracks("fx-window", &["vocal", "keys"]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "eq" }));
    let fx = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].id;
    let (comp, eq) = (fx(&rig, 0), fx(&rig, 1));
    rig.open_mixer();
    let name = |rig: &Rig, n: usize| rig.strip(0).fx[n].1.center();
    let column = |rig: &Rig| rig.mixer().params.map(|p| p.fx);

    // A click opens the detail column and no window.
    rig.click(name(&rig, 0), NONE);
    assert_eq!(column(&rig), Some(comp));
    assert!(rig.app.fx_windows().is_empty());
    rig.wait(0.6);
    // A double click opens the window and leaves the column as it was.
    rig.double_click(name(&rig, 0));
    assert_eq!(rig.app.fx_windows(), [comp]);
    assert_eq!(column(&rig), Some(comp), "the column is as it was");
    rig.wait(0.6);
    rig.double_click(rig.strip(0).eq.center());
    assert_eq!(rig.app.fx_windows(), [comp, eq], "the thumbnail's double click opens the EQ's");
    assert_eq!(column(&rig), Some(comp));

    // It says whose it is, and its rows are the column's: dragged, they set the value.
    let window = rig.app.fx_window(comp).unwrap();
    let said = rig.texts_in(window.rect);
    assert!(said.contains(&"fx-window-vocal".to_string()) && said.contains(&"Compressor".to_string()), "{said:?}");
    rig.look_at("windows", window.rect.union(rig.app.fx_window(eq).unwrap().rect).expand(8.0));
    // Its bar: the switch, the fx's name, and the track as a chip at the right, before the cross.
    let on_bar = rig.texts_in(window.bar);
    assert_eq!(on_bar, ["Compressor", "fx-window-vocal"], "{on_bar:?}");
    rig.look_at("bar", window.bar.expand(4.0));
    // The EQ's lies over it: a press on the compressor's brings it to the front.
    let (name, row) = window.params.rows[0];
    let before = rig.tracks()[0].props.fx[0].clone();
    let free = pos2(row.left() + 6.0, row.center().y);
    assert!(!rig.app.fx_window(eq).unwrap().rect.contains(free), "the test presses where only one window is");
    rig.drag(free, free + vec2(40.0, 0.0), NONE);
    assert_eq!(rig.app.fx_windows(), [eq, comp]);
    assert_ne!(rig.tracks()[0].props.fx[0], before, "{name} is set");
    assert_eq!(rig.undo_title().as_deref(), Some("Set fx parameter"));

    // Its bar moves it, its switch bypasses, and it stays while the mixer is hidden.
    let window = rig.app.fx_window(comp).unwrap();
    rig.drag(window.bar.center(), window.bar.center() + vec2(60.0, 30.0), NONE);
    let moved = rig.app.fx_window(comp).unwrap();
    assert_eq!(moved.rect.min, window.rect.min + vec2(60.0, 30.0));
    rig.key(Key::Num1, CMD);
    assert!(!rig.app.mixer_shown());
    rig.click(moved.bypass.center(), NONE);
    assert!(rig.tracks()[0].props.fx[0].bypass);
    assert!(rig.texts_in(moved.rect).contains(&"bypassed".to_string()));
    rig.click(moved.close.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [eq]);

    // V: the selected tracks' windows, or none of them when all are open.
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::V, NONE);
    assert_eq!(rig.app.fx_windows().len(), 2);
    rig.key(Key::V, NONE);
    assert!(rig.app.fx_windows().is_empty(), "V twice leaves no window open");
}

#[test]
fn a_swipe_over_the_strips_m_mutes_them_and_cmd_on_s_solos_one_alone() {
    let mut rig = Rig::with_tracks("mixer-swipe", &["a", "b", "c"]);
    rig.open_mixer();
    let button = |rig: &Rig, row: usize, n: usize| rig.strip(row).buttons.unwrap()[n].center();
    rig.drag(button(&rig, 0, 1), button(&rig, 2, 1), NONE);
    assert!(rig.tracks().iter().all(|t| t.props.mute), "the strip between is passed too");
    assert_eq!(rig.undo_title(), Some("Mute or unmute tracks".into()));
    rig.key(Key::Z, CMD);
    assert!(rig.tracks().iter().all(|t| !t.props.mute), "one undo step");
    rig.drag(button(&rig, 0, 2), button(&rig, 1, 2), NONE);
    rig.click(button(&rig, 2, 2), CMD);
    let soloed: Vec<bool> = rig.tracks().iter().map(|t| t.props.solo).collect();
    assert_eq!(soloed, [false, false, true]);
}

#[test]
fn a_double_click_on_a_strips_name_renames_its_track_and_a_press_elsewhere_keeps_it() {
    let mut rig = Rig::with_tracks("mixer-rename", &["vocal", "keys"]);
    rig.key(Key::Num1, CMD);
    let name = rig.strip(0).name;
    rig.click(name.center(), NONE);
    rig.click(name.center(), NONE);
    rig.text("Lead");
    rig.look_at("typing", rig.strip(0).rect.expand(4.0));
    assert!(rig.texts_in(name).iter().any(|t| t == "Lead"), "{:?}", rig.texts_in(name));
    // A press on the other strip keeps what was typed, as a press beside a header's name does.
    rig.click(rig.strip(1).name.center(), NONE);
    assert_eq!(rig.tracks()[0].props.name, "Lead");
    // Escape leaves it as it was.
    let name = rig.strip(1).name;
    rig.click(name.center(), NONE);
    rig.text("Nope");
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.tracks()[1].props.name, "mixer-rename-keys");
}

#[test]
fn the_detail_columns_head_ends_with_into_a_window_and_close() {
    let mut rig = Rig::with_tracks("fx-column-ends", &["vocal"]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "compressor" }));
    let comp = rig.tracks()[0].props.fx[0].id;
    rig.open_mixer();
    let column = |rig: &Rig| rig.mixer().params;
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    let params = column(&rig).expect("the column is open");
    let (to_window, close) = (params.to_window.unwrap(), params.close.unwrap());
    assert!(params.rect.contains(to_window.center()) && params.rect.contains(close.center()));
    assert!(to_window.right() <= close.left(), "into a window, then the cross");
    rig.move_to(to_window.center(), NONE);
    rig.look_at("head", eframe::egui::Rect::from_min_size(params.rect.min, vec2(params.rect.width(), 40.0)).expand(4.0));

    // Into a window: the same panel, and the column closes.
    rig.click(to_window.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [comp]);
    assert!(column(&rig).is_none());
    // The cross closes the column, and the fx stays.
    rig.wait(0.6);
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(column(&rig).unwrap().close.unwrap().center(), NONE);
    assert!(column(&rig).is_none());
    assert_eq!(rig.tracks()[0].props.fx.len(), 1);
    // A window has no such buttons: its bar has its own cross.
    assert!(rig.app.fx_window(comp).unwrap().params.close.is_none());
}

#[test]
fn a_built_ins_window_is_open_where_it_was_when_the_project_opens_again() {
    let mut rig = Rig::with_tracks("fx-window-kept", &["vocal"]);
    rig.wait(1.5);
    let store = rig.app.store().expect("the project is kept").clone();
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "eq" }));
    let eq = rig.tracks()[0].props.fx[0].id;
    rig.open_mixer();
    rig.wait(0.6);
    rig.double_click(rig.strip(0).fx[0].1.center());
    let window = rig.app.fx_window(eq).expect("its window is open");
    // Moved by its bar, somewhere of its own.
    let from = window.bar.center() - vec2(40.0, 0.0);
    rig.drag(from, from + vec2(-60.0, 50.0), NONE);
    let moved = rig.app.fx_window(eq).unwrap().rect;
    assert_ne!(moved.min, window.rect.min);
    rig.key(Key::S, CMD);
    rig.wait(1.5);
    drop(rig);

    let reopened = Rig::open("fx-window-kept", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.fx_windows(), [eq]);
    assert_eq!(reopened.app.fx_window(eq).unwrap().rect.min, moved.min);
}

#[test]
fn the_wheel_scrolls_a_built_in_windows_rows_and_not_only_its_bar() {
    let mut rig = Rig::new("mixer-window-scroll");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "shimmer" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    let fx = rig.tracks()[0].props.fx[0].id;
    let window = rig.app.fx_window(fx).unwrap();
    let params = &window.params;
    assert!(params.list_h > params.list.height(), "more rows than fit: {} in {}", params.list_h, params.list.height());
    let top =
        |rig: &Rig, name: &str| rig.app.fx_window(fx).unwrap().params.rows.iter().find(|(n, _)| *n == name).map(|(_, r)| r.top());
    let at = top(&rig, "modulation").unwrap();
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -40.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.move_to(params.list.center(), NONE);
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
    assert_eq!(top(&rig, "modulation").map(|t| at - t), Some(40.0), "the rows moved with the wheel");
}
