//! The host as a strict plug-in sees it. Real plug-ins say when a host misbehaves (Surge
//! XT's effects logged "Host called clap_plugin_note_ports.info() with an index out of
//! bounds: 0 >= 0"), and a window test cannot see a log; so the test plug-ins count what
//! their format forbids (`moody_test_clap_misbehaviour`, `moody_test_vst3_misbehaviour`):
//! an index out of bounds, a call on the wrong thread or in the wrong state, events out of
//! order or past their block, parameters and ports that do not exist, blocks that do not
//! fit. Every test of this binary asks for none when it ends (`common::Bundles`); here the
//! whole life of an effect and an instrument of each format is walked through and asked
//! about by name: load, play, automate, render, freeze, render in place, notes, unload.

use crate::common::studio::*;
use crate::common::*;
use moody_core::PluginParam;
use moody_engine::{freeze, inplace};
use moody_model::*;
use serde_json::json;

fn synth(format: PluginFormat) -> String {
    match format {
        PluginFormat::Clap => "clap:moody.test.synth".into(),
        PluginFormat::Vst3 => format!("vst3:{}", vst3::SYNTH),
    }
}

fn behaved(s: &Studio, after: &str) {
    let said = misbehaviour(s.plugin_dir.path());
    assert_eq!(said, "", "after {after}");
}

/// Runs `job` through instances of its own, as the window does, and checks it wrote its files.
fn wrote(s: &Studio, job: moody_engine::render::Job) {
    let mut task = moody_plugins::RenderTask::start(&s.plugins, job, true);
    task.wait();
    for result in task.results() {
        let result = result.as_ref().expect("the job ran");
        assert_eq!(result.outcome, moody_engine::render::Outcome::Wrote, "{result:?}");
    }
}

