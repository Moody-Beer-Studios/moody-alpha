//! The palette, the keymap and the settings and theme files.

use super::*;
use serde_json::json;

#[test]
fn the_keymap_file_rebinds_keys_and_is_read_again_when_it_changes() {
    let keymap = "[[bind]]\nkey = \"x\"\naction = \"item.split_at_cursor\"\n\n[[bind]]\nkey = \"s\"\naction = \"none\"\n\n\
                  [[bind]]\nkey = \"q\"\naction = \"item.explode\"\n";
    let test = "keymap";
    let mut rig = Rig::open_with_keymap(test, vec![wav("keymap-one.wav"), wav("keymap-two.wav")], Some(keymap));
    assert_eq!(rig.app.keymap_problems(), ["bind 3 (q): there is no action \"item.explode\""]);
    assert_eq!(rig.app.shortcut("item.split_at_cursor").as_deref(), Some("X"));
    rig.stand_at(2.0);
    rig.key(Key::S, NONE);
    assert_eq!(rig.items(0).len(), 1, "S was turned off");
    rig.key(Key::X, NONE);
    assert_eq!(rig.items(0).len(), 2);
    // The built-in keys that the file does not mention still work.
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0).len(), 1);

    std::fs::write(Rig::keymap_path(test), "[[bind]]\nkey = \"shift+k\"\naction = \"track.add\"\nargs = { name = \"Keys\" }\n")
        .unwrap();
    rig.wait(1.0);
    assert_eq!(rig.app.keymap_problems(), [""; 0]);
    rig.key(Key::S, NONE);
    assert_eq!(rig.items(0).len(), 2, "S is back");
    rig.key(Key::K, SHIFT);
    assert_eq!(rig.tracks().last().unwrap().props.name, "Keys");
}

#[test]
fn bars_keep_their_keys() {
    let mut rig = Rig::new("builtin-keys");
    rig.key(Key::CloseBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 2.0);
    // With ⇧ the key types a brace; it is still the bracket key.
    rig.frame(
        vec![Event::Key { key: Key::CloseCurlyBracket, physical_key: None, pressed: true, repeat: false, modifiers: SHIFT }],
        SHIFT,
    );
    assert_eq!(rig.app.session().view().cursor, 10.0);
    rig.key(Key::OpenBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 8.0);
    // ⌘] glides for as long as it is held, and stops when ⌘ is let go.
    rig.frame(
        vec![Event::Key {
            key: Key::CloseBracket,
            physical_key: Some(Key::CloseBracket),
            pressed: true,
            repeat: false,
            modifiers: CMD,
        }],
        CMD,
    );
    rig.frame(vec![], CMD);
    let glided = rig.app.session().view().cursor;
    assert!(glided > 8.0);
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let stopped = rig.app.session().view().cursor;
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.session().view().cursor, stopped);
}

#[test]
fn the_palette_finds_and_runs_actions_and_keeps_typing_to_itself() {
    let mut rig = Rig::new("palette");
    rig.stand_at(2.0);
    assert_eq!(rig.selected(), 1);
    rig.key(Key::K, CMD);
    let listed = rig.app.palette().expect("the palette is open");
    assert!(listed.contains(&"item.glue") && listed.contains(&"transport.toggle_play") && !listed.contains(&"cursor.glide"));
    // What is typed is searched for, not run: `s` does not split and `m` does not mute.
    rig.text("split ms");
    assert_eq!(rig.items(0).len(), 1);
    assert!(!rig.items(0)[0].mute);
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"item.split_at_cursor"));
    // Nor does a click reach the timeline under the palette: it only closes it.
    rig.click(rig.empty_lanes(), NONE);
    assert_eq!(rig.app.palette(), None);
    assert!(rig.app.session().view().cursor < 2.1);
    assert_eq!(rig.selected(), 1);

    rig.key(Key::K, CMD);
    // "split" alone finds several; a word more tells them apart.
    rig.text("split it");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.items(0).len(), 2);
    rig.key(Key::K, CMD);
    // What has nothing to work on comes after what has: with no track selected, muting
    // tracks ranks below muting the selected item.
    rig.text("mute");
    let listed = rig.app.palette().unwrap();
    let place = |id: &str| listed.iter().position(|listed| *listed == id).unwrap();
    assert!(place("item.toggle_mute") < place("track.toggle_mute"));
    // A click on a line runs it.
    let row = rig.app.palette_rows()[place("item.toggle_mute")];
    rig.click(row.center(), NONE);
    assert_eq!(rig.app.palette(), None);
    assert!(rig.items(0).iter().any(|item| item.mute));
    // What was run last leads the list the next time. Escape closes the palette and
    // nothing else: the selection stays.
    rig.key(Key::K, CMD);
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"item.toggle_mute"));
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.palette(), None);
    // The split item leaves only its later piece selected.
    assert_eq!(rig.selected(), 1);
}

