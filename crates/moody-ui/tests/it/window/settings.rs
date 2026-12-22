//! The settings window (A-13): the settings in their sections, the audio devices, the keys
//! and the project's own settings, over the files, the engine and the document that hold
//! them.

use super::*;
use moody_engine::SimSpec;
use moody_ui::SettingsRow;

/// The line of the open settings window for a setting or an action, which must be in sight.
fn row(rig: &Rig, id: &str) -> SettingsRow {
    rig.settings_row(id)
}

/// Everything the window lists, in its order.
fn found(rig: &Rig) -> Vec<&'static str> {
    rig.app.settings_layout().expect("the settings window is open").found.iter().map(|(_, id)| *id).collect()
}

/// What the window lists of the place called `place`.
fn found_in(rig: &Rig, place: &str) -> Vec<&'static str> {
    let found = &rig.app.settings_layout().expect("the settings window is open").found;
    found.iter().filter(|(at, _)| at.name() == place).map(|(_, id)| *id).collect()
}

/// The place the window shows, or the highlight is in.
fn place(rig: &Rig) -> &'static str {
    rig.app.settings_layout().expect("the settings window is open").place.name()
}

/// A click on a place in the column at the left.
fn show(rig: &mut Rig, place: &str) {
    rig.settings_show(place);
}

/// The headings in sight, as their places are called.
fn heads(rig: &Rig) -> Vec<&'static str> {
    rig.app.settings_layout().unwrap().heads.iter().map(|(place, _)| place.name()).collect()
}

/// Opens the list of a line and clicks the choice that reads `title`.
fn choose(rig: &mut Rig, id: &str, title: &str) {
    rig.settings_choose(id, title);
}

/// The titles of the open list of choices.
fn offered(rig: &Rig) -> Vec<String> {
    rig.app.settings_layout().unwrap().menu.iter().map(|(_, said)| said.clone()).collect()
}

/// What the window draws inside its frame.
fn drawn(rig: &Rig) -> Vec<String> {
    rig.texts_in(rig.app.settings_layout().unwrap().frame)
}

/// What the line of a setting or an action draws, in the order of the alphabet: the order
/// they are drawn in is not what is checked.
fn line(rig: &Rig, id: &str) -> Vec<String> {
    let mut texts = rig.texts_in(row(rig, id).rect);
    texts.sort();
    texts
}

fn sorted(texts: &[&str]) -> Vec<String> {
    let mut texts: Vec<String> = texts.iter().map(|text| text.to_string()).collect();
    texts.sort();
    texts
}

/// A key pressed to be bound: it arrives with the letter it types.
fn press_to_bind(rig: &mut Rig, key: Key, letter: &str) {
    let event = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: NONE };
    rig.frame(vec![event(true), Event::Text(letter.into())], NONE);
    rig.frame(vec![event(false)], NONE);
}

fn file(test: &str, name: &str) -> String {
    std::fs::read_to_string(Rig::home(test).join(name)).unwrap()
}

#[test]
fn command_comma_opens_the_settings_window_on_every_setting_and_escape_closes_it() {
    let test = "settings-window-open";
    let mut rig = Rig::open_with_files(test, vec![wav("settings-window-open.wav")], None, Some("snap_distance = 12\n"));
    assert_eq!(rig.app.shortcut("settings.open").as_deref(), Some(keys("⌘,").as_str()));
    rig.key(Key::Comma, CMD);
    // Every setting is in one of the sections, which a walk through them with Tab shows.
    assert_eq!((place(&rig), found(&rig)), ("Appearance", vec!["theme", "track_height"]));
    let mut listed = Vec::new();
    while matches!(rig.app.settings_layout().unwrap().place, moody_ui::Place::Section(_)) {
        listed.extend(found(&rig));
        rig.key(Key::Tab, NONE);
    }
    // Updates also says the version and the last look, which are not settings.
    let told = ["updates.version", "updates.last"];
    assert!(
        listed.len() >= 11 && listed.iter().filter(|key| !told.contains(key)).all(|key| rig.app.setting(key).is_some()),
        "{listed:?}"
    );
    assert_eq!(place(&rig), "Assistant");
    show(&mut rig, "Timeline");
    // Its name, its key, its explanation, its value and what the default would be.
    let explanation = "How near in points an item edge or the playhead must be to pull a drag onto it";
    assert_eq!(
        line(&rig, "snap_distance"),
        sorted(&["Snap distance", "snap_distance", "default: 8", "Reset", "12", explanation])
    );
    assert!(row(&rig, "snap_distance").changed && !row(&rig, "crossfade_max").changed);
    assert!(
        ["Crossfade maximum", "crossfade_max", "0.05"].iter().all(|text| line(&rig, "crossfade_max").contains(&text.to_string()))
    );
    // The search has the focus: what is typed is searched for and runs nothing.
    assert_eq!(rig.app.settings_field(), Some(("", false)));
    rig.text("sm");
    assert_eq!(rig.app.settings_field(), Some(("sm", false)));
    assert!(!rig.items(0)[0].mute && rig.items(0).len() == 1);
    // Nor does a click reach the timeline under it.
    let cursor = rig.cursor();
    rig.click(rig.app.settings_layout().unwrap().frame.center(), NONE);
    assert!(rig.app.settings_layout().is_some() && rig.cursor() == cursor && rig.selected() == 0);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.settings_layout().is_none());
    // The palette lists it, and a click beside it closes it as it does the palette.
    rig.key(Key::K, CMD);
    assert!(rig.app.palette().unwrap().contains(&"settings.open"));
    rig.text("settings window");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none() && rig.app.settings_layout().is_some());
    rig.click(rig.empty_lanes(), NONE);
    assert!(rig.app.settings_layout().is_none() && rig.cursor() == cursor);
}

