//! The editor of a plug-in hosted in a helper process: a window of the helper's, opened,
//! placed, resized, closed and remembered through the same handle and `Plugins` as one of
//! this process, with Space and unused ⌘-keys coming back, and taken off the screen when
//! neither Moody nor a helper is the active app. For the CLAP and the VST3 test editors.
//!
//! These live with the other helper tests, in libtest's harness, and not with the in-process
//! editor tests (`tests/editor.rs`, a binary without it): AppKit runs in the helper, on the
//! helper's own main thread, and Moody's side of its editor makes no AppKit call. Each
//! editor is kept off the screen (`keep_editors_off_screen`, which the helper is told with
//! every editor it opens), so what a window is like is asked of the helper (`editor_look`)
//! and what hands would do to it is done there (`editor_try`).

use crate::common::studio::*;
use crate::common::*;
use crate::helper::{behaved, helper_of, hosted, runs, signal, studio_in_helpers, told_by, until};
use moody_core::Session;
use moody_model::*;
use moody_plugins::{EditorBar, EditorLook, EditorTry, Fx, PluginHandle, Tick, keep_editors_off_screen};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

macro_rules! both {
    ($clap:ident, $vst3:ident, $body:ident) => {
        #[test]
        fn $clap() {
            $body(CLAP)
        }

        #[test]
        fn $vst3() {
            $body(VST3)
        }
    };
}

/// A test bundle with editors, of the gain's format, and what its plug-ins and editors are.
struct Kit {
    /// Until a studio takes it.
    dir: Option<Bundles>,
    bundle: PathBuf,
    /// The plug-ins with an editor, with one that cannot be opened, and with none.
    editor: &'static str,
    broken: &'static str,
    gain: &'static str,
    request: u32,
    thread_errors: u32,
    resize: f64,
    colour: (f64, f64, f64),
    /// The calls that open an editor, close one, and tell it a size.
    opened: &'static [&'static str],
    closed: [&'static str; 2],
    made: &'static str,
    gone: &'static str,
    sized: &'static str,
}

const SIZE: (f64, f64) = gui::SIZE;
const MAX: (f64, f64) = gui::MAX;
const ASKED: (f64, f64) = gui::ASKED;

fn kit(g: Gain) -> Kit {
    // Nothing of a helper's may flash at whoever sits at the machine.
    keep_editors_off_screen(true);
    match g.format {
        PluginFormat::Clap => {
            let (dir, bundle) = editors();
            Kit {
                dir: Some(dir),
                bundle,
                editor: "moody.test.editor",
                broken: "moody.test.editor-broken",
                gain: "moody.test.gain",
                request: PARAM_GUI_REQUEST,
                thread_errors: PARAM_GUI_THREAD_ERRORS,
                resize: gui::RESIZE,
                colour: gui::COLOUR,
                opened: &["create", "get_size", "can_resize", "get_resize_hints", "set_parent", "show"],
                closed: ["hide", "destroy"],
                made: "create",
                gone: "destroy",
                sized: "set_size 500x350",
            }
        }
        PluginFormat::Vst3 => {
            let (dir, bundle) = vst3_editors();
            Kit {
                dir: Some(dir),
                bundle,
                editor: vst3::EDITOR,
                broken: vst3::BROKEN,
                gain: vst3::GAIN,
                request: vst3::PARAM_GUI_REQUEST,
                thread_errors: vst3::PARAM_GUI_THREAD_ERRORS,
                resize: vst3::gui::RESIZE,
                colour: vst3::gui::COLOUR,
                opened: &["createView", "isPlatformTypeSupported", "setFrame", "getSize", "canResize", "attached"],
                closed: ["removed", "setFrame none"],
                made: "createView",
                gone: "removed",
                sized: "onSize 500x350",
            }
        }
    }
}

