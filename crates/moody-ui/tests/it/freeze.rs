//! Freezing tracks in the window (T-7): the button in the header freezes in the background
//! with its progress drawn in it, a frozen track plays its file and its plug-ins go (the
//! test plug-in counts its instances), edits are refused in words, a save and an open keep
//! it frozen without loading its plug-ins, unfreezing brings them back with their settings,
//! and a lost file leaves the track playing live.

use eframe::egui::{self, Key, Rect};
use moody_model::{FxKind, TrackId};

use crate::rig::*;

/// Freezes or unfreezes the track on `row` as its header offers it: the snowflake before
/// its name where it has one (it unfreezes, or stops a freeze under way), else the line of
/// its right-click menu.
fn press_freeze(rig: &mut Rig, row: usize) {
    rig.select_no_tracks();
    match rig.head(row).freeze {
        Some(snowflake) => rig.click(snowflake.center(), NONE),
        None => {
            rig.right_click(rig.head(row).name.center(), NONE);
            rig.choose("Freeze track");
        }
    }
}

/// Adds the test gain plug-in to the first track, at `gain`, and waits for it to run.
fn with_gain(rig: &mut Rig, gain: f64) -> moody_model::FxId {
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::K, CMD);
    rig.text("test gain");
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    rig.loaded();
    let fx = rig.tracks()[0].props.fx[0].id;
    assert!(rig.app.plugins().is_running(fx));
    rig.app.plugins_mut().set_param(fx, 0, gain);
    rig.wait(0.05);
    fx
}

/// Frames until the freezes are done, in window time and real time.
fn until_frozen(rig: &mut Rig, track: TrackId) {
    let deadline = std::time::Instant::now() + HUNG;
    while rig.app.freeze_state(track) != moody_ui::FreezeState::Frozen {
        assert!(std::time::Instant::now() < deadline, "never frozen: {:?} {}", rig.app.freeze_state(track), rig.app.message());
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.wait(0.02);
    }
    // The plan that let go of the plug-in comes back, and the host lets go of it.
    for _ in 0..5 {
        rig.wait(0.02);
    }
}

/// Whether the header of track `row` has the snowflake before its name as the window stands.
fn shows_freeze(rig: &Rig, row: usize) -> bool {
    rig.head(row).freeze.is_some()
}

fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0f32, |m, x| m.max(x.abs()))
}

fn listen(rig: &mut Rig) -> Vec<f32> {
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    let heard = rig.listen(0.5);
    rig.key(Key::Space, NONE);
    heard
}

#[test]
fn the_header_s_menu_freezes_a_track_and_its_plugins_go_while_it_sounds_the_same() {
    let mut rig = Rig::with_plugins("freeze-button", true, None);
    let fx = with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    assert_eq!(rig.clap_instances(), 1, "the engine's");
    let live = listen(&mut rig);
    assert_eq!(rig.app.freeze_state(track), moody_ui::FreezeState::Live);

    // A live track has no snowflake: freezing is in its header's menu.
    assert!(!shows_freeze(&rig, 0) && rig.head(0).input.is_some(), "{:?}", rig.head(0));

    rig.app.plugins().pause_loads(true);
    press_freeze(&mut rig, 0);
    assert!(matches!(rig.app.freeze_state(track), moody_ui::FreezeState::Freezing(_)), "{}", rig.app.message());
    assert!(rig.tracks()[0].props.freeze.is_none(), "not frozen before its file is in");
    assert!(shows_freeze(&rig, 0), "the freeze under way fills the snowflake's place");
    rig.app.plugins().pause_loads(false);
    until_frozen(&mut rig, track);
    assert_eq!(rig.undo_title(), Some(format!("Freeze “{}”", rig.tracks()[0].props.name)));
    assert!(!rig.app.plugins().is_running(fx), "the plug-in is unloaded");
    assert_eq!(rig.clap_instances(), 0, "no instance is left: not the engine's, not the render's");
    rig.move_to(rig.at(1.0, 0, 0.5), NONE);
    assert!(shows_freeze(&rig, 0), "a frozen track says so with the pointer elsewhere");
    let frozen = listen(&mut rig);
    let (a, b) = (peak(&live), peak(&frozen));
    assert!(a > 0.1 && (a - b).abs() < 1e-3, "it sounds as it did: {a} then {b}");

    // An edit of what the file holds is refused in words; the fader still works.
    let items = rig.items(0);
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(1.5, 0, 0.5), NONE);
    assert_eq!(rig.items(0), items, "the item did not move");
    assert!(rig.app.message().contains("is frozen: unfreeze it to change it"), "{}", rig.app.message());
    rig.app.session_mut().run("track.set_gain", serde_json::json!({ "db": -6.0 })).unwrap();
    assert_eq!(rig.tracks()[0].props.gain_db, -6.0);

    // Unfrozen from the snowflake: the plug-in comes back with its settings.
    press_freeze(&mut rig, 0);
    rig.wait(0.05);
    rig.loaded();
    assert!(rig.tracks()[0].props.freeze.is_none());
    assert!(rig.app.plugins().is_running(fx));
    assert_eq!(rig.clap_instances(), 1);
    let value = rig.app.plugins().param_value(fx, 0).unwrap();
    assert!((value - 0.5).abs() < 1e-9, "its settings are intact: {value}");
}

