//! Plug-ins in the window: the palette offers the scanned ones, adding one puts it in the
//! selected track's chain, it is heard, and a save keeps its settings. CLAP's mostly; VST3's
//! go through the same code, and one test shows they do.

use eframe::egui::{self, Key, Rect, vec2};
use moody_model::{FxId, FxKind, FxSlot, Op, PluginFormat};

use crate::rig::*;

/// A window on the simulated device with the test plug-in installed and a track.
fn window(test: &str) -> Rig {
    Rig::with_plugins(test, true, None)
}

/// As `window`, with no audio device at all when not `audio`.
fn window_on(test: &str, audio: bool) -> Rig {
    Rig::with_plugins(test, audio, None)
}

#[test]
fn the_palette_offers_scanned_plugins_and_adds_one_to_the_selected_track() {
    let mut rig = window("plugin-palette");
    rig.click(rig.header(0, 0.5), NONE);
    assert_eq!(rig.selected_tracks(), 1);
    rig.key(Key::K, CMD);
    rig.text("test gain");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"effect:clap:moody.test.gain"));
    rig.wait(0.0);
    assert!(rig.shows("Add Test Gain (Moody, CLAP)"), "{:?}", rig.texts());
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    let fx = rig.tracks()[0].props.fx.clone();
    assert_eq!(fx.len(), 1);
    assert!(matches!(&fx[0].kind, FxKind::Plugin { id, name, .. } if id == "moody.test.gain" && name == "Test Gain"));
    assert!(rig.app.message().is_empty(), "{}", rig.app.message());
    // Built-ins are offered the same way.
    rig.key(Key::K, CMD);
    rig.text("add utility");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"effect:utility"));
    rig.key(Key::Escape, NONE);
    // One undo step.
    rig.key(Key::Z, CMD);
    assert!(rig.tracks()[0].props.fx.is_empty());
}

#[test]
fn a_plugin_added_in_the_window_is_heard_and_saved_with_its_settings() {
    let mut rig = window("plugin-heard");
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::K, CMD);
    rig.text("test gain");
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    rig.loaded();
    let id = rig.tracks()[0].props.fx[0].id;
    assert!(rig.app.plugins().is_running(id), "the engine made it with the window's factory");
    let peak = |s: &[f32]| s.iter().fold(0f32, |m, x| m.max(x.abs()));
    let listen = |rig: &mut Rig| {
        rig.playhead_to(0.0);
        rig.key(Key::Space, NONE);
        let heard = rig.listen(0.5);
        rig.key(Key::Space, NONE);
        peak(&heard)
    };
    let before = listen(&mut rig);
    rig.app.write();
    assert!(!rig.app.session().dirty());
    rig.app.plugins_mut().set_param(id, 0, 0.5);
    rig.wait(0.05);
    assert!(rig.app.session().dirty(), "new settings are a change to save");
    let after = listen(&mut rig);
    assert!(before > 0.5 && (after / before - 0.5).abs() < 0.01, "{before} then {after}");
    rig.app.write();
    let store = rig.app.store().unwrap().clone();
    let text = std::fs::read_to_string(store.document()).unwrap();
    let (_, project) = moody_core::Store::open(store.dir()).unwrap();
    let kind = &project.tracks[0].props.fx[0].kind;
    let state = kind.plugin_state().unwrap().unwrap();
    // The test plug-in's state is a tag and its gain.
    assert_eq!(&state[4..], 0.5f64.to_le_bytes(), "{text}");
    assert!(!rig.app.session().dirty());
}

// ---- plug-ins in the mixer -------------------------------------------------------------

/// Adds the effect called `name` to the first track from its strip's "+" row, and opens its
/// parameters. Returns its slot's id.
fn add_from_strip(rig: &mut Rig, name: &str) -> FxId {
    rig.click(rig.strip(0).fx_add.center(), NONE);
    rig.text(name);
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    rig.loaded();
    let fx = rig.tracks()[0].props.fx.last().expect("an fx was added").id;
    let row = rig.strip(0).fx.iter().find(|(id, _)| *id == fx).unwrap().1;
    rig.click(row.center(), NONE);
    rig.wait(0.05);
    assert_eq!(rig.app.open_fx(), Some(fx));
    fx
}