#[test]
fn a_search_finds_settings_by_name_and_by_their_explanation() {
    let mut rig = Rig::open_with_files("settings-window-search", vec![], None, None);
    rig.key(Key::Comma, CMD);
    rig.text("roll");
    assert_eq!(found_in(&rig, "Recording"), ["pre_roll_bars", "post_roll"]);
    assert_eq!(found(&rig)[..2], ["pre_roll_bars", "post_roll"]);
    let count = format!("{} found", found(&rig).len());
    assert!(drawn(&rig).contains(&count), "{:?}", drawn(&rig));
    rig.key(Key::Backspace, CMD);
    rig.text("colours of the window");
    assert_eq!(found(&rig), ["theme"]);
    rig.key(Key::Backspace, CMD);
    rig.text("qqq");
    assert_eq!(found(&rig), [""; 0]);
    assert!(drawn(&rig).contains(&"Nothing matches".to_string()));
    // The same search, of the actions and their keys.
    rig.key(Key::Backspace, CMD);
    show(&mut rig, "Keys");
    assert!(place(&rig) == "Keys" && found(&rig).len() > 100);
    rig.text("cmd+s");
    assert_eq!(found_in(&rig, "Keys").first(), Some(&"project.save"));
}

#[test]
fn the_search_of_the_settings_window_wants_every_word_as_it_is_typed_and_ranks_names_first() {
    let mut rig = Rig::with_devices("settings-window-strict", vec![], vec![SimSpec::new("Speakers", 2, 2)]);
    rig.key(Key::Comma, CMD);
    rig.text("rate");
    // The letters in a row, not scattered: "Group tracks recorded together" has them
    // only apart, "Move tempo change" not at all.
    assert_eq!(found_in(&rig, "Recording"), [""; 0]);
    assert_eq!(found_in(&rig, "Audio"), ["audio.rate", "audio.latency"], "its name, then its explanation: \"at this rate\"");
    // A name before another name of an action ("sample rate", of Audio devices…).
    assert_eq!(found_in(&rig, "Keys"), ["audio.set_rate", "project.set_rate", "item.adjust_rate", "audio.panel"]);
    assert_eq!(found_in(&rig, "Project"), ["project.rate"]);
    assert_eq!(found(&rig).len(), 7);
    // Inside a word of an explanation it is not found: "calibrate" is not a rate.
    assert!(!found(&rig).contains(&"audio.measure_latency") && !found(&rig).contains(&"tempo.move"));

    // Two words: both, in any order, each where it stands.
    rig.key(Key::Backspace, CMD);
    rig.text("rate sample");
    assert_eq!(found(&rig), ["audio.rate", "audio.set_rate", "project.set_rate", "audio.panel", "project.rate"]);
    rig.key(Key::Backspace, CMD);
    rig.text("buffer size");
    assert_eq!(found(&rig), ["audio.buffer", "audio.set_buffer", "audio.panel"]);
    rig.key(Key::Backspace, CMD);
    rig.text("rate qqq");
    assert_eq!(found(&rig), [""; 0]);

    // The start of a word of the name, then elsewhere in it, then the id, then the rest.
    rig.key(Key::Backspace, CMD);
    rig.text("roll");
    let keys = found_in(&rig, "Keys");
    // The controller actions and Scroll have "roll" inside a word of their names: they come between.
    let named = ["track.name_controller", "editor.rename_lane", "view.scroll"];
    let keys: Vec<&str> = keys.into_iter().filter(|k| !k.starts_with("control.") && !named.contains(k)).collect();
    assert_eq!(keys[..2], ["transport.toggle_pre_roll", "view.toggle_editor"], "pre-roll, then the piano roll by another name");
    assert_eq!(found_in(&rig, "Recording"), ["pre_roll_bars", "post_roll"]);
    rig.key(Key::Backspace, CMD);
    rig.text("mute");
    let keys = found_in(&rig, "Keys");
    let at = |id: &str| keys.iter().position(|key| *key == id).unwrap_or_else(|| panic!("{id} is not found: {keys:?}"));
    assert!(at("item.toggle_mute") < at("lanes.clean_up"), "a name before another name: {keys:?}");
    // The palette still finds by letters in their order.
    rig.key(Key::Backspace, CMD);
    rig.text("sic");
    assert!(!found(&rig).contains(&"item.split_at_cursor"));
    rig.key(Key::Escape, NONE);
    rig.key(Key::K, CMD);
    rig.text("sic");
    assert!(rig.app.palette().unwrap().contains(&"item.split_at_cursor"));
}