#[test]
fn a_freeze_is_cancelled_from_its_button_and_the_track_stays_live() {
    let mut rig = Rig::with_plugins("freeze-cancel", true, None);
    let fx = with_gain(&mut rig, 1.0);
    let track = rig.tracks()[0].id;
    // The render's instance waits to be made, so the freeze is still under way.
    rig.app.plugins().pause_loads(true);
    rig.app.run_menu("track.freeze");
    assert!(matches!(rig.app.freeze_state(track), moody_ui::FreezeState::Freezing(_)));
    press_freeze(&mut rig, 0);
    rig.wait(0.05);
    assert_eq!(rig.app.freeze_state(track), moody_ui::FreezeState::Live);
    assert!(rig.app.message().contains("cancelled"), "{}", rig.app.message());
    assert!(rig.tracks()[0].props.freeze.is_none());
    assert!(rig.app.plugins().is_running(fx));
    rig.app.plugins().pause_loads(false);
}

#[test]
fn a_frozen_track_stays_frozen_through_a_save_and_an_open_without_loading_its_plugins() {
    let mut rig = Rig::with_plugins("freeze-reopen", true, None);
    let fx = with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    let live = listen(&mut rig);
    rig.app.run_menu("track.freeze");
    until_frozen(&mut rig, track);
    rig.app.write();
    let dir = rig.app.store().unwrap().dir().to_path_buf();
    drop(rig);

    let mut rig = Rig::with_plugins_opening("freeze-reopened", &dir);
    for _ in 0..10 {
        rig.wait(0.02);
    }
    assert_eq!(rig.app.freeze_state(track), moody_ui::FreezeState::Frozen, "{}", rig.app.message());
    assert!(!rig.app.plugins().is_running(fx) && !rig.app.plugins().is_loading(fx), "not loaded while frozen");
    assert_eq!(rig.clap_instances(), 0);
    let heard = listen(&mut rig);
    assert!((peak(&live) - peak(&heard)).abs() < 1e-3, "{} then {}", peak(&live), peak(&heard));
    // The header says so: the item is frozen.
    assert!(rig.texts_in(rig.row_rect(0)).iter().any(|t| t.ends_with("· frozen")), "{:?}", rig.texts_in(rig.row_rect(0)));

    // Unfrozen, the plug-in loads with the settings the document kept.
    rig.click(rig.header(0, 0.5), NONE);
    rig.app.run_menu("track.unfreeze");
    rig.wait(0.05);
    rig.loaded();
    assert!(rig.app.plugins().is_running(fx));
    assert!((rig.app.plugins().param_value(fx, 0).unwrap() - 0.5).abs() < 1e-9);
    assert!(matches!(&rig.tracks()[0].props.fx[0].kind, FxKind::Plugin { .. }));
}

#[test]
fn a_frozen_track_whose_file_is_lost_plays_live_and_says_so() {
    let mut rig = Rig::with_plugins("freeze-lost", true, None);
    let fx = with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    let live = listen(&mut rig);
    rig.app.run_menu("track.freeze");
    until_frozen(&mut rig, track);
    rig.app.write();
    let store = rig.app.store().unwrap().clone();
    drop(rig);
    // `.moody/` is the cache: deleting it loses nothing but time.
    std::fs::remove_dir_all(store.freeze_dir()).unwrap();

    let mut rig = Rig::with_plugins_opening("freeze-lost-reopened", store.dir());
    for _ in 0..10 {
        rig.wait(0.02);
    }
    rig.loaded();
    match rig.app.freeze_state(track) {
        moody_ui::FreezeState::Thawed(why) => assert!(why.contains("cannot be read"), "{why}"),
        other => panic!("not playing live: {other:?}"),
    }
    assert!(rig.app.message().contains("it plays live until it is frozen again or unfrozen"), "{}", rig.app.message());
    assert!(rig.app.plugins().is_running(fx), "it plays live, through its plug-in");
    let heard = listen(&mut rig);
    assert!((peak(&live) - peak(&heard)).abs() < 1e-3, "{} then {}", peak(&live), peak(&heard));
    // Edits stay refused: it is still frozen in the document. The button freezes it again.
    press_freeze(&mut rig, 0);
    until_frozen(&mut rig, track);
    assert!(!rig.app.plugins().is_running(fx));
    assert!(store.freeze_dir().read_dir().unwrap().count() == 1, "the new file is there");
}

