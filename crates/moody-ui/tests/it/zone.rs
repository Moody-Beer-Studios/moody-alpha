//! The lower zone keeps to its room (DESIGN §3): every panel lays out inside the zone at
//! its default height and at its least, scrolls what does not fit a whole line at a time,
//! and draws no text that an edge cuts. And the mixer's detail column (DESIGN §11): one
//! thing open in it at a time, beside the master, the strips giving up width to it.

use crate::rig::*;
use eframe::egui::{Key, vec2};
use moody_engine::render::{Range, Source};
use serde_json::json;

/// Fails when the zone, as it is now and at its least, draws text cut by an edge.
fn keeps_to_its_room(rig: &mut Rig, what: &str) {
    rig.frame(vec![], NONE);
    let cut = rig.texts_cut_in_lower_zone();
    assert!(cut.is_empty(), "{what}, at {} high: {cut:#?}", rig.app.lower_zone().unwrap().height());
    let tall = rig.app.lower_zone().unwrap().height();
    rig.shortest_lower_zone();
    let short = rig.app.lower_zone().unwrap().height();
    assert!(short < tall, "{what}: the zone did not get shorter");
    let cut = rig.texts_cut_in_lower_zone();
    assert!(cut.is_empty(), "{what}, at its least ({short} high): {cut:#?}");
    // A double click on the top edge gives the zone its height back.
    let zone = rig.app.lower_zone().unwrap();
    rig.double_click(zone.center_top() + vec2(0.0, 2.0));
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.lower_zone().unwrap().height(), tall, "{what}");
}

/// Runs `action` with `args` on track `row` and lets a frame pass.
fn run(rig: &mut Rig, row: usize, action: &str, args: serde_json::Value) {
    let id = rig.track_ids()[row];
    rig.app.session_mut().view_mut().selection.tracks = [id].into();
    rig.app.session_mut().run(action, args).unwrap();
    rig.frame(vec![], NONE);
}

/// A project of six tracks, one with a long name, fx and sends on them, fx on the master
/// and the monitors, the test plug-ins installed and the simulated device running.
fn busy_project(test: &str) -> Rig {
    let mut rig = Rig::with_plugins(test, true, None);
    for name in ["Bass", "Drums", "A lead vocal with a name far too long for a strip", "Keys", "Room"] {
        run(&mut rig, 0, "track.add", json!({ "name": name }));
    }
    for kind in ["eq", "compressor", "clap:moody.test.many", "utility", "utility", "reverb"] {
        run(&mut rig, 0, "fx.add", json!({ "kind": kind }));
    }
    run(&mut rig, 1, "fx.add", json!({ "kind": "eq" }));
    let ids = rig.track_ids();
    for to in &ids[2..5] {
        run(&mut rig, 1, "send.add", json!({ "to": to.to_string() }));
    }
    rig.app.session_mut().run("fx.add", json!({ "kind": "limiter", "track": "master" })).unwrap();
    for kind in ["eq", "utility", "utility", "analyser"] {
        rig.app.run_menu_with("monitor.add_fx", json!({ "kind": kind }));
    }
    rig.wait(0.05);
    rig.loaded();
    rig
}

