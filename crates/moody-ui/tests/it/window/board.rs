//! A pedal board's window: its graph of nodes and cables, and the selected node's rows.

use super::*;
use moody_model::FxId;
use moody_model::board::{Board, Cable, IN, OUT};

/// A track with a pedal board holding an overdrive and a chorus in a row, its window open.
fn board_rig(test: &str) -> (Rig, FxId) {
    board_rig_on(Rig::new(test))
}

fn board_rig_on(mut rig: Rig) -> (Rig, FxId) {
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let add = |rig: &mut Rig, kind: &str, x: f64, into: &str| {
        let args = serde_json::json!({ "fx": fx.to_string(), "kind": kind, "x": x, "y": 120.0, "into": into });
        rig.app.session_mut().run("board.add_node", args).unwrap();
    };
    add(&mut rig, "overdrive", 80.0, "in>out");
    add(&mut rig, "chorus", 320.0, "2>out");
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    assert!(rig.app.fx_window(fx).is_some(), "its window is open");
    (rig, fx)
}

fn board_of(rig: &Rig) -> Board {
    rig.tracks()[0].props.fx[0].board().into_owned()
}

fn node(rig: &Rig, fx: FxId, id: u32) -> moody_ui::NodeBox {
    let window = rig.app.fx_window(fx).unwrap();
    window.params.board.unwrap().nodes.into_iter().find(|b| b.id == id).unwrap()
}

#[test]
fn a_pedal_board_s_window_shows_its_nodes_and_a_click_on_one_shows_its_rows() {
    let (mut rig, fx) = board_rig("board-window");
    let window = rig.app.fx_window(fx).unwrap();
    let canvas = window.params.board.as_ref().unwrap().canvas;
    let said = rig.texts_in(canvas);
    for name in ["In", "Out", "Overdrive", "Chorus"] {
        assert!(said.contains(&name.to_string()), "{name} in {said:?}");
    }
    // In's rows first: the board's own.
    assert_eq!(window.params.rows[0].0, "in_gain");
    rig.look_at("board", window.rect.expand(6.0));
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let rows = rig.app.fx_window(fx).unwrap().params.rows;
    assert_eq!(rows[0].0, "n2.drive", "the overdrive's rows, under the board's keys");
    // A row of the node, dragged, sets the node's value as one undo step.
    let (_, row) = rows[0];
    let before = rig.app.session().project().clone();
    rig.drag(pos2(row.left() + 6.0, row.center().y), pos2(row.left() + 60.0, row.center().y), NONE);
    let after = moody_core::board::value(&rig.tracks()[0].props.fx[0], "n2.drive").unwrap().1;
    assert!(after > 50.0, "the drive went up: {after}");
    assert_eq!(rig.undo_title().as_deref(), Some("Set fx parameter"));
    let _ = before;
    rig.look_at("overdrive", rig.app.fx_window(fx).unwrap().rect.expand(6.0));
}

#[test]
fn a_drag_moves_a_node_on_the_grid_and_a_click_on_its_light_switches_it() {
    let (mut rig, fx) = board_rig("board-move");
    let at = node(&rig, fx, 3).rect.center();
    rig.drag(at, at + vec2(41.0, 37.0), NONE);
    let moved = board_of(&rig).node(3).map(|n| (n.x, n.y)).unwrap();
    assert_eq!(moved, (360.0, 160.0), "on the grid of 8");
    rig.key(Key::Z, CMD);
    assert_eq!(board_of(&rig).node(3).map(|n| (n.x, n.y)).unwrap(), (320.0, 120.0), "one undo step");
    // In and Out stay.
    let at = node(&rig, fx, IN).rect.center();
    rig.drag(at, at + vec2(60.0, 40.0), NONE);
    assert_eq!(node(&rig, fx, IN).rect.center(), at);

    let light = node(&rig, fx, 2).light.unwrap().center();
    rig.click(light, NONE);
    assert!(!board_of(&rig).node(2).unwrap().on, "the overdrive is off");
    rig.key(Key::Z, CMD);
    assert!(board_of(&rig).node(2).unwrap().on);
    // With ⌘ it is the same click: the others are left as they are.
    let light = node(&rig, fx, 2).light.unwrap().center();
    rig.click(light, CMD);
    let board = board_of(&rig);
    assert!(!board.node(2).unwrap().on && board.node(3).unwrap().on, "only the overdrive went off");
}