/// The editor calls the plug-ins of `bundle` received in the helper that hosts `handle`,
/// each saying when it came off the main thread. Asking whether an editor can be shown at
/// all is left out: a helper asks once more than this process, when it loads the plug-in.
fn calls(handle: &PluginHandle, bundle: &Path) -> Vec<String> {
    let (library, told) = told_by(bundle);
    let said = handle.said_in_helper(&library, &told.replace("misbehaviour", "gui_calls")).expect("the helper answers");
    said.lines().filter(|c| *c != "is_api_supported").map(str::to_owned).collect()
}

fn count(calls: &[String], call: &str) -> usize {
    calls.iter().filter(|c| *c == call).count()
}

/// The helper did nothing to the plug-in or its editor that the format forbids, and every
/// editor call came on the helper's main thread.
fn all_well(handle: &PluginHandle, k: &Kit) {
    behaved(handle, &k.bundle);
    let calls = calls(handle, &k.bundle);
    assert!(calls.iter().all(|c| !c.contains("off the main thread")), "{calls:?}");
    assert_eq!(handle.param_value(k.thread_errors), Some(0.0));
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0));
}

fn look(handle: &PluginHandle) -> EditorLook {
    handle.editor_look(false, None).expect("its editor has a window")
}

/// Ticks until a tick says `what`, and gives every tick until then.
fn tick_until(handle: &mut PluginHandle, what: &str, mut said: impl FnMut(&Tick) -> bool) -> Vec<Tick> {
    let mut ticks = Vec::new();
    until(what, || {
        ticks.push(handle.tick());
        said(ticks.last().unwrap())
    });
    ticks
}

/// Ticks for a while, for what must not come.
fn tick_for(handle: &mut PluginHandle, ms: u64) -> Vec<Tick> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut ticks = Vec::new();
    while Instant::now() < end {
        ticks.push(handle.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    ticks
}

both!(
    an_editor_in_a_helper_opens_in_a_window_holding_the_plugins_view_at_its_size_where_it_was_asked,
    a_vst3_editor_in_a_helper_opens_in_a_window_holding_the_plugins_view_at_its_size_where_it_was_asked,
    opens
);

fn opens(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    assert!(there.has_editor());
    assert!(!there.editor_is_open());
    assert_eq!((there.editor_title(), there.editor_place(), there.editor_look(false, None)), (None, None, None));
    there.open_editor("Test Editor — Bass", Some((120.0, 640.0))).unwrap();
    assert!(there.editor_is_open());
    assert_eq!(there.editor_title(), Some("Test Editor — Bass"));
    assert_eq!(there.editor_place(), Some((120.0, 640.0)));
    assert!(there.editor_window().is_none(), "its window is the helper's");
    assert_eq!(calls(&there, &k.bundle), k.opened);

    let seen = there.editor_look(true, Some(k.colour)).unwrap();
    assert_eq!(seen.title, "Test Editor — Bass");
    assert_eq!(seen.place, (120.0, 640.0));
    assert_eq!(seen.content, SIZE);
    assert_eq!(seen.views, [SIZE], "the plug-in's view is the one in the window's content view");
    assert!(seen.resizable);
    assert!(!seen.visible, "kept off the screen in tests");
    assert!(!seen.away);
    // Dressed for an app that is hardly ever the active one.
    assert!(seen.stays && seen.over_full_screen && seen.follows_space, "{seen:?}");
    // Not above Moody's windows: a click on one puts it in front.
    assert!(!seen.floats);
    // What the window shows is the plug-in's view, in its colour, edge to edge.
    assert!(seen.pixels.0 as f64 >= SIZE.0 && seen.pixels.1 as f64 >= SIZE.1);
    let want = seen.wanted.unwrap();
    for got in seen.colours {
        let near = |a: f64, b: f64| (a - b).abs() < 1.5 / 255.0;
        assert!(near(got.0, want.0) && near(got.1, want.1) && near(got.2, want.2), "{got:?}; want {want:?}");
    }
    let png = seen.png().expect("its picture was asked for");
    assert_eq!(png[..8], [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    if std::env::var_os("MOODY_LOOK").is_some() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/look/helper-editor");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{}.png", g.format.prefix())), png).unwrap();
    }
    assert_eq!(there.editor_look(false, None).unwrap().png(), None, "no picture unless asked");

    // Opened again it is the same window, brought forward under its new title, where it is.
    there.open_editor("Test Editor — Drums", None).unwrap();
    let again = look(&there);
    assert_eq!((again.title.as_str(), again.place, again.views.len()), ("Test Editor — Drums", (120.0, 640.0), 1));
    assert_eq!(there.editor_title(), Some("Test Editor — Drums"));
    assert_eq!(count(&calls(&there, &k.bundle), k.made), 1);
    // One asked for nowhere is somewhere on the screen.
    there.close_editor();
    there.open_editor("Test Editor — Bass", None).unwrap();
    assert!(there.editor_place().is_some());
    assert!(tick_for(&mut there, 30).iter().all(|t| !t.editor_closed && t.space == 0 && t.keys.is_empty()));
    all_well(&there, &k);
}