#[test]
fn every_panel_of_the_lower_zone_keeps_its_text_inside_the_zone_at_any_height() {
    let mut rig = busy_project("zone-panels");
    rig.open_mixer();
    keeps_to_its_room(&mut rig, "the mixer");
    // Each kind of panel in the detail column: a built-in with a picture, one with rows, a
    // plug-in's parameters, and a monitor fx.
    let chain: Vec<_> = rig.tracks()[0].props.fx.iter().map(|s| s.id).collect();
    for (what, fx) in [("an EQ", chain[0]), ("a compressor", chain[1]), ("a plug-in", chain[2])] {
        let row = rig.strip(0).fx.iter().find(|(id, _)| *id == fx).expect("the fx is in sight").1;
        rig.click(row.center(), NONE);
        rig.wait(0.05);
        assert_eq!(rig.app.open_fx(), Some(fx), "{what}");
        keeps_to_its_room(&mut rig, what);
    }
    let row = rig.mixer().monitor.fx[0].1;
    rig.click(row.center(), NONE);
    assert_eq!(rig.app.open_fx(), Some(rig.app.monitor_fx()[0].id));
    keeps_to_its_room(&mut rig, "a monitor fx");
    rig.key(Key::Escape, NONE);

    // Every track and the master ticked: a file each, enough that the lists scroll. Each
    // a tenth of a second with no tail, so that a busy machine renders them soon; the
    // deadline is only there so that a render that hangs fails.
    rig.app.session_mut().view_mut().range = Some((0.0, 0.1));
    rig.app.run_menu("render.panel");
    rig.frame(vec![], NONE);
    let panel = rig.app.render_layout().unwrap();
    rig.click(panel.cell(Source::Master, Range::Song).unwrap().center(), NONE);
    rig.click(panel.column(Range::Selection).unwrap().center(), NONE);
    rig.click(panel.field(moody_ui::Field::Tail).unwrap().center(), NONE);
    rig.text("0");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.render_settings().tail, Some(0.0));
    let ticks = rig.app.render_ticks();
    assert!(ticks.len() == rig.tracks().len() + 1 && ticks.iter().all(|(_, r)| *r == Range::Selection), "{ticks:?}");
    rig.app.run_menu("render.start");
    let deadline = std::time::Instant::now() + HUNG;
    while rig.app.rendering() {
        assert!(std::time::Instant::now() < deadline, "the render never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
        // The device runs, as a real one does: a render lent the plug-ins waits for it.
        rig.wait(0.005);
    }
    assert!(rig.app.render_shown());
    let results = &rig.app.render_results()[0];
    assert_eq!(results.len(), ticks.len());
    assert!(results.iter().all(|r| r.outcome == moody_engine::render::Outcome::Wrote), "{results:?}");
    rig.task_keeps_to_its_room("Render", "the Render window with a render done");
    rig.app.run_menu("render.panel");

    rig.app.run_menu("click.toggle");
    rig.app.run_menu("click.panel");
    assert!(rig.app.click_shown());
    keeps_to_its_room(&mut rig, "the click's bars in the Editor");

    rig.app.run_menu("media.panel");
    assert!(rig.app.media_shown());
    rig.task_keeps_to_its_room("Media files", "the Media files window");
}

#[test]
fn the_render_panel_with_many_sections_a_long_pattern_and_loud_files_keeps_to_its_room_and_scrolls_across() {
    let mut rig = Rig::with_tracks("zone-render", &["one", "two"]);
    for (n, name) in ["Intro", "Verse one", "Pre-chorus", "Chorus that goes on and on", "Verse two", "Bridge", "Solo", "Outro"]
        .into_iter()
        .chain((1..9).map(|_| "Tag"))
        .enumerate()
    {
        rig.app.session_mut().run("section.add", json!({ "name": name, "at_bar": n + 1, "bars": 1 })).unwrap();
    }
    rig.app.session_mut().run("cursor.set", json!({ "seconds": 4.0 })).unwrap();
    rig.app.session_mut().run("marker.add", json!({ "name": "A marker" })).unwrap();
    rig.app.session_mut().view_mut().range = Some((0.0, 0.1));
    rig.app.run_menu("render.panel");
    rig.frame(vec![], NONE);
    let panel = rig.app.render_layout().unwrap();
    // A pattern far too long for its field, and a column of files ticked.
    rig.click(panel.field(moody_ui::Field::Pattern).unwrap().center(), NONE);
    rig.text("{n} {project} {source} {range} {date} {rate} {bits} {format} and a lot more words");
    rig.key(Key::Enter, NONE);
    rig.click(panel.field(moody_ui::Field::Tail).unwrap().center(), NONE);
    rig.text("0");
    rig.key(Key::Enter, NONE);
    rig.click(panel.cell(Source::Master, Range::Song).unwrap().center(), NONE);
    rig.click(panel.column(Range::Selection).unwrap().center(), NONE);
    rig.app.run_menu("render.start");
    let deadline = std::time::Instant::now() + HUNG;
    while rig.app.rendering() {
        assert!(std::time::Instant::now() < deadline, "the render never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
        // The device runs, as a real one does: a render lent the plug-ins waits for it.
        rig.wait(0.005);
    }
    rig.task_keeps_to_its_room("Render", "the Render window with many sections");
    // Markers are points, not stretches: no column of their own.
    let panel = rig.app.render_layout().unwrap();
    let heads: Vec<String> = panel.columns.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert!(!heads.iter().any(|h| h.contains("marker")), "{heads:?}");
    // Scrolled across by points: the heads at the edges are cut, and keep to the matrix.
    let first = panel.columns[0].0;
    let at = panel.cell(Source::Master, first).unwrap().center();
    for _ in 0..3 {
        rig.move_to(at, NONE);
        let event = eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: vec2(-50.0, 0.0),
            modifiers: NONE,
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
        };
        rig.frame(vec![eframe::egui::Event::PointerMoved(at), event], NONE);
    }
    rig.frame(vec![], NONE);
    let panel = rig.app.render_layout().unwrap();
    assert_ne!(panel.columns[0].0, first, "it scrolled");
    for (_, head) in &panel.columns {
        assert!(head.right() > panel.matrix.left() && head.left() < panel.matrix.right(), "{head:?} in {:?}", panel.matrix);
    }
    rig.task_keeps_to_its_room("Render", "the Render window scrolled across");
    // While the pattern is typed, the tokens are listed over the names.
    let field = rig.app.render_layout().unwrap().field(moody_ui::Field::Pattern).unwrap();
    rig.click(field.center(), NONE);
    rig.task_keeps_to_its_room("Render", "the Render window while its pattern is typed");
}