#[test]
fn a_cable_is_drawn_from_an_output_to_an_input_and_a_loop_is_refused() {
    let (mut rig, fx) = board_rig("board-wire");
    // The overdrive straight to Out as well: an output feeds many inputs.
    let from = node(&rig, fx, 2).outs[0];
    let to = node(&rig, fx, OUT).ins[0];
    rig.drag(from, to, NONE);
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, OUT, 0)), "{:?}", board_of(&rig).cables);
    rig.look_at("wired", rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas.expand(4.0));
    // The chorus back into the overdrive would go round.
    let cables = board_of(&rig).cables.clone();
    rig.drag(node(&rig, fx, 3).outs[0], node(&rig, fx, 2).ins[0], NONE);
    assert_eq!(board_of(&rig).cables, cables, "nothing changed");
    assert!(rig.app.message().contains("loop"), "{}", rig.app.message());
    // Pulled off Out's input and let go off the board, the last cable plugged in there goes.
    let into_out = node(&rig, fx, OUT).ins[0];
    let canvas = rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas;
    rig.drag(into_out, pos2(into_out.x - 80.0, canvas.bottom() + 12.0), NONE);
    assert!(!board_of(&rig).cables.contains(&Cable::new(2, 0, OUT, 0)));
    assert!(board_of(&rig).cables.contains(&Cable::new(3, 0, OUT, 0)), "the other stays");
    rig.key(Key::Z, CMD);
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, OUT, 0)), "one undo step");
}

#[test]
fn split_under_the_board_puts_a_split_after_the_selected_node() {
    let (mut rig, fx) = board_rig("board-split");
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let split = rig.app.fx_window(fx).unwrap().params.board.unwrap().split;
    rig.click(split.center(), NONE);
    let board = board_of(&rig);
    let id = board.nodes.iter().find(|n| n.kind.name() == "split").map(|n| n.id).expect("a split");
    assert!(
        board.cables.contains(&Cable::new(2, 0, id, 0)) && board.cables.contains(&Cable::new(id, 0, 3, 0)),
        "{:?}",
        board.cables
    );
}

#[test]
fn remove_under_the_board_takes_the_selected_node_away_and_keeps_its_way_whole() {
    let (mut rig, fx) = board_rig("board-remove");
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let remove = rig.app.fx_window(fx).unwrap().params.board.unwrap().remove;
    rig.click(remove.center(), NONE);
    let board = board_of(&rig);
    assert!(board.node(2).is_none());
    assert!(board.cables.contains(&Cable::new(IN, 0, 3, 0)), "{:?}", board.cables);
    // In stays.
    rig.click(remove.center(), NONE);
    assert_eq!(board_of(&rig).nodes.len(), 1);
}

#[test]
fn the_boards_menu_shows_a_value_on_its_face() {
    let (mut rig, fx) = board_rig("board-expose");
    rig.right_click(rig.strip(0).fx[0].1.center(), NONE);
    assert!(rig.menu_ids().contains(&"board.toggle_exposed"), "{:?}", rig.menu_ids());
    rig.choose("Show a value on the pedal board's face, or take it off…");
    rig.text("drive");
    rig.key(Key::Enter, NONE);
    let exposed = board_of(&rig).exposed;
    assert_eq!(exposed.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["n2.drive"], "{exposed:?}");
    let _ = fx;
}