#[test]
fn the_palette_asks_for_arguments() {
    let mut rig = Rig::new("palette-options");
    rig.key(Key::K, CMD);
    rig.text("add track");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"track.add"));
    rig.key(Key::Tab, NONE);
    rig.text("Bass");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks().last().unwrap().props.name, "Bass");
    assert_eq!(rig.app.session().undo_title(), Some("Add track"));

    // Actions are found under other names too: "new track" is not in "Add track".
    rig.key(Key::K, CMD);
    rig.text("new track");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"track.add"));
    rig.key(Key::Backspace, CMD);
    rig.text("cut");
    let listed = rig.app.palette().unwrap();
    assert!(listed.contains(&"item.split_at"), "{listed:?}");
    rig.key(Key::Escape, NONE);

    // An action that cannot do without an argument asks for it on Enter, and says what
    // is wrong with what was typed.
    rig.key(Key::K, CMD);
    rig.text("set track gain");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"track.set_gain"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_rows().len(), 1);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_note(), "argument \"db\" is required");
    rig.text("loud");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_note(), "dB must be a number");
    for _ in 0..4 {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("-6");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.tracks().last().unwrap().props.gain_db, -6.0);
}

#[test]
fn the_palette_sends_the_cursor_to_a_bar_or_a_beat_of_one() {
    let mut rig = Rig::new("palette-goto");
    rig.key(Key::K, CMD);
    rig.text("goto");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"cursor.to_bar"));
    rig.key(Key::Enter, NONE);
    rig.text("5.3");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    // 120 bpm in 4/4: bar 5 starts at 8 s, its third beat a second later.
    assert_eq!(rig.app.session().view().cursor, 9.0);

    // A beat the bar does not have is said, and the cursor stays.
    rig.key(Key::K, CMD);
    rig.text("go to bar");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"cursor.to_bar"));
    rig.key(Key::Enter, NONE);
    rig.text("5.9");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.message().contains("bar 5 has 4 beats"), "{}", rig.app.message());
    assert_eq!(rig.app.session().view().cursor, 9.0);
    // "Move cursor to time" is still found by what it takes.
    rig.key(Key::K, CMD);
    rig.text("go to time");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"cursor.set"));
}

/// Every text the open palette draws: none covers another, and each is in the palette
/// whole, not cut by its edge.
fn assert_palette_legible(rig: &Rig, what: &str) {
    let frame = rig.app.palette_rect().expect("the palette is open");
    let texts: Vec<_> = rig.texts().into_iter().filter(|(r, _)| frame.intersects(*r)).collect();
    for (n, (rect, text)) in texts.iter().enumerate() {
        assert!(frame.shrink(4.0).contains_rect(*rect), "{what}: {text:?} at {rect:?} is cut by the palette at {frame:?}");
        for (other, said) in &texts[n + 1..] {
            assert!(!rect.shrink(0.5).intersects(other.shrink(0.5)), "{what}: {text:?} at {rect:?} covers {said:?} at {other:?}");
        }
    }
}

#[test]
fn every_argument_row_can_be_read_whole() {
    let mut rig = Rig::new("palette-legible");
    rig.key(Key::K, CMD);
    let ids: Vec<&str> = rig.app.palette().unwrap();
    rig.key(Key::Escape, NONE);
    let mut settings = 0;
    for id in ids {
        rig.key(Key::K, CMD);
        rig.frame(vec![Event::Text(id.to_string())], NONE);
        let place = rig.app.palette().unwrap().iter().position(|found| *found == id).expect(id);
        for _ in 0..place {
            rig.key(Key::ArrowDown, NONE);
        }
        // A setting asks for its value on Enter, anything else for its options on Tab.
        let setting = id.starts_with("setting.");
        rig.key(if setting { Key::Enter } else { Key::Tab }, NONE);
        settings += setting as usize;
        if !rig.app.palette_rows().is_empty() {
            assert_palette_legible(&rig, id);
        }
        let value = setting.then(|| rig.app.setting(&id["setting.".len()..]).unwrap());
        // An empty value (your name in comments, before you give one) has nothing to show.
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            // The value stays beside the name, on the first line of the row.
            let row = rig.app.palette_rows()[0];
            let texts = rig.texts();
            let at = |said: &str| texts.iter().find(|(r, text)| text == said && row.contains_rect(*r)).map(|(r, _)| *r);
            let (name, shown) = (at("Value").expect(id), at(&value).expect(id));
            assert!((name.center().y - shown.center().y).abs() < 2.0 && shown.left() > name.right(), "{id}: {name:?} {shown:?}");
        }
        rig.key(Key::Escape, NONE);
        rig.key(Key::Escape, NONE);
        assert_eq!(rig.app.palette(), None, "{id}");
    }
    assert!(settings >= 11, "only {settings} settings were looked at");
}