#[test]
fn whatever_opens_in_the_detail_column_stands_beside_the_master_and_no_strip_is_covered() {
    let mut rig = busy_project("zone-column");
    rig.open_mixer();
    let chain: Vec<_> = rig.tracks()[0].props.fx.iter().map(|s| s.id).collect();
    let monitor = rig.app.monitor_fx()[0].id;
    let master = rig.master().rect;
    let mut widths = Vec::new();
    for (n, fx) in [chain[0], chain[2], monitor].into_iter().enumerate() {
        let row = match n {
            2 => rig.mixer().monitor.fx[0].1,
            _ => rig.strip(0).fx.iter().find(|(id, _)| *id == fx).unwrap().1,
        };
        rig.click(row.center(), NONE);
        rig.wait(0.05);
        // One at a time: opening another replaces it.
        assert_eq!(rig.app.open_fx(), Some(fx));
        let mixer = rig.mixer();
        let column = mixer.params.as_ref().expect("the column is open").rect;
        assert_eq!(rig.master().rect, master, "the master stays where it was");
        assert!(column.right() < master.left() && column.right() > master.left() - 8.0, "{column:?}");
        for strip in mixer.strips.iter().filter(|s| s.track.is_some() && s.shown) {
            assert!(!strip.rect.intersects(column) && strip.rect.right() <= mixer.area.right(), "{:?}", strip.rect);
        }
        // The strip whose fx is open is in sight beside it.
        if n < 2 {
            assert!(rig.strip(0).shown);
        }
        widths.push(column.width());
    }
    assert!(widths[0] > widths[1], "the EQ's picture wants more room than a list: {widths:?}");
    rig.key(Key::Escape, NONE);
    assert!(rig.mixer().params.is_none());
}