both!(
    an_editor_in_a_helper_is_closed_from_moody_and_by_its_window_and_destroyed_once_each_time,
    a_vst3_editor_in_a_helper_is_closed_from_moody_and_by_its_window_and_removed_once_each_time,
    closes
);

fn closes(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    there.open_editor("Test Editor — Bass", None).unwrap();
    // From Moody: gone when the call returns.
    there.close_editor();
    assert!(!there.editor_is_open());
    assert_eq!((there.editor_title(), there.editor_place(), there.editor_look(false, None)), (None, None, None));
    let said = calls(&there, &k.bundle);
    assert_eq!(said[said.len() - 2..], k.closed);
    assert_eq!(count(&said, k.gone), 1);
    assert!(tick_for(&mut there, 30).iter().all(|t| !t.editor_closed), "what Moody closed is not news");
    // By the user, with the window's close button.
    there.open_editor("Test Editor — Bass", None).unwrap();
    assert_eq!(there.editor_try(EditorTry::Close), None);
    let ticks = tick_until(&mut there, "the window's closing arrives", |t| t.editor_closed);
    assert_eq!(ticks.iter().filter(|t| t.editor_closed).count(), 1);
    assert!(!there.editor_is_open());
    assert_eq!((there.editor_title(), there.editor_place(), there.editor_look(false, None)), (None, None, None));
    let said = calls(&there, &k.bundle);
    assert_eq!(said[said.len() - 2..], k.closed);
    assert_eq!((count(&said, k.made), count(&said, k.gone)), (2, 2));
    // Closing it again destroys nothing more, and says nothing more.
    there.close_editor();
    assert!(tick_for(&mut there, 30).iter().all(|t| !t.editor_closed));
    assert_eq!(count(&calls(&there, &k.bundle), k.gone), 2);
    all_well(&there, &k);
}

both!(
    the_window_and_the_editor_in_a_helper_resize_each_other_within_what_the_plugin_allows,
    a_vst3_window_and_view_in_a_helper_resize_each_other_within_what_the_plugin_allows,
    resizes
);

fn resizes(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    there.open_editor("Test Editor — Bass", Some((200.0, 700.0))).unwrap();
    // The user drags it larger than the plug-in goes: it stops at the plug-in's largest.
    assert_eq!(there.editor_try(EditorTry::WouldResize(2000.0, 2000.0)), Some(MAX));
    // The user's resize reaches the plug-in, which resizes its view.
    there.editor_try(EditorTry::Resize(500.0, 350.0));
    assert!(calls(&there, &k.bundle).contains(&k.sized.to_owned()), "{:?}", calls(&there, &k.bundle));
    assert_eq!(look(&there).views, [(500.0, 350.0)]);
    // The plug-in asks for a size: the window takes it, its top-left corner staying put.
    let place = look(&there).place;
    there.set_param(k.request, k.resize);
    until("the window has the size the plug-in asked for", || look(&there).content == ASKED);
    let seen = look(&there);
    assert_eq!((seen.views.as_slice(), seen.place), ([ASKED].as_slice(), place));
    there.tick();
    assert_eq!(there.editor_place(), Some(place));
    all_well(&there, &k);
}