#[test]
fn the_detail_column_shows_the_values_on_a_board_s_face_and_opens_its_window() {
    let mut rig = Rig::new("board-face");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let run = |rig: &mut Rig, id: &str, args: serde_json::Value| rig.app.session_mut().run(id, args).unwrap();
    let f = fx.to_string();
    run(&mut rig, "board.add_node", serde_json::json!({ "fx": f, "kind": "overdrive", "x": 80.0, "y": 120.0, "into": "in>out" }));
    run(&mut rig, "board.toggle_exposed", serde_json::json!({ "fx": f, "key": "n2.drive" }));
    run(&mut rig, "board.toggle_exposed", serde_json::json!({ "fx": f, "key": "in_gain" }));
    run(&mut rig, "board.rename_exposed", serde_json::json!({ "fx": f, "key": "n2.drive", "name": "Crunch" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    let params = rig.mixer().params.unwrap();
    let rows: Vec<&str> = params.rows.iter().map(|(n, _)| *n).collect();
    assert_eq!(rows, ["n2.drive", "in_gain"]);
    let said = rig.texts_in(params.rect);
    assert!(said.contains(&"Crunch".to_string()) && said.contains(&"Open the board".to_string()), "{said:?}");
    rig.look_at("column", params.rect.expand(4.0));
    // Its row sets the node's value.
    let row = params.rows[0].1;
    rig.drag(pos2(row.left() + 6.0, row.center().y), pos2(row.left() + 50.0, row.center().y), NONE);
    assert!(moody_core::board::value(&rig.tracks()[0].props.fx[0], "n2.drive").unwrap().1 > 55.0);
    rig.click(rig.mixer().params.unwrap().open_board.unwrap().center(), NONE);
    assert_eq!(rig.app.fx_windows(), [fx]);
}

#[test]
fn a_click_on_a_row_s_mark_shows_its_value_on_the_board_s_face() {
    let (mut rig, fx) = board_rig("board-mark");
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let board = rig.app.fx_window(fx).unwrap().params.board.unwrap();
    let (key, mark) = board.marks[0];
    assert_eq!(key, "n2.drive");
    rig.click(mark.center(), NONE);
    assert_eq!(board_of(&rig).exposed.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["n2.drive"]);
    rig.look_at("marked", rig.app.fx_window(fx).unwrap().params.list.expand(4.0));
    rig.key(Key::Z, CMD);
    assert!(board_of(&rig).exposed.is_empty(), "one undo step");
}

#[test]
fn control_by_midi_ties_a_row_to_the_next_controller_and_a_light_to_a_note() {
    let mut rig = Rig::simulated("board-midi", vec![wav("board-midi.wav")]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let f = fx.to_string();
    for (kind, x, into) in [("overdrive", 80.0, "in>out"), ("chorus", 320.0, "2>out")] {
        let args = serde_json::json!({ "fx": f, "kind": kind, "x": x, "y": 120.0, "into": into });
        rig.app.session_mut().run("board.add_node", args).unwrap();
    }
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(rig.mixer().params.unwrap().open_board.unwrap().center(), NONE);
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let row = rig.app.fx_window(fx).unwrap().params.rows[0].1;
    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids()[0], "board.learn_midi", "{:?}", rig.menu_ids());
    rig.choose("Control by MIDI");
    let send = |rig: &mut Rig, bytes: [u8; 3]| {
        assert!(rig.app.simulate_midi(moody_engine::SIM_INPUT, 0.0, bytes), "the port is open");
        rig.wait(0.1);
        rig.wait(0.1);
    };
    send(&mut rig, [0xb0, 11, 64]);
    let ties = board_of(&rig).ties;
    assert_eq!(ties.len(), 1);
    assert_eq!((ties[0].key.as_str(), ties[0].control, ties[0].channel), ("n2.drive", moody_model::board::Control::Cc(11), 1));
    // The controller moves it, one undo step once it rests.
    send(&mut rig, [0xb0, 11, 127]);
    fn rig_fx(rig: &Rig) -> moody_model::FxSlot {
        rig.tracks()[0].props.fx[0].clone()
    }
    assert_eq!(moody_core::board::value(&rig_fx(&rig), "n2.drive").unwrap().1, 100.0);
    rig.wait(0.5);
    rig.frame(vec![], NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Set fx parameters"));
    assert!(rig.texts_in(row).iter().any(|t| t == "CC 11"), "the row says what plays it: {:?}", rig.texts_in(row));
    rig.look_at("tied", row.expand(6.0));
    // A note turns the chorus's light over.
    let light = node(&rig, fx, 3).light.unwrap().center();
    rig.right_click(light, NONE);
    rig.choose("Control by MIDI");
    send(&mut rig, [0x90, 60, 100]);
    send(&mut rig, [0x80, 60, 0]);
    assert!(board_of(&rig).node(3).unwrap().on, "tying it does not turn it over");
    send(&mut rig, [0x90, 60, 100]);
    assert!(!board_of(&rig).node(3).unwrap().on, "the note turns it off");
}

#[test]
fn a_pedal_board_opens_in_a_window_of_its_own_where_the_system_gives_windows() {
    let mut rig = Rig::new("board-own-window");
    rig.own_windows();
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let args = serde_json::json!({ "fx": fx.to_string(), "kind": "overdrive", "x": 80.0, "y": 120.0, "into": "in>out" });
    rig.app.session_mut().run("board.add_node", args).unwrap();
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    let title = rig.windows().into_iter().find(|w| w.starts_with("Pedal board")).expect("a window of its own");
    assert!(title.ends_with("Track 1") || title.contains('—'), "named after its track: {title}");
    // Nothing of it is drawn inside the main window.
    let window = rig.app.fx_window(fx).unwrap();
    assert!(rig.texts_in(window.rect).iter().all(|t| t != "Overdrive"), "{:?}", rig.texts_in(window.rect));
    rig.enter(&title);
    let window = rig.app.fx_window(fx).unwrap();
    let said = rig.texts_in(window.params.board.as_ref().unwrap().canvas);
    assert!(said.contains(&"Overdrive".to_string()), "{said:?}");
    // Its nodes answer that window's pointer.
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    assert_eq!(rig.app.fx_window(fx).unwrap().params.rows[0].0, "n2.drive");
    let light = node(&rig, fx, 2).light.unwrap().center();
    rig.click(light, NONE);
    assert!(!board_of(&rig).node(2).unwrap().on, "the overdrive is off");
    rig.look("own");
}

#[test]
fn a_double_click_on_the_board_s_ground_adds_an_fx_there_and_on_a_cable_into_it() {
    let (mut rig, fx) = board_rig("board-double-ground");
    let canvas = rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas;
    // Off every cable: the fx goes where the board was pressed, joined to nothing.
    let free = pos2(canvas.left() + 400.0, canvas.bottom() - 40.0);
    rig.double_click(free);
    assert!(rig.app.palette_choices().is_some(), "the palette asks which fx");
    rig.text("Tremolo");
    rig.key(Key::Enter, NONE);
    let board = board_of(&rig);
    let added = board.nodes.iter().find(|n| n.kind.name() == "tremolo").expect("a tremolo").id;
    assert!(board.cables.iter().all(|c| c.from != added && c.to != added), "joined to nothing: {:?}", board.cables);
    let drawn = node(&rig, fx, added).rect;
    assert!(drawn.contains(free) || (drawn.center() - free).length() < 12.0, "where it was pressed: {drawn:?} {free:?}");
    // On the cable between the overdrive and the chorus: into it.
    let (a, b) = (node(&rig, fx, 2).outs[0], node(&rig, fx, 3).ins[0]);
    rig.double_click(pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5));
    rig.text("Phaser");
    rig.key(Key::Enter, NONE);
    let board = board_of(&rig);
    let phaser = board.nodes.iter().find(|n| n.kind.name() == "phaser").expect("a phaser").id;
    assert!(board.cables.contains(&Cable::new(2, 0, phaser, 0)) && board.cables.contains(&Cable::new(phaser, 0, 3, 0)));
    assert!(!board.cables.contains(&Cable::new(2, 0, 3, 0)));
}

#[test]
fn a_node_s_picture_is_under_the_board_and_an_amp_s_takes_a_nam_file() {
    let (mut rig, fx) = board_rig_on(Rig::simulated("board-picture", vec![wav("board-picture-one.wav")]));
    let args = serde_json::json!({ "fx": fx.to_string(), "kind": "amp", "x": 560.0, "y": 120.0, "into": "3>out" });
    rig.app.session_mut().run("board.add_node", args).unwrap();
    rig.frame(vec![], NONE);
    let amp = board_of(&rig).nodes.iter().find(|n| n.kind.name() == "amp").unwrap().id;
    rig.click(node(&rig, fx, amp).rect.center(), NONE);
    let window = rig.app.fx_window(fx).unwrap();
    let view = window.params.view.expect("the amp's picture");
    let rows = window.params.rows.iter().map(|(_, r)| *r).fold(eframe::egui::Rect::NOTHING, |a, r| a.union(r));
    assert!(view.right() < rows.left(), "at the left of its rows: {view:?} {rows:?}");
    let texts = rig.texts_in(view);
    assert!(texts.iter().any(|t| t == "Moody's own · click for a .nam capture"), "{texts:?}");
    // A click asks for the file; the rig has no chooser, so it says to drop one.
    rig.click(view.center(), NONE);
    assert!(rig.app.message().contains(".nam"), "{}", rig.app.message());
    let file = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("board-picture-plexi.nam");
    let nam = r#"{"version":"0.5.4","architecture":"Linear","config":{"receptive_field":2,"bias":false},"weights":[0.5,0.25],"sample_rate":48000}"#;
    std::fs::write(&file, nam).unwrap();
    let tracks = rig.tracks().len();
    rig.drop_file(&file, view.center());
    let board = board_of(&rig);
    let n = board.node(amp).unwrap();
    assert_eq!(n.file.as_deref(), Some(file.to_string_lossy().as_ref()));
    let moody_model::FxKind::Builtin { params, .. } = &n.kind else { panic!() };
    assert_eq!(params.get("model"), Some(&(moody_dsp::fx::amp::CAPTURE as f64)));
    assert_eq!(rig.tracks().len(), tracks, "the file is not a track");
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    let view = rig.app.fx_window(fx).unwrap().params.view.unwrap();
    let texts = rig.texts_in(view);
    assert!(texts.iter().any(|t| t == "board-picture-plexi.nam"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "neural capture · Linear · 48 kHz"), "the board's amp plays it: {texts:?}");
    rig.look_at("amp", rig.app.fx_window(fx).unwrap().rect);
}

#[test]
fn the_board_s_face_says_how_a_value_comes_there_within_the_column() {
    let mut rig = Rig::new("board-face-hint");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    let params = rig.mixer().params.unwrap();
    let (rect, text) = rig.texts().into_iter().find(|(_, t)| t.starts_with("right-click a row")).expect("the hint");
    assert_eq!(text, "right-click a row to keep it here", "whole");
    assert!(params.rect.contains_rect(rect), "{rect:?} in {:?}", params.rect);
    assert!(params.rows.iter().all(|(_, r)| !r.intersects(rect)), "clear of the rows");
    rig.look_at("face", params.rect.expand(4.0));
}

#[test]
fn backspace_removes_the_selected_node_while_the_board_was_pressed_last() {
    let (mut rig, fx) = board_rig("board-backspace");
    rig.click(node(&rig, fx, 3).rect.center(), NONE);
    rig.key(Key::Backspace, NONE);
    assert!(board_of(&rig).node(3).is_none(), "the chorus went");
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, OUT, 0)), "its way kept whole");
    assert_eq!(rig.tracks().len(), 2, "no track went with it");
    rig.key(Key::Z, CMD);
    assert!(board_of(&rig).node(3).is_some(), "one undo step");
    // In stays.
    rig.click(node(&rig, fx, IN).rect.center(), NONE);
    rig.key(Key::Delete, NONE);
    assert!(rig.app.message().contains("In and Out"), "{}", rig.app.message());
    // Pressed elsewhere since, the key is not the board's.
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let window = rig.app.fx_window(fx).unwrap().rect;
    let head = rig.head(1).rect;
    let free = eframe::egui::pos2(head.right() - 30.0, head.center().y);
    assert!(!window.contains(free));
    rig.click(free, NONE);
    rig.key(Key::Backspace, NONE);
    assert!(board_of(&rig).node(2).is_some(), "the overdrive stays");
}