/// The row of the open plug-in's parameter called `name`, which must be in sight.
fn param_row(rig: &Rig, name: &str) -> Rect {
    let params = rig.mixer().params.expect("the parameters are open");
    let id = rig.app.plugins().params(params.fx).into_iter().find(|p| p.name == name).expect("no such parameter").id;
    params.plugin_rows.iter().find(|(row, _)| *row == id).unwrap_or_else(|| panic!("{name} is not in sight")).1
}

/// What the chooser offers of Moody's own, first and in this order.
const BUILT_INS: &[&str] = &[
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
];

fn value(rig: &Rig, fx: FxId, name: &str) -> f64 {
    let id = rig.app.plugins().params(fx).into_iter().find(|p| p.name == name).unwrap().id;
    rig.app.plugins().param_value(fx, id).unwrap()
}

#[test]
fn the_plus_row_offers_moodys_own_then_every_plugin_with_its_vendor() {
    let mut rig = window("mixer-plugin-choose");
    rig.open_mixer();
    rig.click(rig.strip(0).fx_add.center(), NONE);
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        [BUILT_INS, &["Test Gain", "Test Many", "Test Mono Gain", "Test Synth"]].concat(),
        "built-ins first, then the plug-ins by name, then the instruments, a group of their own"
    );
    assert_eq!(
        rig.app.palette_notes().unwrap(),
        [
            &["Equaliser", "Dynamics", "Dynamics", "Dynamics", "Drive"][..],
            &["Reverb"; 8],
            &["Delay"; 7],
            &["Drive"; 3],
            &["Modulation"; 5],
            &["Amp"; 2],
            &["Filter"],
            &["Pitch"; 2],
            &["Instrument"; 3],
            &["Guitar"],
            &["Utility", "Meter", "Meter", "Meter"],
            &["Moody · CLAP"; 3],
            &["instrument · Moody · CLAP"]
        ]
        .concat(),
        "a built-in's sort, a plug-in's vendor and format"
    );
    // Found by its vendor too, and drawn with it (the built-ins fill the rows in sight).
    rig.text("mood");
    assert_eq!(rig.app.palette_choices().unwrap().len(), 4);
    let rows = rig.app.palette_rows();
    assert_eq!(rig.texts_in(rows[0]), ["Test Gain", "Moody · CLAP"], "the vendor and format are drawn beside the name");
    rig.key(Key::Escape, NONE);

    let fx = add_from_strip(&mut rig, "many");
    assert!(matches!(&rig.tracks()[0].props.fx[0].kind, FxKind::Plugin { id, .. } if id == "moody.test.many"));
    assert!(rig.app.plugins().is_running(fx));
    assert_eq!(rig.undo_title(), Some("Add fx".into()));
}