fn key(text: &str, command: bool, shift: bool, repeat: bool) -> EditorTry {
    EditorTry::Key { text: text.into(), command, shift, repeat }
}

both!(
    space_and_command_keys_that_an_editor_in_a_helper_does_not_use_come_back_to_moody,
    space_and_command_keys_that_a_vst3_editor_in_a_helper_does_not_use_come_back_to_moody,
    keys_come_back
);

fn keys_come_back(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    there.open_editor("Test Editor — Bass", None).unwrap();
    // The test plug-ins' views use no keys: Space goes up to the window's own view.
    there.editor_try(key(" ", false, false, false));
    there.editor_try(key(" ", false, false, true));
    let mut ticks = tick_until(&mut there, "Space arrives", |t| t.space > 0);
    ticks.extend(tick_for(&mut there, 50));
    assert_eq!(ticks.iter().map(|t| t.space).sum::<u32>(), 1, "held down, it is still one press");
    assert!(ticks.iter().all(|t| t.keys.is_empty()));
    // Keys with ⌘ have no menu bar to go on to in a helper: they are Moody's, as its keymap
    // writes them. Held down they come once.
    for press in
        [key("s", true, false, false), key("s", true, false, true), key("Z", true, true, false), key("+", true, false, false)]
    {
        there.editor_try(press);
    }
    let mut keys = Vec::new();
    until("the keys with ⌘ arrive", || {
        keys.extend(there.tick().keys);
        keys.len() >= 3
    });
    keys.extend(tick_for(&mut there, 50).into_iter().flat_map(|t| t.keys));
    assert_eq!(keys, ["cmd+s", "cmd+shift+z", "cmd+="]);
    assert!(there.editor_is_open());
    // ⌘W closes the window in front, which is the editor's.
    there.editor_try(key("w", true, false, false));
    let ticks = tick_until(&mut there, "⌘W closes the editor", |t| t.editor_closed);
    assert!(ticks.iter().all(|t| t.keys.is_empty()) && !there.editor_is_open());
    all_well(&there, &k);
}

both!(
    the_host_bar_over_an_editor_in_a_helper_names_the_track_and_its_switch_comes_back_to_moody,
    the_host_bar_over_a_vst3_editor_in_a_helper_names_the_track_and_its_switch_comes_back_to_moody,
    host_bar
);

fn host_bar(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    // Told before the editor opens, it goes with the opening.
    there.set_editor_bar(&EditorBar { track: "Bass".into(), ..EditorBar::default() });
    there.open_editor("Test Editor — Bass", None).unwrap();
    assert_eq!(look(&there).bar, ("Bass".into(), true));
    // Told while it is open, it arrives by itself.
    there.set_editor_bar(&EditorBar { track: "Bass Two".into(), works: false, ..EditorBar::default() });
    until("the bar is told", || look(&there).bar == ("Bass Two".into(), false));
    // A press on its switch comes back once.
    there.editor_try(EditorTry::Bypass);
    let mut ticks = tick_until(&mut there, "the press arrives", |t| t.bypass > 0);
    ticks.extend(tick_for(&mut there, 50));
    assert_eq!(ticks.iter().map(|t| t.bypass).sum::<u32>(), 1);
    assert!(there.editor_is_open() && ticks.iter().all(|t| !t.editor_closed));
    all_well(&there, &k);
}

both!(
    a_plugin_in_a_helper_without_an_editor_opens_none_and_one_that_cannot_be_made_is_reported,
    a_vst3_plugin_in_a_helper_without_an_editor_opens_none_and_one_that_cannot_be_made_is_reported,
    no_editor
);