#[test]
fn the_palette_opened_from_a_board_s_window_of_its_own_is_drawn_there() {
    let mut rig = Rig::new("board-own-palette");
    rig.own_windows();
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "board" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    rig.open_mixer();
    rig.click(rig.strip(0).fx[0].1.center(), NONE);
    rig.click(rig.mixer().params.unwrap().to_window.unwrap().center(), NONE);
    let title = rig.windows().into_iter().find(|w| w.starts_with("Pedal board")).unwrap();
    rig.enter(&title);
    let canvas = rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas;
    rig.double_click(pos2(canvas.left() + 400.0, canvas.bottom() - 40.0));
    assert!(rig.app.palette_choices().is_some(), "the palette asks which fx");
    rig.frame(vec![], NONE);
    assert!(rig.texts().iter().any(|(_, t)| t == "Add a node to the pedal board"), "drawn in the board's window");
    rig.look("palette");
    rig.leave();
    assert!(rig.texts().iter().all(|(_, t)| t != "type to narrow"), "not in the main window");
    rig.enter(&title);
    rig.text("Tremolo");
    rig.key(Key::Enter, NONE);
    rig.frame(vec![], NONE);
    assert!(board_of(&rig).nodes.iter().any(|n| n.kind.name() == "tremolo"), "{:?}", board_of(&rig).nodes);
    assert!(rig.app.palette_choices().is_none());
}