fn the_life_of(g: Gain, format: PluginFormat) {
    let mut s = Studio::new();
    // Load: an effect on a track of audio, and an instrument with notes and a controller.
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.act("track.add_instrument", json!({ "kind": synth(format) }));
    let keys = *s.session.view().selection.tracks.iter().next().unwrap();
    let lane = s.session.project().track(keys).unwrap().lanes[0].id;
    let cc = Control { at: PPQ / 2, ch: 0, kind: ControlKind::Cc(74), value: 90 };
    let bend = Control { at: PPQ, ch: 0, kind: ControlKind::PitchBend, value: 9000 };
    let clip = Clip::new(vec![Note::new(0, PPQ, 69, 127), Note::new(PPQ, PPQ / 2, 76, 100)], vec![cc, bend]);
    let item = Item::new_midi(clip, 0.25, 2.0);
    let notes = item.id;
    s.session.edit("Notes", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    s.loaded();
    behaved(&s, "loading");

    // Automate the effect's gain and a controller lane of the instrument.
    let params = s.plugins.params(fx);
    let described = params
        .iter()
        .map(|p| PluginParam { id: p.id, name: p.name.clone(), min: p.min, max: p.max, stepped: p.stepped })
        .collect();
    s.session.set_plugin_params(fx, described);
    s.session.view_mut().selection.tracks = [track].into();
    s.act("automation.add", json!({ "target": format!("fx:{fx}:{PARAM_GAIN}") }));
    let auto = s.session.project().track(track).unwrap().automation.lanes[0].id.to_string();
    let points = format!("0:{a} 0.5:{a} 0.5:{b}", a = g.value(0.5), b = g.value(1.0));
    s.act("automation.write", json!({ "lane": auto, "start": 0.0, "end": 1.0, "points": points }));
    s.session.view_mut().selection.tracks = [keys].into();
    s.act("automation.add", json!({ "target": "cc:1" }));
    let wheel = s.session.project().track(keys).unwrap().automation.lanes[0].id.to_string();
    s.act("automation.write", json!({ "lane": wheel, "start": 0.0, "end": 2.0, "points": "0:0 1:127 2:0" }));
    behaved(&s, "automating");

    // Play, seek while a note sounds, loop, stop; edit while playing.
    s.engine.play();
    s.wait(0.6);
    s.engine.seek(0.3);
    s.wait(0.3);
    s.session.view_mut().selection.items = [notes].into();
    s.act("item.move_by", json!({ "seconds": 0.1 }));
    s.wait(0.5);
    s.engine.stop();
    s.wait(0.1);
    behaved(&s, "playing");

    // An offline render with instances of its own.
    let out = s.plugins.render(s.session.project(), &s.media, RATE as f64, 0.0, 2.5);
    assert!(out.iter().any(|x| x.abs() > 0.01), "the render has sound");
    behaved(&s, "an offline render");

    // Freeze and render in place, as jobs through the plug-ins.
    let dir = tempfile::tempdir().unwrap();
    for id in [track, keys] {
        let project = s.session.project().clone();
        let job = freeze::job(&project, id, SourceId::new(), dir.path(), RATE, &s.media).unwrap();
        wrote(&s, job);
        let t = project.track(id).unwrap().clone();
        let runs = inplace::runs(&t, &[(0.3, 0.9)]);
        let paths: Vec<_> = (0..runs.len()).map(|n| dir.path().join(format!("{id}-{n}.wav"))).collect();
        let job = inplace::job(&project, id, &runs, &paths, RATE, &s.media).unwrap();
        wrote(&s, job);
    }
    behaved(&s, "freezing and rendering in place");

    // Bypass, another rate of work (the settings kept), and unload: the fx removed, undone
    // back, and the tracks deleted while playing.
    s.act("fx.toggle_bypass", json!({ "fx": fx.to_string() }));
    s.wait(0.1);
    s.act("fx.toggle_bypass", json!({ "fx": fx.to_string() }));
    s.engine.play();
    s.wait(0.2);
    s.act("fx.remove", json!({ "fx": fx.to_string() }));
    s.wait(0.2);
    s.session.undo();
    s.frame();
    s.loaded();
    s.wait(0.2);
    s.session.view_mut().selection.tracks = [track, keys].into();
    s.act("track.delete", json!({}));
    s.wait(0.3);
    s.engine.stop();
    s.wait(0.1);
    behaved(&s, "unloading");
}

#[test]
fn a_clap_effect_and_instrument_see_no_misbehaviour_from_load_to_unload() {
    the_life_of(CLAP, PluginFormat::Clap);
}

#[test]
fn a_vst3_effect_and_instrument_see_no_misbehaviour_from_load_to_unload() {
    the_life_of(VST3, PluginFormat::Vst3);
}

/// A host of nothing, for calling a plug-in by hand.
mod by_hand {
    use clap_sys::entry::clap_plugin_entry;
    use clap_sys::ext::note_ports::{CLAP_EXT_NOTE_PORTS, clap_note_port_info, clap_plugin_note_ports};
    use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
    use clap_sys::host::clap_host;
    use clap_sys::version::CLAP_VERSION;
    use std::ffi::{c_char, c_void};
    use std::path::Path;

    unsafe extern "C" fn no_extension(_: *const clap_host, _: *const c_char) -> *const c_void {
        std::ptr::null()
    }
    unsafe extern "C" fn nothing(_: *const clap_host) {}

    /// Asks the gain of the bundle whose binary is `binary` for its first note port, which
    /// it has not: what the host did before a8126ed.
    pub fn ask_a_gain_for_its_first_note_port(binary: &Path) {
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::null_mut(),
            name: c"by hand".as_ptr(),
            vendor: c"Moody".as_ptr(),
            url: c"".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: Some(no_extension),
            request_restart: Some(nothing),
            request_process: Some(nothing),
            request_callback: Some(nothing),
        };
        // SAFETY: the test plug-in's library and its CLAP entry, called as a host calls them,
        // on one thread, the plug-in destroyed before the host goes.
        unsafe {
            let library = libloading::Library::new(binary).unwrap();
            let entry: libloading::Symbol<*const clap_plugin_entry> = library.get(b"clap_entry").unwrap();
            let entry = &**entry;
            let path = std::ffi::CString::new(binary.to_string_lossy().as_bytes()).unwrap();
            assert!(entry.init.unwrap()(path.as_ptr()));
            let factory = entry.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            let plugin = (*factory).create_plugin.unwrap()(factory, &host, c"moody.test.gain".as_ptr());
            assert!(!plugin.is_null() && (*plugin).init.unwrap()(plugin));
            let ports = (*plugin).get_extension.unwrap()(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()) as *const clap_plugin_note_ports;
            assert!(!ports.is_null(), "an effect has the extension");
            assert_eq!((*ports).count.unwrap()(plugin, true), 0, "and no note input");
            let mut info: clap_note_port_info = std::mem::zeroed();
            assert!(!(*ports).get.unwrap()(plugin, 0, true, &mut info));
            (*plugin).destroy.unwrap()(plugin);
        }
    }
}

#[test]
fn the_test_plugin_counts_a_note_port_asked_for_that_is_not_there() {
    // Its own directory, not a `Bundles`: this misbehaviour is the test's own.
    let dir = tempfile::tempdir().unwrap();
    let path = bundle(dir.path(), "moody-test");
    let binary = clap_binary(&path);
    assert_eq!(misbehaviour(dir.path()), "");
    by_hand::ask_a_gain_for_its_first_note_port(&binary);
    assert_eq!(misbehaviour(dir.path()), "moody-test (CLAP):\nan index out of bounds ×1\n");
}