#[test]
fn a_plugins_parameters_are_dragged_on_the_plugin_as_an_undo_step_once_let_go() {
    let mut rig = window("mixer-plugin-params");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    let params = rig.mixer().params.unwrap();
    assert_eq!(params.plugin_rows.len(), 3, "the hidden ones are left out: {:?}", rig.texts_in(params.rect));
    assert!(params.filter.is_none(), "three fit, so there is nothing to filter");
    let texts = rig.texts_in(params.rect);
    for want in ["Test Gain", "Open editor", "Gain", "1.00", "Peak", "Latency", "64.00"] {
        assert!(texts.contains(&want.to_string()), "{want} is not shown: {texts:?}");
    }
    let title = rig.undo_title();
    rig.app.write();
    let gain = param_row(&rig, "Gain");
    rig.drag(gain.center(), gain.center() + vec2(gain.width() * 0.25, 0.0), NONE);
    rig.wait(0.05);
    assert!((value(&rig, fx, "Gain") - 2.0).abs() < 0.02, "a quarter of 0…4 further: {}", value(&rig, fx, "Gain"));
    assert_eq!(rig.undo_title(), title, "not a step while the settings still move");
    assert!(rig.app.session().dirty(), "but a change to save");
    assert!(rig.texts_in(gain).contains(&"2.00".to_string()), "{:?}", rig.texts_in(gain));
    // Once still, the change is one step of the history (#history).
    rig.wait(0.5);
    assert_eq!(rig.undo_title(), Some("Test Gain: Gain".into()));
    // A double click is its default.
    rig.wait(1.0);
    rig.double_click(gain.center());
    rig.wait(0.05);
    assert_eq!(value(&rig, fx, "Gain"), 1.0);

    // A stepped one goes by whole values.
    let latency = param_row(&rig, "Latency");
    rig.drag(latency.center(), latency.center() + vec2(0.37, 0.0) * 5.0, NONE);
    rig.wait(0.05);
    let frames = value(&rig, fx, "Latency");
    assert!(frames > 64.0 && frames.fract() == 0.0, "{frames}");

    // What the plug-in only reports does not react.
    let peak = param_row(&rig, "Peak");
    rig.drag(peak.center(), peak.center() + vec2(60.0, 0.0), NONE);
    rig.wait(0.05);
    assert_eq!(value(&rig, fx, "Peak"), 0.0);
}

#[test]
fn shift_pressed_and_let_go_while_dragging_a_plugins_parameter_makes_it_finer_from_there_without_a_jump() {
    let mut rig = window("mixer-plugin-shift-mid-drag");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    let gain = param_row(&rig, "Gain");
    // A tenth of the row plain, a fifth with ⇧, a tenth plain: as 0.22 of 0…4 from 1.
    rig.drag_shift_mid_way(gain.center(), vec2(gain.width() * 0.1, 0.0), |_| ());
    rig.wait(0.05);
    assert!((value(&rig, fx, "Gain") - 1.88).abs() < 0.02, "{}", value(&rig, fx, "Gain"));
}

/// Drags the open plug-in's Gain a quarter of its range up, then ⌥-drags its row to `to`,
/// and waits for the copy to load. The row is found again, as the open panel moves strips.
fn set_gain_and_copy(rig: &mut Rig, fx: FxId, to: impl Fn(&Rig) -> egui::Pos2) {
    let gain = param_row(rig, "Gain");
    rig.drag(gain.center(), gain.center() + vec2(gain.width() * 0.25, 0.0), NONE);
    rig.wait(0.05);
    let row = rig.strip(0).fx.iter().find(|(id, _)| *id == fx).unwrap().1;
    let to = to(rig);
    rig.drag(row.center(), to, ALT);
    rig.wait(0.05);
    rig.loaded();
    rig.wait(0.05);
}

#[test]
fn an_option_drag_copies_a_plugin_with_the_settings_it_has_now_as_an_instance_of_its_own() {
    let mut rig = window("mixer-plugin-copy");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    // Saved with its first settings: the copy must have what the plug-in holds now, not that.
    rig.app.write();
    let instances = rig.clap_instances();
    set_gain_and_copy(&mut rig, fx, |rig| rig.master().fx_add.center() - vec2(0.0, 6.0));
    let source = rig.tracks()[0].props.fx[0].clone();
    let copy = rig.app.session().project().props.master.fx[0].clone();
    assert_eq!((rig.tracks()[0].props.fx.len(), source.id), (1, fx), "the source stays");
    assert!(copy.id != fx && copy.kind == source.kind, "the same plug-in with the same state: {copy:?}");
    assert_eq!(rig.undo_title(), Some("Copy fx".into()));
    assert!(rig.app.plugins().is_running(copy.id) && rig.app.plugins().is_running(fx));
    assert_eq!(rig.clap_instances(), instances + 1);
    let gain = value(&rig, fx, "Gain");
    assert!((gain - 2.0).abs() < 0.02, "{gain}");
    assert_eq!(value(&rig, copy.id, "Gain"), gain, "the copy has the changed value");
    // Each its own: the copy set further leaves the source alone.
    rig.app.plugins_mut().set_param(copy.id, 0, 3.0);
    rig.wait(0.05);
    assert_eq!((value(&rig, copy.id, "Gain"), value(&rig, fx, "Gain")), (3.0, gain));
    assert_eq!(rig.texts_in(rig.master().fx[0].1), ["Test Gain"]);
    // Undo gives the copy its first settings back: setting it was a step of its own.
    rig.key(Key::Z, CMD);
    rig.wait(0.05);
    assert_eq!((value(&rig, copy.id, "Gain"), value(&rig, fx, "Gain")), (gain, gain));
    // Then takes the copy and its instance away, and not the source's settings.
    rig.key(Key::Z, CMD);
    rig.wait(0.05);
    assert!(rig.app.session().project().props.master.fx.is_empty());
    assert!(!rig.app.plugins().is_running(copy.id) && rig.app.plugins().is_running(fx));
    assert_eq!(value(&rig, fx, "Gain"), gain);
    assert_eq!(rig.plugin_misbehaviour(), "");
}