#[test]
fn a_port_answers_a_press_a_little_way_off_it_and_a_cable_let_go_on_a_box_goes_into_it() {
    let (mut rig, fx) = board_rig("board-port-reach");
    // Pressed 11 points off the overdrive's output, and let go on Out's box.
    let from = node(&rig, fx, 2).outs[0] + vec2(8.0, 7.5);
    rig.drag(from, node(&rig, fx, OUT).rect.center(), NONE);
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, OUT, 0)), "{:?}", board_of(&rig).cables);
}

#[test]
fn a_cable_let_go_on_the_ground_opens_the_palette_and_the_fx_chosen_goes_there_wired() {
    let (mut rig, fx) = board_rig("board-wire-ground");
    let canvas = rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas;
    // From the chorus's output to free ground.
    let free = pos2(canvas.left() + 420.0, canvas.bottom() - 50.0);
    let before = board_of(&rig);
    rig.drag(node(&rig, fx, 3).outs[0], free, NONE);
    assert!(rig.app.palette_choices().is_some(), "the palette asks which fx");
    assert_eq!(board_of(&rig), before, "nothing yet");
    rig.look_at("palette", rig.app.fx_window(fx).unwrap().rect.expand(6.0));
    rig.text("Tremolo");
    rig.key(Key::Enter, NONE);
    let board = board_of(&rig);
    let added = board.nodes.iter().find(|n| n.kind.name() == "tremolo").expect("a tremolo").id;
    assert!(board.cables.contains(&Cable::new(3, 0, added, 0)), "wired from the chorus: {:?}", board.cables);
    assert!(board.cables.contains(&Cable::new(3, 0, OUT, 0)), "the chorus still goes to Out");
    let drawn = node(&rig, fx, added).rect;
    assert!((drawn.center() - free).length() < 12.0, "where it was let go: {drawn:?} {free:?}");
    rig.key(Key::Z, CMD);
    assert_eq!(board_of(&rig), before, "one undo step");

    // Out's cable pulled off and let go on the ground is taken away, with no palette.
    rig.drag(node(&rig, fx, OUT).ins[0], free, NONE);
    assert!(rig.app.palette_choices().is_none());
    assert!(!board_of(&rig).cables.contains(&Cable::new(3, 0, OUT, 0)), "pulled off Out");
    rig.key(Key::Z, CMD);
    assert_eq!(board_of(&rig), before, "one undo step");

    // The palette closed: nothing changes.
    rig.drag(node(&rig, fx, 3).outs[0], free, NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(board_of(&rig), before);
}

#[test]
fn a_click_on_a_cable_selects_it_and_backspace_takes_it_away() {
    let (mut rig, fx) = board_rig("board-cable-select");
    // The overdrive selected first: the cable takes the key from it.
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    let (a, b) = (node(&rig, fx, 2).outs[0], node(&rig, fx, 3).ins[0]);
    rig.click(pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5 + 4.0), NONE);
    rig.look_at("selected", rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas.expand(4.0));
    rig.key(Key::Backspace, NONE);
    let board = board_of(&rig);
    assert!(!board.cables.contains(&Cable::new(2, 0, 3, 0)), "{:?}", board.cables);
    assert!(board.node(2).is_some() && board.node(3).is_some(), "the nodes stay");
    rig.key(Key::Z, CMD);
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, 3, 0)), "one undo step");
    // A click on the ground lets go of it.
    rig.click(pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5), NONE);
    let canvas = rig.app.fx_window(fx).unwrap().params.board.unwrap().canvas;
    rig.click(pos2(canvas.left() + 420.0, canvas.bottom() - 30.0), NONE);
    rig.key(Key::Delete, NONE);
    assert!(board_of(&rig).cables.contains(&Cable::new(2, 0, 3, 0)));
}