#[test]
fn a_setting_is_changed_in_place_written_to_the_file_and_applied_at_once() {
    let test = "settings-window-change";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("# my notes\nsnap_distance = 4 # tight\n"));
    rig.key(Key::Comma, CMD);
    rig.text("snap dist");
    assert_eq!(found(&rig).first(), Some(&"snap_distance"));
    // The field opens on the value, all of it selected: what is typed replaces it.
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.settings_field(), Some(("4", true)));
    rig.text("99");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.settings_note().contains("out of range"), "{}", rig.app.settings_note());
    assert_eq!((rig.app.settings_field(), rig.app.setting("snap_distance").as_deref()), (Some(("99", false)), Some("4")));
    rig.key(Key::Backspace, CMD);
    rig.text("12");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("12"));
    assert_eq!(file(test, "settings.toml"), "# my notes\nsnap_distance = 12 # tight\n");
    assert_eq!((row(&rig, "snap_distance").value.as_str(), rig.app.settings_field()), ("12", Some(("snap dist", false))));

    // A setting of a few values is a click on the one wanted; Enter takes the next.
    rig.key(Key::Backspace, CMD);
    rig.text("input monitoring");
    let choices = row(&rig, "monitoring").choices;
    assert_eq!(choices.iter().map(|(_, choice)| *choice).collect::<Vec<_>>(), ["tape", "always"]);
    rig.click(choices[1].0.center(), NONE);
    assert_eq!(rig.app.setting("monitoring").as_deref(), Some("always"));
    assert!(file(test, "settings.toml").ends_with("\nmonitoring = \"always\"\n"), "{}", file(test, "settings.toml"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.setting("monitoring").as_deref(), Some("tape"));

    // A click on a field opens it; the window is in the new theme the moment it is kept.
    rig.key(Key::Backspace, CMD);
    rig.click(row(&rig, "theme").control.center(), NONE);
    assert_eq!(rig.app.settings_field(), Some(("dark", true)));
    rig.text("light");
    rig.key(Key::Enter, NONE);
    assert_eq!((rig.app.theme_name(), rig.app.theme_token("bg").as_deref()), ("light", Some("#e9e8e4")));
    // Escape leaves a field without keeping what was typed, and only then closes.
    show(&mut rig, "Files");
    rig.click(row(&rig, "autosave_delay").control.center(), NONE);
    rig.text("30");
    rig.key(Key::Escape, NONE);
    assert_eq!((rig.app.setting("autosave_delay").as_deref(), rig.app.settings_field()), (Some("1"), Some(("", false))));
    rig.key(Key::Escape, NONE);
    assert!(rig.app.settings_layout().is_none());
}

#[test]
fn a_changed_setting_is_put_back_to_its_default() {
    let test = "settings-window-reset";
    let mut rig = Rig::open_with_files(test, vec![], None, Some("snap_distance = 12 # wide\ncrossfade_max = 0.2\n"));
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Timeline");
    let snap = row(&rig, "snap_distance");
    assert!(snap.changed && row(&rig, "automation_follows_items").reset.is_none());
    rig.click(snap.reset.expect("a changed setting can be put back").center(), NONE);
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("8"));
    let snap = row(&rig, "snap_distance");
    assert!(!snap.changed && snap.reset.is_none() && snap.value == "8");
    assert_eq!(file(test, "settings.toml"), "snap_distance = 8 # wide\ncrossfade_max = 0.2\n");
    // From the keyboard: the highlighted line, with ⌘R.
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::R, CMD);
    assert_eq!(rig.app.setting("crossfade_max").as_deref(), Some("0.05"));
    assert_eq!(rig.app.settings_field(), Some(("", false)), "⌘R is not typed into the search");
}