#[test]
fn an_option_drag_copies_a_vst3_plugin_with_its_settings_into_its_own_chain() {
    let mut rig = Rig::with_vst3_plugins("mixer-plugin-copy-vst3");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "vst3");
    set_gain_and_copy(&mut rig, fx, |rig| rig.strip(0).fx_add.center());
    let chain = rig.tracks()[0].props.fx.clone();
    assert_eq!((chain.len(), chain[0].id), (2, fx));
    assert!(matches!(&chain[1].kind, FxKind::Plugin { format: PluginFormat::Vst3, .. }) && chain[1].kind == chain[0].kind);
    assert!(rig.app.plugins().is_running(chain[1].id));
    let gain = value(&rig, fx, "Gain");
    assert!((gain - 0.5).abs() < 0.01, "{gain}");
    assert_eq!(value(&rig, chain[1].id, "Gain"), gain);
    rig.key(Key::Z, CMD);
    rig.wait(0.05);
    assert_eq!(rig.tracks()[0].props.fx.len(), 1);
    assert_eq!(value(&rig, fx, "Gain"), gain);
    assert_eq!(rig.plugin_misbehaviour(), "");
}

#[test]
fn a_plugin_copied_while_it_loads_is_a_slot_that_loads_as_any_other() {
    let mut rig = Rig::with_slow_plugins("mixer-plugin-copy-loading", None);
    rig.open_mixer();
    rig.click(rig.strip(0).fx_add.center(), NONE);
    rig.text("test gain");
    rig.app.plugins().pause_loads(true);
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    let fx = rig.tracks()[0].props.fx[0].id;
    assert!(rig.app.plugins().is_loading(fx));
    let row = rig.strip(0).fx[0].1;
    rig.drag(row.center(), rig.master().fx_add.center() - vec2(0.0, 6.0), ALT);
    rig.wait(0.05);
    let copy = rig.app.session().project().props.master.fx[0].clone();
    assert_eq!(copy.kind, rig.tracks()[0].props.fx[0].kind);
    assert!(rig.app.plugins().is_loading(copy.id) && rig.app.plugins().is_loading(fx));
    rig.app.plugins().pause_loads(false);
    rig.loaded();
    rig.wait(0.05);
    assert!(rig.app.plugins().is_running(copy.id) && rig.app.plugins().is_running(fx));
}

#[test]
fn values_the_plugin_changes_itself_show_without_a_click() {
    let mut rig = window("mixer-plugin-live");
    rig.open_mixer();
    add_from_strip(&mut rig, "test gain");
    let peak = param_row(&rig, "Peak");
    assert!(rig.texts_in(peak).contains(&"0.00".to_string()));
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.3);
    rig.wait(0.1);
    rig.key(Key::Space, NONE);
    let shown = rig.texts_in(peak);
    assert!(!shown.contains(&"0.00".to_string()), "the peak it reports is shown: {shown:?}");
}