#[test]
fn in_a_board_s_window_of_its_own_a_clicked_cable_stays_selected_and_backspace_takes_it_away() {
    let mut rig = Rig::new("board-own-cable");
    rig.own_windows();
    let (mut rig, fx) = board_rig_on(rig);
    let title = rig.windows().into_iter().find(|w| w.starts_with("Pedal board")).unwrap();
    rig.enter(&title);
    let (a, b) = (node(&rig, fx, 2).outs[0], node(&rig, fx, 3).ins[0]);
    rig.click(pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5), NONE);
    rig.leave();
    rig.frame(vec![], NONE);
    rig.enter(&title);
    rig.key(Key::Backspace, NONE);
    rig.leave();
    rig.frame(vec![], NONE);
    assert!(!board_of(&rig).cables.contains(&Cable::new(2, 0, 3, 0)), "{:?}", board_of(&rig).cables);
    // A node selected there goes the same way.
    rig.enter(&title);
    rig.click(node(&rig, fx, 3).rect.center(), NONE);
    rig.leave();
    rig.frame(vec![], NONE);
    rig.enter(&title);
    rig.key(Key::Delete, NONE);
    rig.leave();
    rig.frame(vec![], NONE);
    assert!(board_of(&rig).node(3).is_none(), "the chorus went");
}

fn board_layout(rig: &Rig, fx: FxId) -> moody_ui::BoardLayout {
    rig.app.fx_window(fx).unwrap().params.board.unwrap()
}

fn turn(rig: &mut Rig, at: egui::Pos2, delta: egui::Vec2, modifiers: Modifiers) {
    rig.move_to(at, NONE);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![wheel], modifiers);
    rig.frame(vec![], NONE);
}

#[test]
fn the_board_s_graph_moves_with_the_wheel_and_a_drag_on_the_ground_and_zooms_about_the_pointer() {
    let (mut rig, fx) = board_rig("board-view");
    let canvas = board_layout(&rig, fx).canvas;
    let before = node(&rig, fx, 2).rect;
    // The wheel moves it.
    turn(&mut rig, canvas.center(), vec2(-40.0, 24.0), NONE);
    let moved = node(&rig, fx, 2).rect;
    assert!(((moved.min - before.min) - vec2(-40.0, 24.0)).length() < 0.5, "{before:?} {moved:?}");
    // A drag on the ground moves it with the pointer, and is no undo step.
    let undo = rig.undo_title();
    let ground = pos2(canvas.left() + 420.0, canvas.bottom() - 30.0);
    rig.drag(ground, ground + vec2(60.0, -20.0), NONE);
    let dragged = node(&rig, fx, 2).rect;
    assert!(((dragged.min - moved.min) - vec2(60.0, -20.0)).length() < 0.5, "{moved:?} {dragged:?}");
    assert_eq!(rig.undo_title(), undo);
    // ⌘ and the wheel zoom about the pointer: the point under it stays.
    let under = node(&rig, fx, 2).rect.center();
    turn(&mut rig, under, vec2(0.0, -150.0), CMD);
    let zoomed = node(&rig, fx, 2).rect;
    assert!(zoomed.width() < dragged.width() * 0.8, "smaller: {dragged:?} {zoomed:?}");
    assert!((zoomed.center() - under).length() < 1.0, "about the pointer: {under:?} {zoomed:?}");
    rig.look_at("zoomed", rig.app.fx_window(fx).unwrap().rect.expand(6.0));
    // A node dragged while zoomed lands on the graph where it was let go.
    let at = node(&rig, fx, 3).rect.center();
    let z = board_layout(&rig, fx).view.zoom;
    rig.drag(at, at + vec2(80.0, 0.0) * z, NONE);
    let n = board_of(&rig).node(3).map(|n| (n.x, n.y)).unwrap();
    assert_eq!(n, (400.0, 120.0), "80 points on the graph");
    // Fit shows the whole graph.
    let fit = board_layout(&rig, fx).fit;
    rig.click(fit.center(), NONE);
    let layout = board_layout(&rig, fx);
    assert!(layout.nodes.iter().all(|b| layout.canvas.contains_rect(b.rect)), "all of it shows");
}