#[test]
fn an_empty_track_is_not_frozen_and_the_status_line_says_why() {
    let mut rig = Rig::with_tracks("freeze-refused", &["Bass"]);
    rig.app.session_mut().run("track.add", serde_json::json!({ "name": "Empty" })).unwrap();
    let empty = rig.tracks()[1].id;
    rig.app.session_mut().view_mut().selection.tracks = [empty].into();
    rig.app.run_menu("track.freeze");
    assert_eq!(rig.app.message(), "“Empty” has nothing to freeze");
    assert_eq!(rig.app.freeze_state(empty), moody_ui::FreezeState::Live);
}

/// Waits for the renders the window runs, the device running as a real one does: a
/// render lent the playing plug-ins waits for its audio thread.
fn rendered(rig: &mut Rig) {
    let deadline = std::time::Instant::now() + HUNG;
    while rig.app.rendering() {
        assert!(std::time::Instant::now() < deadline, "the render never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.wait(0.005);
    }
    rig.frame(vec![], NONE);
}

#[test]
fn it_plays_on_while_a_track_freezes_and_a_render_of_the_frozen_mix_is_the_live_one() {
    let mut rig = Rig::with_plugins("freeze-playing", true, None);
    with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    rig.app.run_menu("render.master");
    rendered(&mut rig);
    // Looped over the loud start of the item: a freeze slowed by a busy machine would
    // otherwise play on past the item's end into silence.
    rig.app.session_mut().view_mut().range = Some((0.0, 2.0));
    rig.key(Key::L, NONE);
    assert!(rig.app.looping());
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    rig.app.run_menu("track.freeze");
    // Playing on, block after block, while it renders and is swapped in.
    let deadline = std::time::Instant::now() + HUNG;
    let mut quiet = 0;
    while rig.app.freeze_state(track) != moody_ui::FreezeState::Frozen {
        assert!(std::time::Instant::now() < deadline, "never frozen: {}", rig.app.message());
        let heard = rig.listen(0.02);
        if rig.app.playing() && peak(&heard) < 1e-3 {
            quiet += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let after = rig.listen(0.1);
    rig.key(Key::Space, NONE);
    rig.key(Key::L, NONE);
    rig.app.session_mut().view_mut().range = None;
    assert!(quiet == 0 && peak(&after) > 0.1, "it never fell silent: {quiet} quiet blocks");
    for _ in 0..5 {
        rig.wait(0.02);
    }
    rig.app.run_menu("render.master");
    rendered(&mut rig);
    assert_eq!(rig.clap_instances(), 0, "the render made no instance of a frozen track's plug-in");
    let results = rig.app.render_results();
    let (live, frozen) = (&results[0][0].path, &results[1][0].path);
    let (live, frozen) = (moody_engine::Audio::load_wav(live).unwrap(), moody_engine::Audio::load_wav(frozen).unwrap());
    assert!(peak(&live.channels[0]) > 0.1);
    let diff = live.channels[0].iter().zip(&frozen.channels[0]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff < 1e-6, "the frozen mix renders as the live one: {diff}");
}

#[test]
fn a_frozen_tracks_plugin_panel_says_it_is_unloaded_and_how_to_bring_it_back() {
    let mut rig = Rig::with_plugins("freeze-mixer", true, None);
    with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    rig.app.run_menu("track.freeze");
    until_frozen(&mut rig, track);
    rig.open_mixer();
    let row = rig.strip(0).fx[0].1;
    rig.click(row.center(), NONE);
    rig.wait(0.05);
    let panel = rig.texts_in(rig.mixer().params.unwrap().rect);
    // Under the head, which names the fx and its track.
    assert_eq!(
        panel[2..],
        [
            "Unloaded: its track is frozen and plays what it rendered.",
            "Unfreeze the track to load it again, with these settings."
        ]
    );
}

#[test]
fn a_frozen_tracks_chain_cannot_be_switched_from_its_dot_nor_its_list_and_both_say_why() {
    let mut rig = Rig::with_plugins("freeze-chain", true, None);
    with_gain(&mut rig, 0.5);
    let track = rig.tracks()[0].id;
    rig.app.run_menu("track.freeze");
    until_frozen(&mut rig, track);
    rig.select_no_tracks();
    let head = rig.head(0);
    let dot = head.fx_dot.expect("a frozen chain keeps its dot, grey");
    assert!(head.freeze.is_some(), "{head:?}");
    let undo = rig.undo_title();
    rig.click(dot.center(), NONE);
    assert!(!rig.tracks()[0].props.fx_bypass && rig.tracks()[0].props.freeze.is_some());
    assert_eq!(rig.undo_title(), undo, "the press changed nothing");
    let tip = rig.tip_at(dot.center());
    assert!(tip.iter().any(|t| t.starts_with("Frozen: the chain plays as rendered audio")), "{tip:?}");
    rig.look_at("frozen-header", rig.head(0).rect.expand(4.0));

    // Its list says so at the top, has no Add fx, and its switch does nothing.
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().expect("the list of a frozen track still opens");
    let says = rig.texts_in(list.frozen.expect("it says it is frozen"));
    assert!(says.iter().any(|t| t.starts_with("Frozen")), "{says:?}");
    assert!(list.add.is_none() && !rig.texts_in(list.rect).iter().any(|t| t == "Add fx"), "{:?}", rig.texts_in(list.rect));
    assert_eq!(list.rows.len(), 1);
    rig.click(list.chain.unwrap().center(), NONE);
    assert!(!rig.tracks()[0].props.fx_bypass && rig.app.fx_list_layout().is_some());
    assert_eq!(rig.undo_title(), undo);
    rig.look_at("frozen-list", list.rect.union(rig.head(0).rect).expand(6.0));
}

/// A window with a folder to freeze: "drums" (a limiter) with "kick" (an eq, and a row for its volume)
/// and "snare" (which sends to "room") inside it, and "room" beside it. Rows 0 to 3; the
/// folder's own volume has a row too. Every row tall enough for its second line.
fn kit(test: &str) -> (Rig, [TrackId; 4]) {
    let names = ["drums", "kick", "snare", "room"];
    let mut rig = Rig::simulated(test, names.iter().map(|n| wav(&format!("{test}-{n}.wav"))).collect());
    let ids: [TrackId; 4] = rig.track_ids().try_into().unwrap();
    let [drums, kick, snare, room] = ids;
    let run = |rig: &mut Rig, tracks: &[TrackId], action: &str, args: serde_json::Value| {
        rig.app.session_mut().view_mut().selection.tracks = tracks.iter().copied().collect();
        rig.app.session_mut().run(action, args).unwrap();
    };
    run(&mut rig, &[kick, snare], "track.move_into", serde_json::json!({ "parent": drums.to_string() }));
    run(&mut rig, &[kick], "fx.add", serde_json::json!({ "kind": "eq" }));
    run(&mut rig, &[drums], "fx.add", serde_json::json!({ "kind": "limiter" }));
    run(&mut rig, &[snare], "send.add", serde_json::json!({ "to": room.to_string(), "db": -6.0 }));
    run(&mut rig, &[kick], "automation.add", serde_json::json!({ "target": "gain" }));
    run(&mut rig, &[drums], "automation.add", serde_json::json!({ "target": "gain" }));
    rig.select_no_tracks();
    assert_eq!(rig.track_ids(), ids, "the folder first, its tracks under it");
    (rig, ids)
}

#[test]
fn the_menu_on_a_folder_freezes_it_with_its_tracks_and_its_snowflake_unfreezes_it() {
    let (mut rig, [drums, kick, snare, room]) = kit("freeze-folder");
    let name = |rig: &Rig, row: usize| rig.tracks()[row].props.name.clone();
    let live = listen(&mut rig);
    press_freeze(&mut rig, 0);
    assert!(matches!(rig.app.freeze_state(drums), moody_ui::FreezeState::Freezing(_)), "{}", rig.app.message());
    until_frozen(&mut rig, drums);
    assert_eq!(rig.undo_title(), Some(format!("Freeze “{}”", name(&rig, 0))));
    let freeze = rig.tracks()[0].props.freeze.clone().unwrap();
    assert_eq!(freeze.taps.iter().map(|t| t.track).collect::<Vec<_>>(), [snare], "a file for the track that sends out");
    let with = moody_ui::FreezeState::With(name(&rig, 0));
    assert_eq!((rig.app.freeze_state(kick), rig.app.freeze_state(snare)), (with.clone(), with));
    assert_eq!(rig.app.freeze_state(room), moody_ui::FreezeState::Live);
    // It sounds as it did, the send to the bus with it.
    let frozen = listen(&mut rig);
    let (a, b) = (peak(&live), peak(&frozen));
    assert!(a > 0.1 && (a - b).abs() < 1e-3, "it sounds as it did: {a} then {b}");
    let tip = rig.tip_at(rig.head(0).freeze.unwrap().center());
    assert!(tip.iter().any(|t| t.starts_with("Frozen: the folder's whole sub-mix plays as rendered audio")), "{tip:?}");
    // Its menu offers the way back too, and a track inside is sent to the folder.
    rig.right_click(rig.head(0).name.center(), NONE);
    rig.menu_row("Unfreeze track");
    rig.key(Key::Escape, NONE);

    // Unfrozen from the snowflake: all of it is live again, as one undo step.
    press_freeze(&mut rig, 0);
    rig.wait(0.05);
    assert!(rig.tracks()[0].props.freeze.is_none(), "{}", rig.app.message());
    assert_eq!(rig.app.freeze_state(kick), moody_ui::FreezeState::Live);
    assert!(rig.head(1).arm.is_some());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].props.freeze, Some(freeze), "undo freezes it again, with its files");
}

#[test]
fn a_track_inside_a_frozen_folder_shows_that_it_is_frozen_there_and_only_its_send_out_still_answers() {
    let (mut rig, [drums, kick, snare, _]) = kit("freeze-inside");
    let folder = rig.tracks()[0].props.name.clone();
    let live = (rig.head(0), rig.head(1));
    assert!(live.1.arm.is_some());
    press_freeze(&mut rig, 0);
    until_frozen(&mut rig, drums);
    rig.select_no_tracks();
    let said = format!("Frozen with {folder}: unfreeze it there");

    // The header: R goes and its gap stays, and it has no snowflake: the folder has it.
    let head = rig.head(1);
    let xs = |r: Rect| (r.left(), r.right());
    assert!(head.arm.is_none(), "{head:?}");
    assert_eq!(
        (head.buttons.map(xs), xs(head.level)),
        (live.1.buttons.map(xs), xs(live.1.level)),
        "the columns keep their place"
    );
    assert!(head.freeze.is_none() && rig.head(0).freeze.is_some(), "{head:?}");
    let before = rig.app.session().project().clone();
    // Its menu names the folder, and the line cannot be chosen.
    rig.right_click(head.name.center(), NONE);
    let at = rig.menu_row(&format!("Frozen with {folder}"));
    rig.click(at, NONE);
    rig.key(Key::Escape, NONE);
    rig.wait(0.05);
    assert_eq!(rig.app.freeze_state(kick), moody_ui::FreezeState::With(folder.clone()));
    rig.select_no_tracks();
    // Its rack is dim and its chain's dot grey, as the folder's own: neither switches.
    for (row, says) in [
        (0, "Frozen: the chain plays as rendered audio. Unfreeze to switch it".to_string()),
        (1, format!("Frozen with {folder}: the chain plays as rendered audio. Unfreeze it there")),
    ] {
        let dot = rig.head(row).fx_dot.expect("a chain with an fx has its dot");
        assert!(rig.tip_at(dot.center()).contains(&says), "row {row}");
        rig.click(dot.center(), NONE);
        assert!(!rig.tracks()[row].props.fx_bypass, "row {row}");
    }
    rig.select_no_tracks();
    // Its level block and its pan do not answer a drag, and say why.
    let head = rig.head(1);
    rig.drag(head.level.center(), head.level.center() + egui::vec2(-30.0, 0.0), NONE);
    if let Some(pan) = head.pan {
        rig.drag(pan.center(), pan.center() + egui::vec2(0.0, -20.0), NONE);
        assert!(rig.tip_at(pan.center()).contains(&said));
    }
    assert!(rig.tip_at(head.level.center()).contains(&said));
    // M and S are refused in words: a solo inside cannot be honoured.
    for button in head.buttons {
        rig.click(button.center(), NONE);
        assert!(rig.app.message().contains("is frozen with"), "{}", rig.app.message());
    }
    assert_eq!(*rig.app.session().project(), before, "nothing of it changed");
    rig.select_no_tracks();

    // Its items are drawn as a frozen track's.
    assert!(rig.texts_in(rig.item_rect(1, 0)).iter().any(|t| t.ends_with("· frozen")), "{:?}", rig.texts_in(rig.item_rect(1, 0)));
    assert!(!rig.texts_in(rig.item_rect(3, 0)).iter().any(|t| t.ends_with("· frozen")));

    // Its fx list says where it is frozen and offers no "Add fx".
    rig.click(rig.head(1).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().expect("the fx list is open");
    assert!(list.frozen.is_some() && list.add.is_none(), "{list:?}");
    let texts = rig.texts_in(list.rect).join(" ");
    assert!(texts.contains(&format!("Frozen with {folder}: the chain plays as rendered")), "{texts}");
    assert!(!texts.contains("Add fx"), "{texts}");
    rig.key(Key::Escape, NONE);

    // The io list of the track that sends out: the send's dot and level still act.
    rig.click(rig.head(2).io.unwrap().center(), NONE);
    let list = rig.app.io_list_layout().expect("the io list is open");
    let send = |rig: &Rig| rig.tracks()[2].props.sends[0].clone();
    assert_eq!((send(&rig).gain_db, send(&rig).mute), (-6.0, false));
    let level = list.sends[0].level;
    rig.drag(level.center(), level.center() + egui::vec2(20.0, 0.0), NONE);
    assert!(send(&rig).gain_db > -6.0, "the level of a send that leaves the folder is free: {}", send(&rig).gain_db);
    rig.click(list.sends[0].dot.center(), NONE);
    assert!(send(&rig).mute, "and so is its mute: {}", rig.app.message());
    rig.click(list.sends[0].dot.center(), NONE);
    // Everything else in it is inert, and says why.
    let before = rig.app.session().project().clone();
    let list = rig.app.io_list_layout().unwrap();
    rig.click(list.phase.center(), NONE);
    rig.click(list.format.center(), NONE);
    rig.drag(list.level.center(), list.level.center() + egui::vec2(-20.0, 0.0), NONE);
    rig.click(list.add.unwrap().center(), NONE);
    let list = rig.app.io_list_layout().expect("the list stays open");
    assert!(list.dests.is_empty(), "no send is added from inside a frozen folder");
    assert_eq!(*rig.app.session().project(), before, "{}", rig.app.message());
    assert!(rig.tip_at(list.phase.center()).contains(&said) && rig.tip_at(list.format.center()).contains(&said));
    rig.key(Key::Escape, NONE);
    let _ = snare;
}

#[test]
fn the_automation_rows_inside_a_frozen_folder_are_frozen_and_the_folders_own_volume_stays_live() {
    let (mut rig, [drums, kick, ..]) = kit("freeze-rows");
    let folder = rig.tracks()[0].props.name.clone();
    for id in [drums, kick] {
        if !rig.auto_rows().iter().any(|r| r.track == id) {
            rig.app.session_mut().run("automation.toggle", serde_json::json!({ "track": id.to_string() })).unwrap();
            rig.wait(0.05);
        }
    }
    let row_of = |rig: &Rig, track: TrackId| rig.auto_rows().into_iter().find(|r| r.track == track).expect("its row is shown");
    assert!(!row_of(&rig, kick).frozen && !row_of(&rig, drums).frozen);
    press_freeze(&mut rig, 0);
    until_frozen(&mut rig, drums);
    rig.select_no_tracks();
    // Volume of a track inside is in the folder's files; the folder's own plays after them.
    let (inside, own) = (row_of(&rig, kick), row_of(&rig, drums));
    assert!(inside.frozen, "{inside:?}");
    assert!(!own.frozen, "{own:?}");
    let tip = rig.tip_at(inside.name.center());
    let said = format!("Frozen with {folder}: this row is baked into the render. Unfreeze it there");
    assert!(tip.contains(&said), "{tip:?}");
    // A press on its dot switches nothing; the folder's own row still takes a point.
    let before = rig.app.session().project().clone();
    rig.click(inside.dot.center(), NONE);
    rig.double_click(inside.plot.center());
    assert_eq!(*rig.app.session().project(), before, "{}", rig.app.message());
    rig.click(own.dot.center(), NONE);
    assert!(rig.tracks()[0].automation.lanes[0].bypass, "{}", rig.app.message());
}