#[test]
fn a_plugin_with_many_parameters_scrolls_and_is_filtered_by_name_or_module() {
    let mut rig = window("mixer-plugin-many");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "many");
    let params = rig.mixer().params.unwrap();
    assert!(params.list_h > params.list.height() * 4.0, "more than fit: {} in {}", params.list_h, params.list.height());
    let field = params.filter.expect("a filter when they do not fit");
    // Grouped under their modules, in the plug-in's order.
    assert_eq!(params.headings.first().map(|(m, _)| m.as_str()), Some("EQ/Band 1"), "after the ungrouped ones");
    assert!(rig.texts_in(params.list).contains(&"EQ / Band 1".to_string()));

    // The wheel scrolls them, and not the strips.
    let wheel = |dy: f32| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.move_to(params.list.center(), NONE);
    rig.frame(vec![wheel(-100_000.0)], NONE);
    rig.frame(vec![], NONE);
    let end = rig.mixer().params.unwrap();
    assert!(end.headings.iter().any(|(m, _)| m == "Dynamics"), "at the end: {:?}", end.headings);
    assert_eq!(rig.mixer().scroll_x, 0.0);

    // Typed into, the filter keeps what matches; a key typed there runs nothing else.
    rig.click(field.center(), NONE);
    rig.text("band 12 q");
    assert_eq!(rig.app.param_filter(), Some("band 12 q"));
    let found = rig.mixer().params.unwrap();
    assert_eq!(found.plugin_rows.len(), 1, "{:?}", rig.texts_in(found.list));
    assert_eq!(rig.texts_in(found.list), ["EQ / Band 12", "Q", "0.70"], "the name, then its value at the right");
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.param_filter(), None, "Escape leaves the field");
    assert_eq!(rig.app.open_fx(), Some(fx), "and only a second one closes the panel");

    // An enum steps through its names.
    rig.click(field.center(), NONE);
    for _ in 0..9 {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("mode");
    rig.key(Key::Enter, NONE);
    let mode = param_row(&rig, "Mode");
    assert!(rig.texts_in(mode).contains(&"Clean".to_string()));
    rig.drag(mode.center() - vec2(mode.width() * 0.5 - 1.0, 0.0), mode.center(), NONE);
    rig.wait(0.05);
    assert_eq!(value(&rig, fx, "Mode"), 1.0);
    assert!(rig.texts_in(mode).contains(&"Warm".to_string()), "{:?}", rig.texts_in(mode));
}

#[test]
fn a_missing_plugin_is_marked_and_its_panel_says_why_and_it_can_still_be_bypassed() {
    let mut rig = window("mixer-plugin-missing");
    let track = rig.tracks()[0].id;
    let missing = FxSlot::new(FxKind::plugin(PluginFormat::Clap, "com.nobody.verb", "Verb"));
    let id = missing.id;
    rig.app
        .session_mut()
        .edit("Add a missing plug-in", |t| {
            let mut props = t.project().track(track).unwrap().props.clone();
            props.fx.push(missing);
            t.apply(Op::SetTrack { id: track, props })
        })
        .unwrap();
    rig.wait(0.05);
    rig.wait(0.05);
    rig.open_mixer();
    let row = rig.strip(0).fx[0].1;
    assert!(rig.texts_in(row).contains(&"Verb".to_string()));
    rig.click(row.center(), NONE);
    let params = rig.mixer().params.unwrap();
    let said = rig.texts_in(params.rect).join(" ");
    assert!(said.contains("“Verb”") && said.contains("not installed"), "{said}");
    assert!(params.editor.is_none() && params.plugin_rows.is_empty());
    rig.click(moody_ui::bypass_switch(row).center(), NONE);
    assert!(rig.tracks()[0].props.fx[0].bypass);
    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids(), ["fx.open_editor", "fx.toggle_bypass", "fx.remove"]);
    rig.choose("Remove fx");
    assert!(rig.tracks()[0].props.fx.iter().all(|s| s.id != id));
}