#[test]
fn a_narrow_board_window_keeps_its_buttons_clear_and_shows_how_it_is_played_on_its_question_mark() {
    let (mut rig, fx) = board_rig("board-help");
    let layout = board_layout(&rig, fx);
    // No line of help under the graph: the ? has it.
    let line =
        egui::Rect::from_min_max(pos2(layout.canvas.left(), layout.add.top()), pos2(layout.canvas.right(), layout.add.bottom()));
    let said = rig.texts_in(line);
    assert!(said.iter().all(|t| !t.contains("drag")), "{said:?}");
    rig.move_to(layout.help.center(), NONE);
    rig.frame(vec![], NONE);
    let said = rig.texts_in(layout.canvas);
    assert!(said.iter().any(|t| t.contains("Pull a cable off an input")), "{said:?}");
    rig.look_at("help", rig.app.fx_window(fx).unwrap().rect.expand(6.0));
    // A selected node's outline goes round its stripe.
    rig.click(node(&rig, fx, 2).rect.center(), NONE);
    rig.look_at("selected", node(&rig, fx, 2).rect.expand(8.0));
    rig.look_at("unselected", node(&rig, fx, 3).rect.expand(8.0));
    // Zoomed in, the corners show.
    let under = node(&rig, fx, 3).rect.center();
    turn(&mut rig, under, vec2(0.0, 400.0), CMD);
    assert!(board_layout(&rig, fx).view.zoom > 1.9);
    rig.look_at("selected-zoomed", node(&rig, fx, 2).rect.expand(8.0));
    rig.look_at("unselected-zoomed", node(&rig, fx, 3).rect.expand(8.0));
}

/// A Modular instrument track, as the palette starts one, its window open.
fn modular_rig(test: &str) -> (Rig, FxId, usize) {
    modular_rig_of(test, "modular")
}

fn modular_rig_of(test: &str, kind: &str) -> (Rig, FxId, usize) {
    let mut rig = Rig::new(test);
    rig.app.session_mut().run("track.add_instrument", serde_json::json!({ "kind": kind })).unwrap();
    let row = rig.tracks().iter().position(|t| t.props.fx.first().is_some_and(|s| s.board.is_some())).unwrap();
    let fx = rig.tracks()[row].props.fx[0].id;
    rig.open_mixer();
    rig.app.run_menu_with("fx.open_window", serde_json::json!({ "fx": fx.to_string() }));
    rig.frame(vec![], NONE);
    assert!(rig.app.fx_window(fx).is_some(), "its window is open");
    (rig, fx, row)
}

fn modular_of(rig: &Rig, row: usize) -> Board {
    rig.tracks()[row].props.fx[0].board().into_owned()
}

#[test]
fn a_modular_shows_its_nodes_its_control_and_midi_ports_and_the_amounts_on_its_cables() {
    let (mut rig, fx, _) = modular_rig("modular-window");
    let layout = board_layout(&rig, fx);
    let said = rig.texts_in(layout.canvas);
    for name in ["MIDI in", "MIDI to CV", "Osc", "Filter", "VCA", "Env", "+1.00 oct", "+40 %", "+100 %"] {
        assert!(said.iter().any(|s| s == name), "{name} in {said:?}");
    }
    let cv = node(&rig, fx, 3);
    assert_eq!(cv.controls.len(), 5, "pitch, gate, velocity, wheel, pressure");
    assert!(cv.midi_in.is_some() && node(&rig, fx, 2).midi_out.is_some());
    assert_eq!(node(&rig, fx, 5).cins.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>(), ["cutoff"]);
    assert_eq!((layout.wires.len(), layout.midis.len()), (5, 1));
    rig.look_at("modular", layout.canvas.expand(4.0));
}

#[test]
fn the_modular_sequencer_shows_its_sequencer_quantize_and_midi_out_and_the_bass_says_what_it_hears() {
    let (mut rig, fx, row) = modular_rig_of("modular-sequencer", "modular_sequencer");
    let layout = board_layout(&rig, fx);
    let said = rig.texts_in(layout.canvas);
    for name in ["Sequencer", "Quantize", "CV to MIDI", "MIDI out", "Osc", "Filter", "VCA"] {
        assert!(said.iter().any(|s| s == name), "{name} in {said:?}");
    }
    assert_eq!(layout.midis.len(), 1, "CV to MIDI into MIDI out");
    rig.look_at("sequencer", layout.canvas.expand(4.0));
    assert_eq!(rig.tracks()[row + 1].props.midi_in.as_ref().and_then(|m| m.track), Some(rig.tracks()[row].id));
    // Over the mixer and the pinned rows the Bass is in sight once the tracks are scrolled to their end.
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -500.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![Event::PointerMoved(rig.head(0).name.center()), wheel], NONE);
    rig.wait(0.1);
    assert!(rig.texts().iter().any(|(_, s)| s.starts_with("← Seq")), "the Bass header says it hears the Sequencer");
}