#[test]
fn a_short_zone_folds_the_sends_drops_the_eq_thumbnail_and_shrinks_the_fx_lists_alike() {
    let mut rig = busy_project("zone-short");
    rig.open_mixer();
    let tall = rig.strip(1);
    rig.shortest_lower_zone();
    let strips = rig.mixer().strips;
    let short = rig.strip(1);
    assert!(short.sends.is_empty() && short.sends_summary.is_some(), "{short:?}");
    assert_eq!(rig.texts_in(short.sends_summary.unwrap()), ["3 sends"]);
    assert!(!short.eq.is_positive() && tall.fader.height() > short.fader.height());
    assert!(short.fader.height() >= 70.0 - 0.01, "{:?}", short.fader);
    // All strips alike, so that they line up.
    for strip in &strips {
        let dx = vec2(strip.rect.left() - strips[0].rect.left(), 0.0);
        assert_eq!((strip.fx_area, strip.fader.top()), (strips[0].fx_area.translate(dx), strips[0].fader.top()));
        assert!(strip.fx_area.height() >= 2.0 * 18.0 - 0.01);
    }
    // Its "+" still adds a send.
    rig.click(short.send_add.unwrap().center(), NONE);
    assert!(rig.app.palette().is_some(), "the palette asks where to");
    rig.key(Key::Escape, NONE);
}

/// The point on the lower zone's top edge where it is dragged from.
fn zone_edge(rig: &Rig) -> eframe::egui::Pos2 {
    let zone = rig.app.lower_zone().expect("the lower zone is not shown");
    zone.center_top() + vec2(0.0, 2.0)
}

#[test]
fn escape_puts_back_the_height_of_whichever_panel_is_being_resized() {
    let mut rig = Rig::new("zone-escape-grip");
    for (what, command) in [("the mixer", "view.toggle_mixer"), ("the Editor", "view.toggle_editor")] {
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        let tall = rig.app.lower_zone().unwrap().height();
        let edge = zone_edge(&rig);
        rig.press(edge, NONE);
        rig.move_to(edge + vec2(0.0, 60.0), NONE);
        rig.frame(vec![], NONE);
        assert!(rig.app.lower_zone().unwrap().height() < tall - 50.0, "{what}: the drag moved the edge");
        rig.key(Key::Escape, NONE);
        rig.frame(vec![], NONE);
        assert_eq!(rig.app.lower_zone().unwrap().height(), tall, "{what}: Escape put the height back");
        // The rest of the drag does nothing more.
        rig.move_to(edge + vec2(0.0, 120.0), NONE);
        rig.release(edge + vec2(0.0, 120.0), NONE);
        rig.frame(vec![], NONE);
        assert_eq!(rig.app.lower_zone().unwrap().height(), tall, "{what}: the edge is let go");
        rig.app.run_menu(command);
        assert!(rig.app.lower_zone().is_none(), "{what}");
    }
}

#[test]
fn a_panel_hidden_or_switched_while_its_edge_is_held_lets_go_of_it() {
    let mut rig = Rig::new("zone-hide-grip");
    let panels = ["view.toggle_mixer", "view.toggle_editor"];
    for (n, command) in panels.into_iter().enumerate() {
        // Hidden, then shown again with the button still down.
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        let tall = rig.app.lower_zone().unwrap().height();
        let edge = zone_edge(&rig);
        rig.press(edge, NONE);
        rig.move_to(edge + vec2(0.0, 40.0), NONE);
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        let held = rig.app.lower_zone().unwrap().height();
        assert!(held < tall - 30.0, "{command}: the drag moved the edge");
        rig.move_to(edge + vec2(0.0, 100.0), NONE);
        rig.frame(vec![], NONE);
        assert_eq!(rig.app.lower_zone().unwrap().height(), held, "{command}: shown again, it does not follow the pointer");
        rig.release(edge + vec2(0.0, 100.0), NONE);
        // Switched to the next panel, and back, with the button still down.
        let other = panels[(n + 1) % panels.len()];
        rig.press(zone_edge(&rig), NONE);
        rig.move_to(zone_edge(&rig) + vec2(0.0, -40.0), NONE);
        rig.app.run_menu(other);
        rig.frame(vec![], NONE);
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        let held = rig.app.lower_zone().unwrap().height();
        rig.move_to(zone_edge(&rig) + vec2(0.0, -150.0), NONE);
        rig.frame(vec![], NONE);
        assert_eq!(rig.app.lower_zone().unwrap().height(), held, "{command}: switched back, it does not follow the pointer");
        rig.release(zone_edge(&rig), NONE);
        rig.app.run_menu(command);
        assert!(rig.app.lower_zone().is_none(), "{command}");
        // Back to the height it started from, for the next.
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
        rig.double_click(zone_edge(&rig));
        rig.app.run_menu(command);
        rig.frame(vec![], NONE);
    }
}