#[test]
fn a_plugin_that_does_not_run_for_want_of_a_device_says_so() {
    let mut rig = window_on("mixer-plugin-silent", false);
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    assert!(!rig.app.plugins().is_running(fx));
    let params = rig.mixer().params.unwrap();
    assert!(params.plugin_rows.is_empty() && params.editor.is_none(), "no dead controls");
    let said = rig.texts_in(params.rect).join(" ");
    assert!(said.contains("no audio device"), "{said}");
}

#[test]
fn the_plugins_editor_is_asked_for_from_its_row_its_panel_and_its_menu() {
    let mut rig = window("mixer-plugin-editor");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    let said = "“Test Gain” has no editor window to open";
    let editor = rig.mixer().params.unwrap().editor.unwrap();
    rig.click(editor.center(), NONE);
    assert_eq!(rig.app.message(), said);
    rig.wait(1.0);
    // A double click on the name: the panel stays open.
    let row = rig.strip(0).fx[0].1;
    rig.double_click(row.center());
    assert_eq!(rig.app.open_fx(), Some(fx));
    assert_eq!(rig.app.message(), said);
    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids(), ["fx.open_editor", "fx.toggle_bypass", "fx.remove"]);
    rig.choose("Open plug-in editor");
    assert_eq!(rig.app.message(), said);
    assert!(rig.app.palette().is_none(), "it asks for nothing");
}

#[test]
fn the_chooser_tells_a_vst3_plugin_by_its_format_and_its_parameters_show_and_take_the_plugins_values() {
    let mut rig = Rig::with_vst3_plugins("mixer-plugin-vst3");
    rig.open_mixer();
    rig.click(rig.strip(0).fx_add.center(), NONE);
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        [
            BUILT_INS,
            &["Test Gain", "Test Gain", "Test Many", "Test Mono Gain", "Test Mono Gain", "Test Split Gain"],
            &["Test Synth", "Test Synth"],
        ]
        .concat(),
        "the same plug-in in two formats is offered twice"
    );
    let notes = rig.app.palette_notes().unwrap();
    assert_eq!(notes[BUILT_INS.len()..BUILT_INS.len() + 2], ["Moody · CLAP", "Moody · VST3"]);
    // Found by its format too, and drawn with it (the built-ins fill the rows in sight).
    rig.text("vst3");
    assert_eq!(rig.app.palette_choices().unwrap(), ["Test Gain", "Test Mono Gain", "Test Split Gain", "Test Synth"]);
    let rows = rig.app.palette_rows();
    assert_eq!(rig.texts_in(rows[0]), ["Test Gain", "Moody · VST3"], "the format is drawn, dimmed, beside the vendor");
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    rig.loaded();
    let slot = rig.tracks()[0].props.fx[0].clone();
    assert!(matches!(&slot.kind, FxKind::Plugin { format: PluginFormat::Vst3, name, .. } if name == "Test Gain"), "{slot:?}");
    assert!(rig.app.plugins().is_running(slot.id));

    // Its parameters, as the plug-in names and shows them.
    let row = rig.strip(0).fx.iter().find(|(id, _)| *id == slot.id).unwrap().1;
    rig.click(row.center(), NONE);
    rig.wait(0.05);
    let params = rig.mixer().params.expect("the parameters are open");
    let texts = rig.texts_in(params.rect);
    for want in ["Test Gain", "Gain", "1.00", "Peak", "Latency", "64 smp", "Zoom", "Medium", "Display / Size"] {
        assert!(texts.contains(&want.to_string()), "{want} is not shown: {texts:?}");
    }
    assert_eq!(params.plugin_rows.len(), 4, "the hidden ones are left out: {texts:?}");
    // A drag a quarter of the way along sets a quarter more of its range.
    let gain = param_row(&rig, "Gain");
    rig.drag(gain.center(), gain.center() + vec2(gain.width() * 0.25, 0.0), NONE);
    rig.wait(0.05);
    assert!((value(&rig, slot.id, "Gain") - 0.5).abs() < 0.01, "{}", value(&rig, slot.id, "Gain"));
    assert!(rig.texts_in(gain).contains(&"2.00".to_string()), "the plug-in's text: {:?}", rig.texts_in(gain));
    // A list steps through its names: a third of the way is one of its three steps.
    let zoom = param_row(&rig, "Zoom");
    rig.drag(zoom.center(), zoom.center() + vec2(zoom.width() * 0.36, 0.0), NONE);
    rig.wait(0.05);
    assert_eq!(value(&rig, slot.id, "Zoom"), 2.0);
    assert!(rig.texts_in(zoom).contains(&"Large".to_string()), "{:?}", rig.texts_in(zoom));
}