#[test]
fn a_control_cable_drawn_onto_a_value_moves_it_and_onto_a_box_the_palette_asks_which() {
    let (mut rig, fx, row) = modular_rig("modular-wire");
    let args = serde_json::json!({ "fx": fx.to_string(), "kind": "lfo", "x": 712.0, "y": 200.0 });
    rig.app.session_mut().run("board.add_node", args).unwrap();
    rig.frame(vec![], NONE);
    let lfo = modular_of(&rig, row).nodes.iter().find(|n| n.kind.name() == "lfo").unwrap().id;
    // Onto the filter's cutoff, which a cable moves already: at 50 %.
    let cutoff = node(&rig, fx, 5).cins[0].1;
    rig.drag(node(&rig, fx, lfo).controls[0], cutoff, NONE);
    let w = modular_of(&rig, row).wires.into_iter().find(|w| w.from == lfo).expect("wired");
    assert_eq!((w.to, w.value.as_str(), w.amount), (5, "cutoff", 0.5));
    rig.key(Key::Z, CMD);
    assert!(modular_of(&rig, row).wires.iter().all(|w| w.from != lfo), "one undo step");
    // Onto the VCA's box: the palette chooses its pan.
    rig.drag(node(&rig, fx, lfo).controls[0], node(&rig, fx, 6).rect.center(), NONE);
    assert!(rig.app.palette_choices().is_some(), "the palette asks which value");
    rig.text("Pan");
    rig.key(Key::Enter, NONE);
    let w = modular_of(&rig, row).wires.into_iter().find(|w| w.from == lfo).expect("wired");
    assert_eq!((w.to, w.value.as_str()), (6, "pan"));
    assert!(node(&rig, fx, 6).cins.iter().any(|(v, _)| v == "pan"), "a ◆ in for it on the VCA's top");
    rig.look_at("lfo-on-pan", board_layout(&rig, fx).canvas.expand(4.0));
    // A loop is refused: the VCA's... nothing feeds back here, so wire the LFO from itself.
    rig.drag(node(&rig, fx, lfo).controls[0], node(&rig, fx, lfo).rect.center(), NONE);
    assert_eq!(modular_of(&rig, row).wires.iter().filter(|w| w.from == lfo).count(), 1, "not onto itself");
}

#[test]
fn a_drag_on_a_control_cable_sets_its_amount_and_a_clicked_midi_cable_goes_with_backspace() {
    let (mut rig, fx, row) = modular_rig("modular-amount");
    let layout = board_layout(&rig, fx);
    // The envelope's cable onto the cutoff, at 40 %: 30 points up is 30 % more.
    let place = modular_of(&rig, row).wires.iter().position(|w| w.value == "cutoff").unwrap();
    let points = &layout.wires.iter().find(|(n, _)| *n == place).unwrap().1;
    let at = points[points.len() / 3];
    rig.drag(at, at - vec2(0.0, 30.0), NONE);
    let amount = modular_of(&rig, row).wires[place].amount;
    assert!((amount - 0.7).abs() < 1e-9, "{amount}");
    rig.key(Key::Z, CMD);
    assert!((modular_of(&rig, row).wires[place].amount - 0.4).abs() < 1e-9, "one undo step");
    // The MIDI cable, clicked, is selected; Backspace takes it away.
    let midi = &board_layout(&rig, fx).midis[0].1;
    let at = midi[midi.len() / 2];
    rig.click(at, NONE);
    rig.look_at("midi-selected", board_layout(&rig, fx).canvas.expand(4.0));
    rig.key(Key::Backspace, NONE);
    assert!(modular_of(&rig, row).midi.is_empty());
    assert!(!modular_of(&rig, row).takes_notes() || modular_of(&rig, row).nodes.iter().any(|n| n.kind.name() == "midi_in"));
    // Pulled off MIDI to CV's ■ in and let go on the ground, a MIDI cable goes too.
    rig.key(Key::Z, CMD);
    let into = node(&rig, fx, 3).midi_in.unwrap();
    rig.drag(into, into + vec2(0.0, -12.0) + vec2(300.0, 200.0), NONE);
    assert!(modular_of(&rig, row).midi.is_empty(), "pulled off");
}

/// Beer (2026-12-13): unplugging Out in the demo did not stop the sound. It does stop the
/// Sequencer's own; what still plays is the Bass track, which its MIDI out plays.
#[test]
fn unplugging_the_sequencer_s_out_silences_it_and_the_bass_it_plays_goes_on() {
    let mut rig = Rig::simulated("modular-sequencer-unplugged", vec![]);
    rig.app.session_mut().run("track.add_instrument", serde_json::json!({ "kind": "modular_sequencer" })).unwrap();
    rig.frame(vec![], NONE);
    let row = |rig: &Rig, name: &str| rig.tracks().iter().position(|t| t.props.name == name).unwrap();
    let (seq, bass) = (row(&rig, "Sequencer"), row(&rig, "Bass"));
    let heard = |rig: &mut Rig| {
        rig.listen(1.0);
        rig.listen(1.0).iter().fold(0.0f32, |a, b| a.max(b.abs()))
    };
    let toggle_mute = |rig: &mut Rig, row: usize| {
        let id = rig.tracks()[row].id;
        rig.app.session_mut().view_mut().selection.tracks = [id].into();
        rig.app.session_mut().run("track.toggle_mute", serde_json::json!({})).unwrap();
    };
    rig.key(Key::Space, NONE);
    toggle_mute(&mut rig, bass);
    assert!(heard(&mut rig) > 0.05, "the Sequencer alone plays");
    let fx = rig.tracks()[seq].props.fx[0].id;
    rig.app.session_mut().run("board.disconnect", serde_json::json!({ "fx": fx.to_string(), "to": "out" })).unwrap();
    assert_eq!(heard(&mut rig), 0.0, "unplugged, it is silent");
    toggle_mute(&mut rig, bass);
    assert!(heard(&mut rig) > 0.05, "the Bass it plays by MIDI goes on");
}