#[test]
fn a_key_is_bound_in_the_settings_window_and_one_in_use_is_only_taken_when_pressed_again() {
    let test = "settings-window-bind";
    let mut rig = Rig::new(test);
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Keys");
    rig.text("pre-roll on or off");
    assert_eq!(found_in(&rig, "Keys").first(), Some(&"transport.toggle_pre_roll"));
    rig.key(Key::Enter, NONE);
    assert!(drawn(&rig).contains(&"press a key".to_string()), "{:?}", drawn(&rig));
    // J is free: it is bound at once and written to the file; its letter is not searched for.
    press_to_bind(&mut rig, Key::J, "j");
    assert_eq!(rig.app.settings_note(), "J is now Pre-roll on or off");
    assert!(file(test, "keymap.toml").ends_with("[[bind]]\nkey = \"j\"\naction = \"transport.toggle_pre_roll\"\n"));
    assert_eq!(
        (rig.app.settings_field(), row(&rig, "transport.toggle_pre_roll").value.as_str()),
        (Some(("pre-roll on or off", false)), "J")
    );
    assert!(row(&rig, "transport.toggle_pre_roll").changed);
    // S splits: that is said, and S is only taken when it is pressed a second time.
    rig.click(row(&rig, "transport.toggle_pre_roll").control.center(), NONE);
    press_to_bind(&mut rig, Key::S, "s");
    assert!(
        rig.app.settings_note().starts_with("S is Split items at cursor and, in the editor, Split notes. Press it again"),
        "{}",
        rig.app.settings_note()
    );
    assert!(drawn(&rig).iter().any(|text| text.starts_with("S is Split items at cursor and")), "{:?}", drawn(&rig));
    assert_eq!(rig.app.shortcut("item.split_at_cursor").as_deref(), Some("S"));
    press_to_bind(&mut rig, Key::S, "s");
    assert_eq!(rig.app.settings_note(), "S is now Pre-roll on or off");
    assert_eq!(rig.app.shortcut("item.split_at_cursor"), None);
    assert_eq!(rig.app.keymap_problems(), [""; 0]);
    // Escape ends the wait for a key without closing the window.
    rig.key(Key::Enter, NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.settings_layout().is_some());
    rig.key(Key::Escape, NONE);
    assert!(rig.app.settings_layout().is_none());

    rig.stand_at(2.0);
    let bars = rig.app.setting("pre_roll_bars");
    rig.key(Key::S, NONE);
    assert_ne!(rig.app.setting("pre_roll_bars"), bars, "S turns the pre-roll");
    assert_eq!(rig.items(0).len(), 1, "and splits nothing");
    rig.key(Key::J, NONE);
    assert_eq!(rig.app.setting("pre_roll_bars"), bars);
}

#[test]
fn a_key_is_taken_away_and_put_back_from_the_settings_window() {
    let test = "settings-window-unbind";
    let kept = "# mine\n[[bind]]\nkey = \"k\"\naction = \"item.toggle_mute\"\n";
    let keymap = &format!("{kept}\n[[bind]]\nkey = \"x\" # handy\naction = \"item.glue\"\n");
    let mut rig = Rig::open_with_keymap(test, vec![], Some(keymap));
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Keys");
    rig.text("split items at cursor");
    let split = row(&rig, "item.split_at_cursor");
    assert!(split.value == "S" && !split.changed && split.reset.is_none());
    // A built-in key is turned off in the file.
    rig.click(split.remove.expect("an action with a key can lose it").center(), NONE);
    assert_eq!(rig.app.settings_note(), "S no longer runs Split items at cursor");
    assert_eq!(rig.app.shortcut("item.split_at_cursor"), None);
    assert_eq!(file(test, "keymap.toml"), format!("{keymap}\n[[bind]]\nkey = \"s\"\naction = \"none\"\n"));
    let split = row(&rig, "item.split_at_cursor");
    assert!(split.value.is_empty() && split.changed && split.remove.is_none());
    assert_eq!(
        line(&rig, "item.split_at_cursor"),
        sorted(&["Split items at cursor", "item.split_at_cursor", "default: S", "Reset", "no key"])
    );
    rig.click(split.reset.unwrap().center(), NONE);
    assert_eq!(rig.app.settings_note(), "Split items at cursor is S again");
    assert_eq!(
        (rig.app.shortcut("item.split_at_cursor").as_deref(), file(test, "keymap.toml").as_str()),
        (Some("S"), keymap.as_str())
    );

    // A key of the file goes with its line, and the built-in one is the action's again.
    rig.key(Key::Backspace, CMD);
    rig.text("glue items");
    assert_eq!((found_in(&rig, "Keys").first(), row(&rig, "item.glue").value.as_str()), (Some(&"item.glue"), "X"));
    rig.key(Key::U, CMD);
    assert_eq!(rig.app.settings_note(), "X no longer runs Glue items; G still does");
    assert_eq!(file(test, "keymap.toml"), kept);
    assert_eq!((rig.app.settings_field(), rig.app.keymap_problems().len()), (Some(("glue items", false)), 0));
}