#[test]
fn the_palette_binds_a_key_and_asks_before_taking_one() {
    let test = "palette-bind";
    let mut rig = Rig::new(test);
    rig.key(Key::K, CMD);
    rig.text("pre-roll on or off");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"transport.toggle_pre_roll"));
    rig.key(Key::B, CMD);
    // J is free: it is bound at once, and written to the file. The letter the key types
    // comes with the press and is not for the search.
    let press = Event::Key { key: Key::J, physical_key: Some(Key::J), pressed: true, repeat: false, modifiers: NONE };
    rig.frame(vec![press, Event::Text("j".into())], NONE);
    rig.frame(vec![Event::Key { key: Key::J, physical_key: Some(Key::J), pressed: false, repeat: false, modifiers: NONE }], NONE);
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"transport.toggle_pre_roll"));
    assert_eq!(rig.app.palette_note(), "J is now Pre-roll on or off");
    let file = std::fs::read_to_string(Rig::keymap_path(test)).unwrap();
    assert!(file.ends_with("[[bind]]\nkey = \"j\"\naction = \"transport.toggle_pre_roll\"\n"), "{file}");
    // S splits: it is only taken when it is pressed a second time.
    rig.key(Key::B, CMD);
    rig.key(Key::S, NONE);
    assert_eq!(rig.app.shortcut("item.split_at_cursor").as_deref(), Some("S"));
    rig.key(Key::S, NONE);
    assert_eq!(rig.app.palette_note(), "S is now Pre-roll on or off");
    assert_eq!(rig.app.shortcut("item.split_at_cursor"), None);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.keymap_problems(), [""; 0]);

    rig.stand_at(2.0);
    let bars = rig.app.setting("pre_roll_bars");
    rig.key(Key::S, NONE);
    assert_ne!(rig.app.setting("pre_roll_bars"), bars, "S turns the pre-roll");
    assert_eq!(rig.items(0).len(), 1, "and splits nothing");
    rig.key(Key::J, NONE);
    assert_eq!(rig.app.setting("pre_roll_bars"), bars);
}

#[test]
fn the_settings_file_chooses_the_theme_and_is_read_again_when_it_changes() {
    let test = "settings-theme";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("theme = \"light\"\n"));
    assert_eq!((rig.app.theme_name(), rig.app.theme_token("bg").as_deref()), ("light", Some("#e9e8e4")));
    assert_eq!(rig.app.settings_problems(), [""; 0]);

    rig.write_config(test, "settings.toml", "theme = \"dark\"\nsnap_distance = 20\n");
    assert_eq!((rig.app.theme_name(), rig.app.theme_token("bg").as_deref()), ("dark", Some("#13141a")));
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("20"));
    // Gone again: the defaults return.
    std::fs::remove_file(Rig::home(test).join("settings.toml")).unwrap();
    rig.wait(1.0);
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("8"));
}

#[test]
fn a_bad_setting_is_reported_and_its_default_used() {
    let test = "settings-bad";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("snap_distance = 900\nvolume = 11\ntheme = \"sepia\"\n"));
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("8"));
    assert_eq!(rig.app.settings_problems().len(), 2);
    assert!(rig.app.settings_problems()[0].contains("out of range"), "{:?}", rig.app.settings_problems());
    // A theme that does not exist is the dark one, and says so.
    assert_eq!((rig.app.theme_name(), rig.app.theme_problems().len()), ("dark", 1));
    rig.write_config(test, "settings.toml", "snap_distance = 9\n");
    assert_eq!((rig.app.settings_problems().len(), rig.app.theme_problems().len()), (0, 0));
}