#[test]
fn a_plugin_that_is_loading_says_so_on_its_strip_its_panel_and_the_status_line() {
    let slow = std::time::Duration::from_millis(300);
    let mut rig = Rig::with_slow_plugins("mixer-plugin-loading", None);
    rig.open_mixer();
    rig.click(rig.strip(0).fx_add.center(), NONE);
    rig.text("test gain");
    // The frame that adds it starts its load and does not wait for it.
    let enter = |pressed| egui::Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: NONE };
    let started = std::time::Instant::now();
    rig.frame(vec![enter(true)], NONE);
    let took = started.elapsed();
    assert!(took < slow / 2, "adding it took {took:?}");
    rig.app.plugins().pause_loads(true);
    rig.frame(vec![enter(false)], NONE);
    rig.wait(0.05);
    let fx = rig.tracks()[0].props.fx[0].id;
    assert!(rig.app.plugins().is_loading(fx));
    let row = rig.strip(0).fx.iter().find(|(id, _)| *id == fx).unwrap().1;
    assert_eq!(rig.texts_in(row), ["Test Gain"]);
    rig.click(row.center(), NONE);
    let params = rig.mixer().params.expect("its panel is open");
    assert!(params.editor.is_none() && params.plugin_rows.is_empty(), "no controls while it loads");
    assert_eq!(rig.texts_in(params.rect)[2..], ["Loading Test Gain…", "Its slot passes the sound through until then."]);
    let status = |rig: &Rig| rig.texts().into_iter().map(|(_, t)| t).filter(|t| t.contains("plug-in")).collect::<Vec<_>>();
    let loading = rig.app.layout().status_piece("plugins").expect("the status line says plug-ins load");
    assert_eq!(rig.texts_in(loading), ["1 of 1"]);
    // Played meanwhile, the status line says that it is not heard.
    rig.key(Key::Space, NONE);
    assert!(status(&rig).contains(&"1 plug-in still loading — its slot plays dry".to_string()), "{:?}", status(&rig));
    rig.key(Key::Space, NONE);
    // Its editor waits for it.
    rig.right_click(row.center(), NONE);
    rig.choose("Open plug-in editor");
    assert_eq!(rig.app.message(), "“Test Gain” is still loading");

    // Let go, it loads a phase a frame, the window drawing between them.
    rig.app.plugins().pause_loads(false);
    let mut frames = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rig.app.plugins().is_loading(fx) {
        assert!(std::time::Instant::now() < deadline);
        let started = std::time::Instant::now();
        rig.wait(0.01);
        frames.push(started.elapsed());
    }
    assert!(frames.len() >= 2 && frames.iter().all(|f| *f < slow * 2), "{frames:?}");
    assert!(rig.app.plugins().is_running(fx));
    rig.wait(0.01);
    assert!(rig.app.layout().status_piece("plugins").is_none(), "{:?}", rig.status());
    let params = rig.mixer().params.unwrap();
    assert!(params.editor.is_some() && !params.plugin_rows.is_empty(), "its controls once it runs");
}