#[test]
fn a_change_made_in_the_files_shows_in_the_open_settings_window() {
    let test = "settings-window-files";
    let mut rig = Rig::open_with_files(test, vec![], None, None);
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Timeline");
    assert!(!row(&rig, "snap_distance").changed && rig.app.settings_layout().unwrap().problems.is_empty());
    rig.write_config(test, "settings.toml", "snap_distance = 20\nglow = 1\n");
    let snap = row(&rig, "snap_distance");
    assert!(snap.changed && snap.value == "20" && snap.reset.is_some());
    // What is wrong with the file is said in the window.
    let problem = "settings.toml: \"glow\" is not a setting (the palette lists them all under Setting)";
    assert_eq!(rig.app.settings_layout().unwrap().problems, [problem]);
    assert!(drawn(&rig).contains(&problem.to_string()), "{:?}", drawn(&rig));

    show(&mut rig, "Keys");
    rig.text("mute items");
    assert_eq!(row(&rig, "item.toggle_mute").value, "M");
    rig.write_config(test, "keymap.toml", "[[bind]]\nkey = \"shift+u\"\naction = \"item.toggle_mute\"\n\n[[bind]]\nkey = 3\n");
    let mute = row(&rig, "item.toggle_mute");
    assert!(mute.changed && mute.value == keys("⇧U"), "{mute:?}");
    let problems = &rig.app.settings_layout().unwrap().problems;
    assert!(problems.len() == 2 && problems[0].starts_with("keymap.toml: bind 2"), "{problems:?}");
}

#[test]
fn a_list_longer_than_the_settings_window_scrolls_by_points_and_keeps_the_highlight_in_sight() {
    let mut rig = Rig::new("settings-window-scroll");
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Keys");
    // The lines in sight, each only as much of it as is in sight: all that can be clicked.
    let rows = |rig: &Rig| {
        let layout = rig.app.settings_layout().unwrap();
        assert!(layout.rows.len() < layout.found.len());
        assert!(layout.rows.iter().all(|row| layout.frame.contains_rect(row.rect)), "a line is clickable out of sight");
        layout.rows.clone()
    };
    let shown = rows(&rig);
    assert_eq!(shown[0].index, 0);
    // Most lines are an action's, of one height; REAPER's at the top say more.
    let line_h = shown[shown.len() / 2].rect.height();
    let last = shown.iter().rev().find(|row| row.rect.height() > line_h - 0.5).unwrap().index;
    // The highlight walks out of sight: the list follows it, as little as shows it whole at
    // the foot.
    for _ in 0..=last {
        rig.key(Key::ArrowDown, NONE);
    }
    let shown = rows(&rig);
    let foot = shown.last().unwrap();
    assert_eq!(foot.index, last + 1, "the highlighted line is the last in sight");
    assert!((foot.rect.height() - line_h).abs() < 0.5, "and whole: {:?}", foot.rect);
    // The wheel moves it on by as much as it turned: a line at the top is cut.
    let frame = rig.app.settings_layout().unwrap().frame;
    let event = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -310.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![Event::PointerMoved(frame.center()), event], NONE);
    let shown = rows(&rig);
    // Past REAPER's three lines, which are taller, and into the actions'.
    assert!(shown[0].index > 2, "{}", shown[0].index);
    assert!(shown.iter().any(|row| row.rect.height() < line_h - 0.5), "no line is cut by an edge");
    let scroll_y = rig.app.layout().scroll_y;
    assert_eq!(scroll_y, 0.0, "the timeline under the window does not scroll");
}

#[test]
fn the_places_are_listed_at_the_left_and_a_click_or_tab_shows_one_under_its_heading() {
    let mut rig = Rig::new("settings-window-places");
    rig.key(Key::Comma, CMD);
    let layout = rig.app.settings_layout().unwrap().clone();
    let names: Vec<&str> = layout.places.iter().map(|tab| tab.place.name()).collect();
    assert_eq!(
        names,
        [
            "Appearance",
            "Timeline",
            "Playback",
            "Recording",
            "Trackpad",
            "Plug-ins",
            "Files",
            "Comments",
            "Reports",
            "Updates",
            "Assistant",
            "Audio",
            "Keys",
            "Project"
        ]
    );
    // Each is drawn where it is clicked, one under the other, left of the list.
    for (tab, name) in layout.places.iter().zip(&names) {
        assert!(rig.texts_in(tab.rect).contains(&name.to_string()), "{name}");
        assert!(layout.frame.contains_rect(tab.rect) && tab.rect.right() < layout.rows[0].rect.left());
    }
    assert!(layout.places.windows(2).all(|pair| pair[0].rect.bottom() <= pair[1].rect.top()));
    // The first shows, under its heading, which says where it is kept.
    assert_eq!((place(&rig), heads(&rig)), ("Appearance", vec!["Appearance"]));
    let heading = rig.texts_in(layout.heads[0].1);
    assert!(
        ["Appearance", "Yours, in every project: kept in settings.toml"].iter().all(|said| heading.contains(&said.to_string()))
    );
    assert!(layout.heads[0].1.bottom() <= layout.rows[0].rect.top());

    show(&mut rig, "Recording");
    assert_eq!((place(&rig), heads(&rig)), ("Recording", vec!["Recording"]));
    assert_eq!(found(&rig), ["arm_selected", "pre_roll_bars", "post_roll", "monitoring", "capture_minutes"]);
    show(&mut rig, "Keys");
    assert!(found(&rig).contains(&"item.split_at_cursor") && rig.app.setting(found(&rig)[0]).is_none());
    // Tab goes on to the next place and round to the first, shift+Tab back.
    rig.key(Key::Tab, NONE);
    assert_eq!((place(&rig), found(&rig)[..2].to_vec()), ("Project", vec!["project.name", "project.folder"]));
    rig.key(Key::Tab, NONE);
    assert_eq!(place(&rig), "Appearance");
    rig.key(Key::Tab, SHIFT);
    rig.key(Key::Tab, SHIFT);
    assert_eq!(place(&rig), "Keys");
    assert_eq!(rig.app.settings_field(), Some(("", false)), "Tab is not typed into the search");
}