#[test]
fn a_user_theme_overrides_a_token_and_follows_its_file() {
    let test = "settings-user-theme";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("theme = \"mine\"\n"));
    assert_eq!(rig.app.theme_problems().len(), 1, "no file yet");
    rig.write_config(test, "themes/mine.toml", "accent = \"#00ff00\"\n");
    assert_eq!(rig.app.theme_problems(), [""; 0]);
    assert_eq!((rig.app.theme_name(), rig.app.theme_token("accent").as_deref()), ("mine", Some("#00ff00")));
    assert_eq!(rig.app.theme_token("bg").as_deref(), Some("#13141a"));
    rig.write_config(test, "themes/mine.toml", "base = \"light\"\naccent = \"#0000ff\"\nglow = \"#fff\"\n");
    assert_eq!(
        (rig.app.theme_token("accent").as_deref(), rig.app.theme_token("bg").as_deref()),
        (Some("#0000ff"), Some("#e9e8e4"))
    );
    assert_eq!(rig.app.theme_problems().len(), 1);
}

#[test]
fn a_setting_is_changed_from_the_palette_and_written_to_the_file() {
    let test = "settings-palette";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("# my notes\nsnap_distance = 4 # tight\n"));
    rig.key(Key::K, CMD);
    rig.text("snap distance");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"setting.snap_distance"));
    rig.key(Key::Enter, NONE);
    // The field holds the current value; the new one replaces it.
    assert_eq!(rig.app.palette_rows().len(), 1);
    rig.key(Key::Backspace, CMD);
    rig.text("99");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_some() && rig.app.palette_note().contains("out of range"), "{}", rig.app.palette_note());
    rig.key(Key::Backspace, CMD);
    rig.text("12");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("12"));
    let file = std::fs::read_to_string(Rig::home(test).join("settings.toml")).unwrap();
    assert_eq!(file, "# my notes\nsnap_distance = 12 # tight\n");

    // The theme is found by its explanation too, and the toggle writes it, with its
    // documentation, into a file that did not have it.
    rig.key(Key::K, CMD);
    rig.text("colours of the window");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"setting.theme"));
    rig.key(Key::Escape, NONE);
    rig.key(Key::K, CMD);
    rig.text("light theme");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"theme.toggle"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.theme_name(), "light");
    let file = std::fs::read_to_string(Rig::home(test).join("settings.toml")).unwrap();
    assert!(file.contains("snap_distance = 12 # tight\n") && file.ends_with("\ntheme = \"light\"\n"), "{file}");
    assert!(file.contains("# The colours of the window"), "{file}");
    rig.key(Key::K, CMD);
    rig.text("light theme");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.theme_name(), "dark");
}

#[test]
fn settings_change_what_they_are_wired_to() {
    let test = "settings-wired";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("track_height = 100\n"));
    assert_eq!(rig.app.layout().track_h, 100.0);
    rig.write_config(test, "settings.toml", "track_height = 40\n");
    assert_eq!(rig.app.layout().track_h, 40.0);
}

#[test]
fn the_palettes_fields_have_a_caret_that_moves() {
    let mut rig = Rig::new("palette-caret");
    rig.key(Key::K, CMD);
    rig.text("set tmpo");
    assert_eq!(rig.app.palette_field(), Some(("set tmpo", 8)));
    for _ in 0..3 {
        rig.key(Key::ArrowLeft, NONE);
    }
    rig.text("e");
    assert_eq!(rig.app.palette_field(), Some(("set tempo", 6)));
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"tempo.set"));
    rig.key(Key::ArrowLeft, Modifiers { alt: true, ..NONE });
    assert_eq!(rig.app.palette_field().unwrap().1, 4);
    rig.key(Key::ArrowRight, CMD);
    assert_eq!(rig.app.palette_field().unwrap().1, 9);
    rig.key(Key::Home, NONE);
    rig.key(Key::Delete, NONE);
    rig.key(Key::Delete, Modifiers { alt: true, ..NONE });
    assert_eq!(rig.app.palette_field(), Some((" tempo", 0)));
    // Up and down still move through the list; they leave the caret alone.
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(rig.app.palette_field().unwrap().1, 0);

    // The fields of an action's arguments work the same way.
    rig.key(Key::Escape, NONE);
    rig.key(Key::K, CMD);
    rig.text("set tempo");
    rig.key(Key::Enter, NONE);
    rig.text("600");
    rig.key(Key::ArrowLeft, NONE);
    rig.text("1");
    assert_eq!(rig.app.palette_field(), Some(("6010", 3)));
    rig.key(Key::Backspace, CMD);
    rig.text("9");
    assert_eq!(rig.app.palette_field(), Some(("90", 1)));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    // At 90 bpm in 4/4 a bar is 8/3 s.
    rig.key(Key::CloseBracket, NONE);
    assert!((rig.app.session().view().cursor - 8.0 / 3.0).abs() < 1e-6);
}