fn no_editor(g: Gain) {
    let k = kit(g);
    let mut none = hosted(&k.bundle, k.gain);
    // CLAP says so; VST3 tells only when asked for its view, and is not asked again.
    assert_eq!(none.has_editor(), g.format == PluginFormat::Vst3);
    assert!(none.open_editor("Test Gain", None).unwrap_err().0.contains("has no editor"));
    assert!(!none.has_editor() && !none.editor_is_open());
    assert_eq!((none.editor_title(), none.editor_look(false, None)), (None, None));
    assert!(none.open_editor("Test Gain", None).unwrap_err().0.contains("has no editor"));
    behaved(&none, &k.bundle);

    let mut broken = hosted(&k.bundle, k.broken);
    assert!(broken.has_editor(), "it says it has one");
    let e = broken.open_editor("Test Broken Editor", None).unwrap_err();
    assert!(e.0.contains("could not open its editor"), "{e}");
    assert!(!broken.editor_is_open());
    assert_eq!((broken.editor_title(), broken.editor_place(), broken.editor_look(false, None)), (None, None, None));
    assert_eq!(count(&calls(&broken, &k.bundle), k.gone), 0, "what was never made is not destroyed");
    assert!(tick_for(&mut broken, 30).iter().all(|t| !t.editor_closed));
    assert!(broken.has_editor(), "it has one; it failed this time");
    behaved(&broken, &k.bundle);

    // Through `Plugins`, as the window asks.
    let Kit { dir, bundle, gain, .. } = k;
    let mut s = studio_in_helpers(dir.unwrap(), Session::new(Project::new()));
    let track = s.track(s.noise, |_| {});
    s.act("fx.add", json!({ "kind": format!("{}:{gain}", g.format.prefix()), "track": track.to_string() }));
    let fx = s.fx(track)[0].id;
    assert!(helper_of(&s, fx).is_some());
    if g.format == PluginFormat::Vst3 {
        assert!(s.plugins.open_editor(fx, "Test Gain — Track").is_err());
    }
    assert!(!s.plugins.has_editor(fx));
    assert_eq!(s.plugins.open_editor(fx, "Test Gain — Track"), Ok(false));
    assert_eq!(s.plugins.editors_open(), 0);
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

both!(
    an_editor_in_a_helper_goes_with_its_helper_and_is_reported_closed_once,
    a_vst3_editor_in_a_helper_goes_with_its_helper_and_is_reported_closed_once,
    dies
);

fn dies(g: Gain) {
    let k = kit(g);
    let mut there = hosted(&k.bundle, k.editor);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    there.open_editor("Test Editor — Bass", None).unwrap();
    // A click in its editor makes the helper the active app: that is told, and wakes a
    // window that may not be drawing while Moody is not the active one.
    let woken = Arc::new(AtomicBool::new(false));
    there.set_waker(Some(Arc::new({
        let woken = woken.clone();
        move || woken.store(true, Ordering::SeqCst)
    })));
    assert!(!there.helper_active());
    there.editor_try(EditorTry::Active(true));
    until("the window is woken", || woken.load(Ordering::SeqCst));
    until("the helper says it is the active app", || there.helper_active());
    let pid = there.helper_pid().unwrap();
    signal(pid, libc::SIGKILL);
    let mut ticks = tick_until(&mut there, "its editor is reported closed", |t| t.editor_closed);
    ticks.extend(tick_for(&mut there, 50));
    assert_eq!(ticks.iter().filter(|t| t.editor_closed).count(), 1);
    assert!(!there.editor_is_open() && !there.has_editor() && !there.helper_active());
    assert_eq!((there.editor_title(), there.editor_place(), there.editor_look(false, None)), (None, None, None));
    assert!(there.failure().is_some());
    // What is asked of its editor now fails or does nothing, at once.
    let asked = Instant::now();
    assert!(there.open_editor("Test Editor — Bass", None).is_err());
    there.close_editor();
    there.editors_away(true);
    assert_eq!(there.editor_try(EditorTry::Close), None);
    assert!(asked.elapsed() < Duration::from_secs(2));
    until("its process, and with it its window, is gone", || !runs(pid));
}

/// A studio of helpers with the bundle of editors installed, a track, and the plug-in with
/// an editor on it.
fn studio(g: Gain) -> (Studio, Kit, TrackId, FxId) {
    let mut k = kit(g);
    let mut s = studio_in_helpers(k.dir.take().unwrap(), Session::new(Project::new()));
    let noise = s.noise;
    let track = s.track(noise, |_| {});
    let fx = add(&mut s, g, track, k.editor);
    (s, k, track, fx)
}

fn add(s: &mut Studio, g: Gain, track: TrackId, id: &str) -> FxId {
    s.act("fx.add", json!({ "kind": format!("{}:{id}", g.format.prefix()), "track": track.to_string() }));
    let fx = s.fx(track).last().unwrap().id;
    assert!(s.plugins.is_running(fx) && helper_of(s, fx).is_some());
    fx
}

fn seen(s: &Studio, fx: FxId) -> Option<EditorLook> {
    s.plugins.with_handle(fx, |h| h.editor_look(false, None)).flatten()
}

fn try_it(s: &Studio, fx: FxId, what: EditorTry) {
    s.plugins.with_handle(fx, |h| h.editor_try(what)).expect("the plug-in runs");
}

both!(
    in_a_project_an_editor_in_a_helper_is_opened_where_it_was_last_kept_through_a_restart_and_closed_with_its_slot,
    in_a_project_a_vst3_editor_in_a_helper_is_opened_where_it_was_last_kept_through_a_restart_and_closed_with_its_slot,
    in_a_project
);

fn in_a_project(g: Gain) {
    let (mut s, k, _track, fx) = studio(g);
    assert!(s.plugins.has_editor(fx) && !s.plugins.editor_is_open(fx));
    assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
    assert!(s.plugins.editor_is_open(fx));
    assert_eq!(s.plugins.editors_open(), 1);
    assert_eq!(s.plugins.editor_wake(), None, "the helper fires its editor's timers itself");
    assert_eq!(seen(&s, fx).unwrap().title, "Test Editor — Track");
    // The user moves the window: where it was is where it opens next.
    try_it(&s, fx, EditorTry::MoveTo(120.0, 640.0));
    until("the window's new place is known here", || {
        s.frame();
        s.plugins.with_handle(fx, |h| h.editor_place()).flatten() == Some((120.0, 640.0))
    });
    s.plugins.close_editor(fx);
    assert!(!s.plugins.editor_is_open(fx) && seen(&s, fx).is_none());
    assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
    assert_eq!(seen(&s, fx).unwrap().place, (120.0, 640.0));

    // Space and a key with ⌘ that the plug-in does not use are the window's to act on.
    try_it(&s, fx, key(" ", false, false, false));
    try_it(&s, fx, key("s", true, false, false));
    let (mut space, mut keys) = (0, Vec::new());
    until("Space and ⌘S reach the host", || {
        s.frame();
        space += s.plugins.take_editor_space();
        keys.extend(s.plugins.take_editor_keys());
        space > 0 && !keys.is_empty()
    });
    assert_eq!((space, keys), (1, vec!["cmd+s".to_owned()]));

    // A restart keeps the editor open.
    s.engine.play();
    s.wait(0.05);
    let activations = s.value(fx, PARAM_ACTIVATIONS).unwrap();
    s.plugins.set_param(fx, PARAM_RESTART, 1.0);
    until("it was restarted", || {
        s.wait(0.02);
        s.value(fx, PARAM_ACTIVATIONS).is_some_and(|a| a > activations)
    });
    assert!(s.plugins.editor_is_open(fx), "with its editor open");
    let said = s.plugins.with_handle(fx, |h| calls(h, &k.bundle)).unwrap();
    assert_eq!((count(&said, k.made), count(&said, k.gone)), (2, 1), "{said:?}");
    s.plugins.with_handle(fx, |h| all_well(h, &k));

    // Its slot removed, the editor goes, and the helper with it; back with an undo, closed.
    let pid = helper_of(&s, fx).unwrap();
    s.act("fx.remove", json!({ "fx": fx.to_string() }));
    until("its slot's instance is let go of", || {
        s.wait(0.02);
        !s.plugins.is_running(fx)
    });
    assert_eq!(s.plugins.editors_open(), 0);
    until("its helper, and with it its window, is gone", || !runs(pid));
    assert!(s.session.undo());
    s.frame();
    s.loaded();
    assert!(s.plugins.is_running(fx) && !s.plugins.editor_is_open(fx) && s.plugins.has_editor(fx));
    assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
    assert_eq!(seen(&s, fx).unwrap().place, (120.0, 640.0), "where that slot's was last");

    // Its helper dies with the editor open: the plug-in is loaded again by itself, and its
    // editor is open again where it was.
    let pid = helper_of(&s, fx).unwrap();
    try_it(&s, fx, EditorTry::MoveTo(300.0, 500.0));
    until("the window's new place is known here", || {
        s.frame();
        s.plugins.with_handle(fx, |h| h.editor_place()).flatten() == Some((300.0, 500.0))
    });
    signal(pid, libc::SIGKILL);
    until("its editor went with its helper", || {
        s.wait(0.02);
        !s.plugins.editor_is_open(fx)
    });
    until("it runs again in a new helper with its editor open", || {
        s.wait(0.02);
        helper_of(&s, fx).is_some_and(|new| new != pid) && s.plugins.editor_is_open(fx)
    });
    let again = seen(&s, fx).unwrap();
    assert_eq!((again.title.as_str(), again.place), ("Test Editor — Track", (300.0, 500.0)));
    assert_eq!(s.plugins.editors_open(), 1);
    s.plugins.with_handle(fx, |h| all_well(h, &k));
}

both!(
    editors_in_helpers_go_off_the_screen_when_neither_moody_nor_a_helper_is_active_and_come_back,
    vst3_editors_in_helpers_go_off_the_screen_when_neither_moody_nor_a_helper_is_active_and_come_back,
    away_and_back
);

fn away_and_back(g: Gain) {
    let (mut s, k, track, a) = studio(g);
    let b = add(&mut s, g, track, k.editor);
    for fx in [a, b] {
        assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
    }
    let away = |s: &Studio, fxs: &[FxId]| -> Vec<bool> { fxs.iter().map(|fx| seen(s, *fx).unwrap().away).collect() };
    let active = |s: &Studio, fx: FxId| s.plugins.with_handle(fx, |h| h.helper_active()).unwrap();
    // More than the moment that neither may be active for.
    let moment = Duration::from_millis(250);
    s.frame();
    assert!(!s.plugins.editors_away() && away(&s, &[a, b]) == [false, false]);
    assert_eq!(s.plugins.editor_wake(), None);

    // Another app comes to the front: after a moment, not at once, both are told to go.
    s.plugins.set_app_active(false);
    s.frame();
    assert!(!s.plugins.editors_away());
    let wake = s.plugins.editor_wake().expect("the window is to come round when the moment is over");
    assert!(wake <= Duration::from_millis(150), "{wake:?}");
    std::thread::sleep(wake + Duration::from_millis(20));
    s.frame();
    assert!(s.plugins.editors_away());
    assert_eq!(away(&s, &[a, b]), [true, true]);
    assert_eq!(s.plugins.editor_wake(), None);
    assert!(s.plugins.editor_is_open(a) && s.plugins.editor_is_open(b), "off the screen, not closed");

    // The user clicks one of the editors: its helper is the active app, and both are back.
    try_it(&s, a, EditorTry::Active(true));
    until("the helper's being active is known here", || {
        s.frame();
        active(&s, a)
    });
    assert!(!s.plugins.editors_away());
    assert_eq!(away(&s, &[a, b]), [false, false]);

    // From the editor back to Moody: through neither, for less than the moment.
    try_it(&s, a, EditorTry::Active(false));
    until("the helper's no longer being active is known here", || {
        s.frame();
        !active(&s, a)
    });
    s.plugins.set_app_active(true);
    s.frame();
    std::thread::sleep(moment);
    s.frame();
    assert!(!s.plugins.editors_away() && away(&s, &[a, b]) == [false, false]);
    // And from Moody to the other editor.
    s.plugins.set_app_active(false);
    s.frame();
    try_it(&s, b, EditorTry::Active(true));
    until("the other helper's being active is known here", || {
        s.frame();
        active(&s, b)
    });
    std::thread::sleep(moment);
    s.frame();
    assert!(!s.plugins.editors_away() && away(&s, &[a, b]) == [false, false]);

    // Neither again. A plug-in that arrives meanwhile keeps its editor off the screen too.
    try_it(&s, b, EditorTry::Active(false));
    until("both are off the screen again", || {
        s.frame();
        s.plugins.editors_away()
    });
    let c = add(&mut s, g, track, k.editor);
    assert_eq!(s.plugins.open_editor(c, "Test Editor — Track"), Ok(true));
    assert_eq!(away(&s, &[a, b, c]), [true, true, true]);
    // Back in Moody.
    s.plugins.set_app_active(true);
    s.frame();
    assert!(!s.plugins.editors_away());
    assert_eq!(away(&s, &[a, b, c]), [false, false, false]);
    for fx in [a, b, c] {
        s.plugins.with_handle(fx, |h| all_well(h, &k));
    }
}

#[test]
fn a_clap_editor_in_a_helper_hides_and_shows_itself_and_its_timers_fire_there_while_it_is_open() {
    let k = kit(CLAP);
    let mut there = hosted(&k.bundle, k.editor);
    let ticks = |there: &PluginHandle| there.param_value(PARAM_TICKS).unwrap();
    assert_eq!(ticks(&there), 0.0);
    there.open_editor("Test Editor — Bass", None).unwrap();
    assert_eq!(there.next_timer(), None, "nothing to tick for here");
    // Its 10 ms timer fires in the helper, whether or not anything ticks here.
    until("its timer has fired a few times", || ticks(&there) >= 4.0);
    // The plug-in hides its editor, and shows it again.
    there.set_param(PARAM_GUI_REQUEST, gui::HIDE);
    until("its hiding is known here", || {
        there.tick();
        !there.editor_is_open()
    });
    assert_eq!(calls(&there, &k.bundle).last().map(String::as_str), Some("hide"));
    assert_eq!(there.editor_title(), Some("Test Editor — Bass"), "hidden, not closed");
    there.set_param(PARAM_GUI_REQUEST, gui::SHOW);
    until("its showing is known here", || {
        there.tick();
        there.editor_is_open()
    });
    assert_eq!(calls(&there, &k.bundle).last().map(String::as_str), Some("show"));
    // Opening a hidden one shows it.
    there.set_param(PARAM_GUI_REQUEST, gui::HIDE);
    until("hidden again", || {
        there.tick();
        !there.editor_is_open()
    });
    there.open_editor("Test Editor — Bass", None).unwrap();
    assert!(there.editor_is_open());
    assert_eq!(count(&calls(&there, &k.bundle), "create"), 1);
    // Closed, its timer is gone: the count stands still.
    there.close_editor();
    std::thread::sleep(Duration::from_millis(100));
    let stopped = ticks(&there);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(ticks(&there), stopped);
    all_well(&there, &k);
}

#[test]
fn a_clap_editor_that_only_floats_opens_in_a_helper_as_the_plugins_own_window_and_can_close_it() {
    let k = kit(CLAP);
    let mut there = hosted(&k.bundle, "moody.test.editor-floating");
    assert!(there.has_editor());
    there.open_editor("Test Floating Editor — Bass", None).unwrap();
    assert!(there.editor_is_open());
    assert_eq!((there.editor_place(), there.editor_look(false, None)), (None, None), "the window is the plug-in's");
    assert_eq!(calls(&there, &k.bundle), ["create floating", "suggest_title Test Floating Editor — Bass", "show"]);
    // The plug-in's window was closed, and it destroyed its editor.
    there.set_param(PARAM_GUI_REQUEST, gui::CLOSED);
    tick_until(&mut there, "its closing arrives", |t| t.editor_closed);
    assert!(!there.editor_is_open() && there.editor_title().is_none());
    let said = calls(&there, &k.bundle);
    assert_eq!(said.last().map(String::as_str), Some("destroy"));
    assert_eq!(count(&said, "hide"), 0, "what closed itself is not hidden");
    all_well(&there, &k);
}