#[test]
fn a_search_shows_what_it_finds_in_every_place_under_their_headings() {
    let mut rig = Rig::with_devices("settings-window-across", vec![], vec![SimSpec::new("Speakers", 2, 2)]);
    rig.key(Key::Comma, CMD);
    rig.text("sample rate");
    // A sample rate is the machine's and the project's, and an action with a key.
    assert_eq!(found_in(&rig, "Audio"), ["audio.rate"]);
    assert_eq!(found_in(&rig, "Project"), ["project.rate"]);
    assert!(found_in(&rig, "Keys").contains(&"audio.set_rate"), "{:?}", found_in(&rig, "Keys"));
    assert_eq!(heads(&rig)[..2], ["Audio", "Keys"]);
    // Each heading stands over the lines of its place.
    let layout = rig.app.settings_layout().unwrap().clone();
    let (audio, keys) = (layout.heads[0].1, layout.heads[1].1);
    let line = row(&rig, "audio.rate").rect;
    assert!(audio.bottom() <= line.top() && line.bottom() <= keys.top());
    assert!(layout.rows.iter().filter(|row| row.place.name() == "Keys").all(|row| row.rect.top() >= keys.bottom()));
    // The column says where the matches are, and how many.
    let counts: Vec<(&str, usize)> = layout.places.iter().map(|tab| (tab.place.name(), tab.found.unwrap())).collect();
    let none = |name| (name, 0);
    let before = [
        "Appearance",
        "Timeline",
        "Playback",
        "Recording",
        "Trackpad",
        "Plug-ins",
        "Files",
        "Comments",
        "Reports",
        "Updates",
        "Assistant",
    ]
    .map(none);
    assert_eq!(counts[..12], [&before[..], &[("Audio", 1)]].concat());
    assert_eq!(counts[13], ("Project", 1));
    assert_eq!(rig.texts_in(layout.place_rect("Audio").unwrap()), ["Audio", "1"]);
    assert_eq!(rig.texts_in(layout.place_rect("Files").unwrap()), ["Files"]);
    // A click on a place, or Tab, moves the highlight to what was found there; the
    // search stays.
    assert_eq!(place(&rig), "Audio");
    show(&mut rig, "Project");
    assert_eq!((place(&rig), rig.app.settings_field()), ("Project", Some(("sample rate", false))));
    assert!(heads(&rig).contains(&"Project") && row(&rig, "project.rate").value == "As the audio files");
    rig.key(Key::Tab, NONE);
    assert_eq!(place(&rig), "Audio");
    show(&mut rig, "Files");
    assert_eq!((place(&rig), rig.app.settings_note()), ("Audio", "Nothing in Files matches"));
    // The name of a place finds all of it.
    rig.key(Key::Backspace, CMD);
    rig.text("audio");
    assert_eq!(found_in(&rig, "Audio").len(), 13);
    // Without the search the place that was shown is shown again.
    rig.key(Key::Backspace, CMD);
    assert_eq!((place(&rig), heads(&rig)), ("Appearance", vec!["Appearance"]));
}