#[test]
fn enter_still_belongs_to_the_palette_and_to_text_being_edited() {
    let mut rig = Rig::new("stop-return-keys");
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    rig.playhead_to(3.0);
    rig.key(Key::K, CMD);
    rig.text("zoom in");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None, "Enter chose the entry");
    assert!(rig.app.playing());
    // A track name being typed ends with Enter and the transport runs on.
    rig.click(rig.name_of(1), NONE);
    rig.click(rig.name_of(1), NONE);
    rig.text("x");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.renaming().is_none() && rig.app.playing());
    rig.key(Key::Enter, NONE);
    assert!(!rig.app.playing());
}

#[test]
fn a_palette_field_opened_on_a_current_value_has_it_selected_and_the_search_does_not() {
    let mut rig = Rig::open_with_files("palette-selected", vec![], None, Some("track_height = 100\n"));
    rig.key(Key::K, CMD);
    rig.text("track height");
    rig.text("s");
    assert_eq!(rig.app.palette_field(), Some(("track heights", 13)), "the search is typed into, not replaced");
    rig.key(Key::Backspace, NONE);
    // The setting is among what the search finds.
    let at = rig.app.palette().unwrap().iter().position(|id| *id == "setting.track_height").expect("the setting is found");
    for _ in 0..at {
        rig.key(Key::ArrowDown, NONE);
    }
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_field(), Some(("100", 3)));
    rig.text("50");
    assert_eq!(rig.app.palette_field(), Some(("50", 2)), "typing replaces the value it opened with");
    rig.key(Key::Escape, NONE);
    rig.key(Key::Enter, NONE);
    rig.key(Key::ArrowLeft, NONE);
    rig.text("2");
    assert_eq!(rig.app.palette_field(), Some(("2100", 1)), "an arrow key keeps it");
}

#[test]
fn the_wheel_scrolls_a_long_palette_list() {
    let mut rig = Rig::new("palette-wheel");
    rig.key(Key::K, CMD);
    assert_eq!(rig.app.palette_top(), Some(0));
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    let first = rig.app.palette_rows()[0];
    rig.move_to(first.center(), NONE);
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_top(), Some(3));
    let fourth = rig.app.palette().unwrap()[3];
    let rows = rig.app.palette_rows();
    assert!(rig.texts_in(rows[0]).contains(&fourth.to_string()), "{:?}", rig.texts_in(rows[0]));
}

#[test]
fn the_palette_has_a_line_per_fx_that_opens_its_window() {
    let mut rig = Rig::with_tracks("palette-fx", &["vocal", "keys"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.on_track(1, "fx.add", json!({ "kind": "compressor" }));
    let fx = |rig: &Rig, track: usize, n: usize| rig.tracks()[track].props.fx[n].clone();
    let eq = fx(&rig, 0, 1).id.to_string();
    rig.app.session_mut().run("fx.toggle_bypass", json!({ "fx": eq })).unwrap();
    let line = |fx: &moody_model::FxSlot| format!("fxwin:{}", fx.id);

    // Not before something is typed: they would bury the commands.
    rig.key(Key::K, CMD);
    assert!(!rig.app.palette().unwrap().iter().any(|id| id.starts_with("fxwin:")));
    // Part of an fx's name finds it on each track it is on: the same fx twice is two lines.
    rig.text("open compressor");
    let listed = rig.app.palette().unwrap();
    assert_eq!(listed[..2], [line(&fx(&rig, 0, 0)), line(&fx(&rig, 1, 0))]);
    let texts = rig.texts_in(rig.app.palette_rect().unwrap());
    for title in ["Open “Compressor” on palette-fx-vocal", "Open “Compressor” on palette-fx-keys"] {
        assert!(texts.iter().any(|t| t == title), "{title}: {texts:?}");
    }
    rig.key(Key::Escape, NONE);

    // Part of a track's name finds its fx; a bypassed one says so.
    rig.key(Key::K, CMD);
    rig.text("open vocal");
    let listed = rig.app.palette().unwrap();
    assert_eq!(listed[..2], [line(&fx(&rig, 0, 0)), line(&fx(&rig, 0, 1))]);
    let texts = rig.texts_in(rig.app.palette_rect().unwrap());
    assert!(texts.iter().any(|t| t == "Open “EQ” on palette-fx-vocal (bypassed)"), "{texts:?}");
    rig.key(Key::Escape, NONE);

    // Return opens the window of that fx on that track, and nothing else.
    rig.select_no_tracks();
    rig.key(Key::K, CMD);
    rig.text("compressor keys");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&line(&fx(&rig, 1, 0)).as_str()));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.app.fx_windows(), [fx(&rig, 1, 0).id]);
    // Again, the window it already has comes to the front instead of a second one.
    rig.key(Key::K, CMD);
    rig.text("compressor keys");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.fx_windows(), [fx(&rig, 1, 0).id]);
}