#[test]
fn the_frame_that_adds_a_slow_plugin_runs_none_of_its_load_and_the_next_ones_one_phase_each() {
    let slow = std::time::Duration::from_millis(300);
    let mut rig = Rig::with_slow_plugins("mixer-plugin-add-frame", None);
    rig.open_mixer();
    // An edit made before a frame, as a command or the menu bar makes it: the frame syncs at
    // its start, which starts the load, and again at its end, which must not run a phase.
    let started = std::time::Instant::now();
    let add = serde_json::json!({ "kind": "clap:moody.test.gain", "track": "master" });
    rig.app.session_mut().run("fx.add", add).unwrap();
    rig.frame(vec![], NONE);
    let took = started.elapsed();
    assert!(took < slow / 2, "the frame that added it took {took:?}");
    assert_eq!(rig.app.plugins().loading(), Some((1, 1)));
    let mut frames = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rig.app.plugins().loading().is_some() || rig.app.plugins().load_due() {
        assert!(std::time::Instant::now() < deadline);
        let started = std::time::Instant::now();
        rig.frame(vec![], NONE);
        frames.push(started.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Making it is the one slow phase: a frame of its own, the others quick.
    assert_eq!(frames.iter().filter(|f| **f >= slow).count(), 1, "{frames:?}");
    assert!(frames.iter().all(|f| *f < slow * 2), "{frames:?}");
}

#[test]
fn a_plugins_parameter_is_automated_from_the_palette_and_its_row_follows_the_lane() {
    let mut rig = window("plugin-automation");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::K, CMD);
    rig.text("Add automation lane");
    rig.key(Key::Enter, NONE);
    let choices = rig.app.palette_choices().unwrap();
    assert!(choices.contains(&"Test Gain · Gain".to_string()), "{choices:?}");
    rig.text("test gain gain");
    rig.key(Key::Enter, NONE);
    let lane = rig.tracks()[0].automation.lanes[0].clone();
    assert_eq!(lane.name, "Test Gain · Gain");
    assert_eq!(lane.target, moody_model::AutoTarget::Param { fx, param: "0".into() });
    let args = serde_json::json!({ "lane": lane.id.to_string(), "seconds": 0.0, "value": 0.25 });
    rig.app.session_mut().run("automation.add_point", args).unwrap();
    rig.wait(0.05);
    let row = param_row(&rig, "Gain");
    let text = rig.app.plugins().param_text(fx, 0, 0.25).unwrap();
    assert!(rig.texts_in(row).contains(&text), "{:?} against {text}", rig.texts_in(row));
}

#[test]
fn undo_gives_a_plugin_the_settings_it_had_before_a_change_and_redo_the_new_ones() {
    let mut rig = window("plugin-settings-undo");
    rig.open_mixer();
    let fx = add_from_strip(&mut rig, "test gain");
    let gain = param_row(&rig, "Gain");
    rig.drag(gain.center(), gain.center() + vec2(gain.width() * 0.25, 0.0), NONE);
    rig.wait(0.5);
    assert!((value(&rig, fx, "Gain") - 2.0).abs() < 0.02);
    let steps = rig.app.session().undo_titles().len();
    rig.key(Key::Z, CMD);
    rig.wait(0.05);
    assert_eq!(value(&rig, fx, "Gain"), 1.0, "the running plug-in has its old settings");
    assert!(rig.texts_in(gain).contains(&"1.00".to_string()), "{:?}", rig.texts_in(gain));
    // What the plug-in answers to the settings it was given is no step of its own.
    rig.wait(1.0);
    assert_eq!(rig.app.session().undo_titles().len(), steps - 1);
    assert_eq!(rig.app.session().redo_title(), Some("Test Gain: Gain"));
    rig.key(Key::Z, CMD | SHIFT);
    rig.wait(0.05);
    assert!((value(&rig, fx, "Gain") - 2.0).abs() < 0.02);
    // Kept with the project, the step undoes after opening it again.
    rig.app.write();
    let store = rig.app.store().unwrap().clone();
    drop(rig);
    let mut rig = Rig::with_plugins_opening("plugin-settings-undo-again", store.dir());
    rig.wait(0.05);
    rig.loaded();
    assert_eq!(rig.app.session().undo_title(), Some("Test Gain: Gain"));
    rig.key(Key::Z, CMD);
    rig.wait(0.05);
    let fx = rig.tracks()[0].props.fx[0].id;
    assert_eq!(value(&rig, fx, "Gain"), 1.0);
}