#[test]
fn the_audio_place_chooses_the_devices_as_the_commands_do_and_this_machine_remembers_them() {
    let test = "settings-window-audio";
    let devices = vec![SimSpec::new("Speakers", 2, 2), SimSpec::new("Quad", 4, 2), SimSpec::new("Helix", 8, 8)];
    let mut rig = Rig::with_devices(test, vec![], devices);
    // With no armed track, so that the input stays closed.
    rig.app.empty_idea();
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Audio");
    let devices =
        ["audio.output", "audio.input", "audio.rate", "audio.buffer", "audio.latency", "audio.midi_inputs", "audio.midi_outputs"];
    assert_eq!(found(&rig)[..4], ["audio.now.output", "audio.now.load", "audio.now.input", "audio.now.window"]);
    assert_eq!(found(&rig)[4..11], devices);
    assert_eq!(found(&rig)[11..], ["audio.render_ahead", "audio.when_stopped"], "then how playback renders ahead");
    // The heading says whose these are.
    let heading = rig.texts_in(rig.app.settings_layout().unwrap().heads[0].1);
    assert_eq!(heading, ["Audio", "This machine's, in every project: kept in settings.json, apart from your settings"]);
    let output = row(&rig, "audio.output");
    assert!(output.value == "System default" && !output.changed);
    assert!(row(&rig, "audio.now.output").value.starts_with("Speakers · 48 kHz · 2 outputs"));

    // The list is the palette's for the command, and a click on a device takes it.
    rig.click(output.control.center(), NONE);
    assert_eq!(offered(&rig), ["System default", "Speakers", "Quad", "Helix"]);
    rig.key(Key::Escape, NONE);
    assert!(offered(&rig).is_empty() && rig.app.settings_layout().is_some(), "Escape closes the list, not the window");
    choose(&mut rig, "audio.output", "Helix");
    assert_eq!(rig.app.output_device_in_use(), Some(("Helix".into(), 8)));
    let output = row(&rig, "audio.output");
    assert!(output.value == "Helix" && output.changed && output.reset.is_some());
    assert!(row(&rig, "audio.now.output").value.starts_with("Helix · 48 kHz · 8 outputs"));
    choose(&mut rig, "audio.input", "Quad");
    choose(&mut rig, "audio.rate", "48 kHz");
    // From the keyboard: Enter opens the list of the highlighted line, the arrows move in
    // it and Enter takes one; what is typed meanwhile is not searched for.
    let buffer = row(&rig, "audio.buffer");
    rig.click(pos2(buffer.rect.left() + 40.0, buffer.control.center().y), NONE);
    rig.key(Key::Enter, NONE);
    assert_eq!(offered(&rig)[..3], ["The device's own", "32 frames", "64 frames"]);
    for _ in 0..5 {
        rig.key(Key::ArrowDown, NONE);
    }
    rig.text("x");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.settings_field(), Some(("", false)));
    let chosen = rig.app.devices_chosen();
    assert_eq!(
        (chosen.output.as_deref(), chosen.input.as_deref(), chosen.rate, chosen.buffer),
        (Some("Helix"), Some("Quad"), Some(48_000), Some(512))
    );
    assert_eq!((row(&rig, "audio.rate").value.as_str(), row(&rig, "audio.buffer").value.as_str()), ("48 kHz", "512 frames"));

    // It is in this machine's file, as the command leaves it, and not in the settings.
    let kept: serde_json::Value = serde_json::from_str(&file(test, "settings.json")).unwrap();
    assert_eq!(kept["devices"], serde_json::json!({ "output": "Helix", "input": "Quad", "rate": 48000, "buffer": 512 }));
    assert_eq!(kept["per_device"]["Helix"], serde_json::json!({ "rate": 48000, "buffer": 512 }));
    assert!(!Rig::home(test).join("settings.toml").exists());

    // Reset puts the system's default back, which comes with its own rate and buffer.
    rig.click(row(&rig, "audio.output").reset.unwrap().center(), NONE);
    assert_eq!(rig.app.output_device_in_use(), Some(("Speakers".into(), 2)));
    assert_eq!((rig.app.devices_chosen().output, rig.app.devices_chosen().buffer), (None, None));
    assert!(row(&rig, "audio.output").reset.is_none() && row(&rig, "audio.buffer").value == "Device's own");
    // The latency is said, with the button that measures it.
    assert!(
        ["Measure", "Round-trip latency", "input not open"]
            .iter()
            .all(|said| line(&rig, "audio.latency").contains(&said.to_string()))
    );
    assert_eq!(row(&rig, "audio.latency").value, "input not open");
}