#[test]
fn the_highlight_follows_the_pointer_over_the_lines_as_it_does_the_arrows() {
    let mut rig = Rig::with_plugins("palette-hover", true, None);
    rig.key(Key::K, CMD);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_selected(), Some(0));
    let rows = rig.app.palette_rows();
    rig.move_to(rows[2].center(), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_selected(), Some(2), "the line under the pointer");
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(rig.app.palette_selected(), Some(3), "the arrows go on from there");
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_selected(), Some(3), "a pointer that has not moved leaves the highlight");
    // A list of choices, as adding an fx or an instrument opens: Enter takes the line pointed at.
    rig.key(Key::Escape, NONE);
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
        ]
    );
    let rows = rig.app.palette_rows();
    rig.move_to(rows[9].center() + vec2(0.0, 1.0), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette_selected(), Some(9));
    rig.key(Key::Enter, NONE);
    let tracks = rig.tracks();
    let last = tracks.last().unwrap();
    assert!(last.takes_midi() && last.props.fx.is_empty(), "the track with no instrument: {:?}", last.props.name);
}

/// Selects the first item of `row` and names the tracks as given, top to bottom.
fn name_tracks_and_select(rig: &mut Rig, names: &[&str], row: usize) {
    for (n, name) in names.iter().enumerate() {
        rig.click(rig.header(n, 0.5), NONE);
        rig.app.session_mut().run("track.rename", json!({ "name": name })).unwrap();
    }
    let item = rig.items(row)[0].id;
    let selection = &mut rig.app.session_mut().view_mut().selection;
    selection.items.clear();
    selection.items.insert(item);
    rig.frame(vec![], NONE);
}

#[test]
fn align_timing_offers_the_tracks_to_follow_by_name() {
    let mut rig = Rig::with_tracks("align-guide", &["a", "b", "c"]);
    name_tracks_and_select(&mut rig, &["EZDrummer 3", "Guitar", "Bass"], 1);
    rig.key(Key::K, CMD);
    rig.text("align timing");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"item.align_to_track"));
    rig.key(Key::Enter, NONE);
    // The guide is chosen from the tracks; the one holding the take comes last.
    assert_eq!(rig.app.palette_choices().unwrap(), ["EZDrummer 3", "Bass", "Guitar"]);
    assert!(rig.app.palette_notes().unwrap()[2].contains("selected"));
    rig.text("ezd");
    assert_eq!(rig.app.palette_choices().unwrap(), ["EZDrummer 3"]);
    // Tab sets the other options, with the guide filled in by its name.
    rig.key(Key::Tab, NONE);
    let frame = rig.app.palette_rect().unwrap();
    let texts = rig.texts_in(frame);
    for said in ["Guide track", "EZDrummer 3", "Move up to", "Pull each hit", "Pull at most", "500", "yes", "20"] {
        assert!(texts.iter().any(|t| t == said), "{said:?} is not in {texts:?}");
    }
    assert!(!texts.iter().any(|t| t.contains("max_shift")), "{texts:?}");
    assert_palette_legible(&rig, "align options");
    rig.key(Key::Escape, NONE);
    rig.key(Key::Escape, NONE);

    // Typed into the field, a name is completed: Tab takes it, Enter runs with it.
    rig.key(Key::K, CMD);
    rig.text("align timing");
    rig.key(Key::Tab, NONE);
    rig.text("ez");
    assert_eq!(rig.app.palette_field().unwrap().0, "ez");
    let frame = rig.app.palette_rect().unwrap();
    assert!(rig.texts_in(frame).iter().any(|t| t == "Drummer 3"), "the rest of the name is shown");
    rig.key(Key::Tab, NONE);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(rig.app.palette_field().unwrap().0, "EZDrummer 3");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None, "{}", rig.app.message());
    assert!(!rig.app.message().contains("no track named"), "{}", rig.app.message());
}