#[test]
fn the_editor_with_many_notes_keeps_to_its_room_as_a_piano_roll_and_a_drum_grid() {
    use moody_model::{Clip, Item, Note, Op, PPQ};
    let mut rig = Rig::with_tracks("zone-editor", &["audio"]);
    let name = "An instrument track with a name far too long for the editor's head";
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": name })).unwrap();
    // Sixteen bars of sixteenths over five octaves, and hits on pitches no map names.
    let notes = (0..256).map(|n| Note::new(n * PPQ / 4, PPQ / 4, 30 + (n * 7 % 61) as u8, 20 + (n * 13 % 100) as u8));
    let item = Item::new_midi(Clip::new(notes.collect(), Vec::new()), 0.0, 32.0);
    let (id, lane) = (item.id, rig.tracks()[1].lanes[0].id);
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.key(Key::Num2, CMD);
    assert_eq!(rig.app.editor_item(), Some(id));
    keeps_to_its_room(&mut rig, "the piano roll");
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    assert!(rig.editor().drums);
    keeps_to_its_room(&mut rig, "the drum grid");
    // With nothing selected it says so, inside the zone.
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    keeps_to_its_room(&mut rig, "the Editor with nothing to edit");
}

#[test]
fn the_render_panel_with_midi_tracks_and_mid_names_keeps_to_its_room() {
    use crate::midifile::{keys_clip, midi_track, pedal_clip};
    let mut rig = Rig::with_tracks("zone-render-midi", &["one"]);
    let keys = midi_track(&mut rig, "Keys with a name far too long for its row in the matrix", keys_clip(), false);
    let pedal = midi_track(&mut rig, "Pedal", pedal_clip(), true);
    rig.app.run_menu("render.panel");
    rig.frame(vec![], NONE);
    let panel = rig.app.render_layout().unwrap();
    rig.click(panel.cell(keys, Range::Song).unwrap().center(), NONE);
    rig.click(panel.cell(pedal, Range::Song).unwrap().center(), NONE);
    rig.click(panel.button(moody_ui::Control::Midi(moody_engine::render::MidiFiles::Also)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_preview().len(), 5);
    rig.task_keeps_to_its_room("Render", "the Render window with .mid names");
    // The last rows of the settings and a MIDI track's tag are there at the least size too,
    // the settings scrolled to their end.
    rig.app.size_task_window("Render", None);
    rig.frame(vec![], NONE);
    let panel = rig.app.render_layout().unwrap();
    let row = rig.texts_in(panel.row(keys).unwrap());
    assert_eq!(row.last().map(String::as_str), Some("MIDI"), "{row:?}");
    // The name is cut short before the tag rather than drawn under it.
    let texts = rig.texts();
    let rect_of = |t: &str| texts.iter().find(|(_, s)| s.starts_with(t)).unwrap().0;
    assert!(rect_of("Keys with").right() <= rect_of("MIDI").left(), "the name gives way to the tag");
    rig.look_at("least", panel.zone);
    let settings = panel.settings;
    for _ in 0..10 {
        rig.move_to(settings.center(), NONE);
        let event = eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -60.0),
            modifiers: NONE,
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
        };
        rig.frame(vec![eframe::egui::Event::PointerMoved(settings.center()), event], NONE);
    }
    let panel = rig.app.render_layout().unwrap();
    assert!(panel.button(moody_ui::Control::Midi(moody_engine::render::MidiFiles::Only)).is_some());
    assert!(rig.texts_in(panel.settings).iter().any(|t| t == "Only .mid"));
    // And the plug-ins' row, the last.
    assert!(panel.button(moody_ui::Control::Plugins(moody_engine::render::Instances::Own)).is_some());
    assert!(rig.texts_in(panel.settings).iter().any(|t| t == "Own copies"));
    rig.look_at("least-settings", panel.settings);
    assert!(rig.texts_cut_in_task("Render").is_empty(), "{:?}", rig.texts_cut_in_task("Render"));
}