#[test]
fn a_project_setting_changed_in_the_window_is_one_undo_step_and_is_saved_with_the_project() {
    let mut rig = Rig::new("settings-window-project");
    rig.wait(1.5);
    let store = rig.app.store().expect("the idea is saved").clone();
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Project");
    assert_eq!(found(&rig), ["project.name", "project.folder", "project.history", "project.rate", "project.master"]);
    let heading = rig.texts_in(rig.app.settings_layout().unwrap().heads[0].1);
    assert_eq!(heading, ["Project", "The open project's: saved with it, and every change is an undo step"]);
    // Its name and folder are told, and the folder is shown in the Finder.
    assert_eq!(row(&rig, "project.name").value, store.name());
    assert!(line(&rig, "project.folder").contains(&store.dir().display().to_string()));
    rig.click(row(&rig, "project.folder").control.center(), NONE);
    assert_eq!(rig.app.revealed(), [store.dir().to_path_buf()]);

    let before = rig.undo_title();
    let rate = row(&rig, "project.rate");
    assert!(rate.value == "As the audio files" && !rate.changed);
    rig.click(rate.control.center(), NONE);
    assert_eq!(offered(&rig)[..3], ["As the audio files", "44.1 kHz", "48 kHz"]);
    rig.key(Key::Escape, NONE);
    choose(&mut rig, "project.rate", "96 kHz");
    assert_eq!(rig.app.session().project().record_rate, Some(96_000));
    assert_eq!(rig.undo_title().as_deref(), Some("Set the project's sample rate"));
    let rate = row(&rig, "project.rate");
    assert!(rate.value == "96 kHz" && rate.changed && rate.reset.is_some());
    // Saved with the project, while the window is open; the settings file is not touched.
    rig.wait(1.5);
    let saved = moody_core::Store::open(store.dir()).unwrap().1;
    assert_eq!(saved.record_rate, Some(96_000));
    assert!(!Rig::home("settings-window-project").join("settings.toml").exists());

    // How much undo history is kept with it, and none.
    assert_eq!(row(&rig, "project.history").value, "The last 2 000 steps");
    choose(&mut rig, "project.history", "Not kept");
    assert_eq!(rig.app.session().project().props.keep_history, Some(0));
    assert_eq!(row(&rig, "project.history").value, "Not kept");
    rig.key(Key::Escape, NONE);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project().props.keep_history, None);
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Project");

    // The master's outputs, the same way: the action the mixer runs.
    choose(&mut rig, "project.master", "Outputs 3–4");
    assert_eq!(rig.app.session().project().props.master.output, Some(moody_model::Output::pair(3)));
    assert_eq!(row(&rig, "project.master").value, "3–4");
    // Each was one step: two undos leave the project as it was.
    rig.key(Key::Escape, NONE);
    rig.key(Key::Z, CMD);
    let project = rig.app.session().project();
    assert_eq!((project.record_rate, project.props.master.output), (Some(96_000), None));
    rig.key(Key::Z, CMD);
    assert_eq!((rig.app.session().project().record_rate, rig.undo_title()), (None, before));
}

#[test]
fn the_palette_opens_settings_at_the_place_searched_for() {
    let mut rig = Rig::new("settings-from-palette");
    // The empty palette is not led by a line per place.
    rig.key(Key::K, CMD);
    assert!(!rig.app.palette().unwrap().iter().any(|id| id.starts_with("settings.open:")));
    rig.text("shortcuts");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"settings.open:Keys"));
    assert!(rig.texts().iter().any(|(_, text)| text == "Settings › Keys"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!((place(&rig), heads(&rig)), ("Keys", vec!["Keys"]));
    assert!(found(&rig).contains(&"item.split_at_cursor"));

    // Every place has its line, by its name.
    rig.key(Key::Escape, NONE);
    for (typed, name) in
        [("recording", "Recording"), ("audio", "Audio"), ("settings assistant", "Assistant"), ("theme", "Appearance")]
    {
        rig.key(Key::K, CMD);
        rig.text(typed);
        let listed = rig.app.palette().unwrap();
        let line = listed.iter().position(|id| *id == format!("settings.open:{name}")).expect(name);
        rig.click(rig.app.palette_rows()[line].center(), NONE);
        rig.frame(vec![], NONE);
        assert_eq!(place(&rig), name);
        rig.key(Key::Escape, NONE);
    }
}

#[test]
fn find_by_key_lists_only_what_a_pressed_key_does_and_escape_lists_every_key_again() {
    let mut rig = Rig::open_with_files("settings-find-by-key", vec![], None, None);
    rig.key(Key::Comma, CMD);
    show(&mut rig, "Keys");
    let every = found_in(&rig, "Keys").len();
    let button = rig.app.settings_layout().unwrap().find_key.expect("Keys' heading has Find by key");
    assert!(drawn(&rig).contains(&"Find by key".to_string()));
    rig.click(button.center(), NONE);
    assert!(drawn(&rig).contains(&"Press a key".to_string()), "{:?}", drawn(&rig));
    // T is pressed, as a key that types its letter: it is found, not searched for.
    press_to_bind(&mut rig, Key::T, "t");
    assert_eq!(found_in(&rig, "Keys"), ["track.toggle_open"]);
    assert_eq!(rig.app.settings_field(), Some(("", false)));
    let texts = drawn(&rig);
    assert!(texts.contains(&"Key T".to_string()), "{texts:?}");
    assert!(texts.iter().any(|text| text.starts_with("T is ")), "the foot says what it does: {texts:?}");
    // A key that runs nothing says so.
    rig.click(rig.app.settings_layout().unwrap().find_key.unwrap().center(), NONE);
    press_to_bind(&mut rig, Key::J, "j");
    assert!(found_in(&rig, "Keys").is_empty());
    assert!(drawn(&rig).contains(&"J runs no action".to_string()), "{:?}", drawn(&rig));
    // Its cross lists every key again; so does Escape, before it closes the window.
    rig.click(rig.app.settings_layout().unwrap().find_clear.expect("a cross after the key").center(), NONE);
    assert_eq!(found_in(&rig, "Keys").len(), every);
    rig.click(rig.app.settings_layout().unwrap().find_key.unwrap().center(), NONE);
    press_to_bind(&mut rig, Key::T, "t");
    rig.key(Key::Escape, NONE);
    assert_eq!(found_in(&rig, "Keys").len(), every);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.settings_layout().is_none());
}
