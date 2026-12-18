//! Plug-in editors (`clap.gui`) in windows of Moody's, driven as the window drives them.
//!
//! AppKit works on the main thread only, and libtest runs tests on threads of its own, so
//! this binary has no harness (`harness = false` in Cargo.toml): `main` runs the tests one
//! after another on the main thread. The windows are made but kept off the screen, so
//! nothing flashes at whoever sits at the machine. `MOODY_LOOK=1` writes what the first
//! editor window holds to `target/tmp/look/editor/editor.png`.

#[path = "it/common/mod.rs"]
mod common;

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n");
}

#[cfg(target_os = "macos")]
mod mac {
    use super::common::studio::*;
    use super::common::*;
    use moody_core::Session;
    use moody_model::{FxId, Project, TrackId};
    use moody_plugins::{EditorBar, PluginHandle, Tick, keep_editors_off_screen};
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSApplication, NSBitmapImageFileType, NSColor, NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow,
        NSWindowButton, NSWindowDelegate, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    type Test = (&'static str, fn());

    const TESTS: &[Test] = &[
        ("an_editor_opens_in_a_window_of_its_own_holding_the_plugins_view_at_its_size", opens_in_a_window),
        ("closing_the_window_destroys_the_editor_once_on_the_main_thread", closing_destroys_once),
        ("the_window_and_the_editor_resize_each_other_within_what_the_plugin_allows", resize_both_ways),
        ("timers_fire_while_ticking_and_stop_with_the_editor", timers_fire),
        ("opening_an_open_editor_again_brings_its_one_window_forward", open_twice),
        ("dropping_the_handle_with_its_editor_open_closes_the_editor_before_the_plugin_goes", drop_handle),
        ("removing_the_slot_or_closing_the_project_closes_its_editor", remove_slot),
        ("a_restart_keeps_the_editor_open_and_ticking", restart_keeps_editor),
        ("an_editor_window_opens_where_that_slots_was_last", place_remembered),
        ("a_plugin_without_an_editor_opens_none", no_editor),
        ("an_editor_that_cannot_be_created_is_reported_not_crashed", broken_editor),
        ("space_that_the_plugin_does_not_use_goes_to_the_transport", space_to_transport),
        ("the_plugin_can_hide_and_show_its_editor", hide_and_show),
        ("a_host_bar_over_the_editor_bypasses_names_the_track_and_closes", host_bar),
        ("an_editor_that_only_floats_gets_a_window_of_its_own_and_can_close_it", floating_editor),
        ("an_editor_opens_only_on_the_main_thread", only_on_main_thread),
        ("a_vst3_editor_opens_in_a_window_of_its_own_holding_the_plugins_view_at_its_size", v3::opens_in_a_window),
        ("closing_a_vst3_editors_window_removes_its_view_once_on_the_main_thread", v3::closing_removes_once),
        ("a_vst3_window_and_view_resize_each_other_within_what_the_plugin_allows", v3::resize_both_ways),
        ("dropping_a_vst3_handle_with_its_editor_open_closes_the_editor_before_the_plugin_goes", v3::drop_handle),
        ("removing_a_vst3_slot_closes_its_editor_and_a_restart_keeps_it", v3::remove_and_restart),
        ("a_vst3_plugin_without_an_editor_says_so_when_asked_and_is_not_asked_again", v3::no_editor),
        ("a_vst3_editor_that_cannot_be_attached_is_reported_not_crashed", v3::broken_editor),
        ("space_that_a_vst3_editor_does_not_use_goes_to_the_transport", v3::space_to_transport),
        ("a_vst3_editor_opens_only_on_the_main_thread", v3::only_on_main_thread),
    ];

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("the tests run on the main thread");
        let _ = NSApplication::sharedApplication(mtm);
        keep_editors_off_screen(true);
        let filters: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
        let chosen: Vec<&Test> =
            TESTS.iter().filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| name.contains(f.as_str()))).collect();
        println!("\nrunning {} test{}", chosen.len(), if chosen.len() == 1 { "" } else { "s" });
        let mut failed = Vec::new();
        for (name, test) in &chosen {
            let ok = std::panic::catch_unwind(test).is_ok();
            println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
            if !ok {
                failed.push(*name);
            }
        }
        let filtered = TESTS.len() - chosen.len();
        if !failed.is_empty() {
            println!("\nfailures:\n    {}", failed.join("\n    "));
        }
        let verdict = if failed.is_empty() { "ok" } else { "FAILED" };
        println!(
            "\ntest result: {verdict}. {} passed; {} failed; 0 ignored; 0 measured; {filtered} filtered out\n",
            chosen.len() - failed.len(),
            failed.len()
        );
        if !failed.is_empty() {
            std::process::exit(101);
        }
    }

    const EDITOR: &str = "moody.test.editor";

    fn load(id: &str) -> (crate::common::Bundles, PathBuf, PluginHandle) {
        let (dir, path) = editors();
        let handle = PluginHandle::load(&path, id).unwrap();
        (dir, path, handle)
    }

    fn opened(id: &str) -> (crate::common::Bundles, PathBuf, PluginHandle, Retained<NSWindow>) {
        let (dir, path, mut handle) = load(id);
        handle.open_editor("Test Editor — Bass", None).unwrap();
        let window = handle.editor_window().expect("an embedded editor has a window of Moody's");
        (dir, path, handle, window)
    }

    fn content(window: &NSWindow) -> (f64, f64) {
        let size = window.contentRectForFrameRect(window.frame()).size;
        (size.width, size.height)
    }

    /// The views in the window's content view: the plug-in's.
    fn views(window: &NSWindow) -> Vec<Retained<NSView>> {
        window.contentView().unwrap().subviews().to_vec()
    }

    fn view_size(view: &NSView) -> (f64, f64) {
        let size = view.frame().size;
        (size.width, size.height)
    }

    /// Ticks the handle as the window would, every 2 ms for `secs`.
    fn tick_for(handle: &mut PluginHandle, secs: f64) -> Vec<Tick> {
        let until = Instant::now() + Duration::from_secs_f64(secs);
        let mut ticks = vec![handle.tick()];
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
            ticks.push(handle.tick());
        }
        ticks
    }

    fn value(handle: &PluginHandle, param: u32) -> f64 {
        handle.param_value(param).unwrap()
    }

    /// Every editor call came on the main thread, and the plug-in counted none that did not.
    fn all_on_main(path: &Path, handle: Option<&PluginHandle>) {
        let calls = gui_calls(path);
        assert!(calls.iter().all(|c| !c.contains("off the main thread")), "{calls:?}");
        if let Some(handle) = handle {
            assert_eq!(value(handle, PARAM_GUI_THREAD_ERRORS), 0.0);
        }
    }

    fn count(calls: &[String], call: &str) -> usize {
        calls.iter().filter(|c| *c == call).count()
    }

    fn opens_in_a_window() {
        let (_dir, path, handle, window) = opened(EDITOR);
        assert_eq!(window.title().to_string(), "Test Editor — Bass");
        assert_eq!(content(&window), gui::SIZE);
        let views = views(&window);
        assert_eq!(views.len(), 1, "the plug-in's view is the one in our content view");
        assert_eq!(view_size(&views[0]), gui::SIZE);
        let style = window.styleMask();
        assert!(style.contains(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable));
        assert!(!window.isVisible(), "kept off the screen in tests");
        // At the level of Moody's own windows (0), not floating above them, and not hiding
        // while Moody is in the background.
        assert_eq!(window.level(), 0);
        assert!(!window.hidesOnDeactivate());
        assert!(handle.editor_is_open());
        assert_eq!(
            gui_calls(&path),
            ["is_api_supported", "create", "get_size", "can_resize", "get_resize_hints", "set_parent", "show"]
        );
        all_on_main(&path, Some(&handle));

        // What the window shows is the plug-in's view, in its colour, edge to edge.
        let view = window.contentView().unwrap();
        let bounds = view.bounds();
        let rep = view.bitmapImageRepForCachingDisplayInRect(bounds).unwrap();
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        if std::env::var_os("MOODY_LOOK").is_some() {
            // SAFETY: an empty dictionary of properties is what PNG takes.
            let png =
                unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.unwrap();
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/look/editor");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("editor.png"), png.to_vec()).unwrap();
        }
        // The pixels are in the colour space of the screen the window would be on, though
        // `colorAtX_y` labels them generic RGB: so the plug-in's colour is taken there too.
        let (r, g, b) = gui::COLOUR;
        let want = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).colorUsingColorSpace(&rep.colorSpace()).unwrap();
        let want = (want.redComponent(), want.greenComponent(), want.blueComponent());
        let (w, h) = (rep.pixelsWide(), rep.pixelsHigh());
        assert!(w as f64 >= gui::SIZE.0 && h as f64 >= gui::SIZE.1);
        for (x, y) in [(1, 1), (w / 2, h / 2), (w - 2, h - 2)] {
            let got = rep.colorAtX_y(x, y).unwrap();
            let got = (got.redComponent(), got.greenComponent(), got.blueComponent());
            let near = |a: f64, b: f64| (a - b).abs() < 1.5 / 255.0;
            assert!(near(got.0, want.0) && near(got.1, want.1) && near(got.2, want.2), "{got:?} at {x}, {y}; want {want:?}");
        }
    }

    fn closing_destroys_once() {
        let (_dir, path, mut handle, window) = opened(EDITOR);
        // What the close button does.
        window.performClose(None);
        let ticks = tick_for(&mut handle, 0.0);
        assert!(ticks.iter().any(|t| t.editor_closed));
        assert!(!handle.editor_is_open() && handle.editor_window().is_none());
        let calls = gui_calls(&path);
        assert_eq!(calls[calls.len() - 2..], ["hide", "destroy"]);
        assert_eq!(count(&calls, "destroy"), 1);
        assert!(views(&window).is_empty(), "the plug-in took its view away");
        assert!(window.delegate().is_none(), "the window calls nothing any more");
        all_on_main(&path, Some(&handle));
        // Closing it again, and dropping it, destroy nothing more.
        handle.close_editor();
        drop(handle);
        assert_eq!(count(&gui_calls(&path), "destroy"), 1);
    }

    fn resize_both_ways() {
        let (_dir, path, mut handle, window) = opened(EDITOR);
        let delegate = window.delegate().unwrap();
        // The user drags it larger than the plug-in goes: it stops at the plug-in's largest.
        let frame = delegate.windowWillResize_toSize(&window, NSSize::new(2000.0, 2000.0));
        let allowed = window.contentRectForFrameRect(NSRect::new(NSPoint::ZERO, frame)).size;
        assert_eq!((allowed.width, allowed.height), gui::MAX);
        // The user's resize reaches the plug-in, which resizes its view.
        window.setContentSize(NSSize::new(500.0, 350.0));
        assert!(gui_calls(&path).contains(&"set_size 500x350".to_string()), "{:?}", gui_calls(&path));
        assert_eq!(view_size(&views(&window)[0]), (500.0, 350.0));

        // The plug-in asks for a size: the window takes it, its top-left corner staying put.
        let place = handle.editor_place().unwrap();
        handle.set_param(PARAM_GUI_REQUEST, gui::RESIZE);
        tick_for(&mut handle, 0.05);
        assert_eq!(content(&window), gui::ASKED);
        assert_eq!(view_size(&views(&window)[0]), gui::ASKED);
        assert_eq!(handle.editor_place().unwrap(), place);
        all_on_main(&path, Some(&handle));
    }

    fn timers_fire() {
        let (_dir, path, mut handle, _window) = opened(EDITOR);
        assert_eq!(value(&handle, PARAM_TICKS), 0.0);
        assert!(handle.next_timer().is_some());
        tick_for(&mut handle, 0.1);
        let ticked = value(&handle, PARAM_TICKS);
        assert!(ticked >= 4.0, "a 10 ms timer fired {ticked} times in 100 ms");
        // Timers fire from `tick` alone.
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(value(&handle, PARAM_TICKS), ticked);
        handle.close_editor();
        assert!(handle.next_timer().is_none(), "the editor unregistered its timer");
        let closed = value(&handle, PARAM_TICKS);
        tick_for(&mut handle, 0.05);
        assert_eq!(value(&handle, PARAM_TICKS), closed);
        all_on_main(&path, Some(&handle));
    }

    fn open_twice() {
        let (_dir, path, mut handle, window) = opened(EDITOR);
        handle.open_editor("Test Editor — Drums", None).unwrap();
        let again = handle.editor_window().unwrap();
        assert!(Retained::as_ptr(&window) == Retained::as_ptr(&again), "one window");
        assert_eq!(window.title().to_string(), "Test Editor — Drums");
        assert_eq!(count(&gui_calls(&path), "create"), 1);
        assert_eq!(views(&window).len(), 1);
    }

    fn drop_handle() {
        let (_dir, path, mut handle, window) = opened(EDITOR);
        // With its audio half alive and active, as in the engine.
        let mut fx = handle.take_fx().unwrap();
        moody_plugins::Fx::prepare(&mut fx, 48000.0, 256);
        drop(handle);
        let calls = gui_calls(&path);
        assert_eq!(calls[calls.len() - 2..], ["hide", "destroy"]);
        assert!(views(&window).is_empty() && window.delegate().is_none());
        drop(fx);
        all_on_main(&path, None);
    }

    /// A studio with the plug-ins that have editors installed, and a track.
    fn studio() -> (Studio, PathBuf, TrackId) {
        let (dir, path) = editors();
        let mut studio = Studio::with(dir, Session::new(Project::new()));
        let noise = studio.noise;
        let track = studio.track(noise, |_| {});
        (studio, path, track)
    }

    fn add(studio: &mut Studio, track: TrackId, id: &str) -> FxId {
        studio.act("fx.add", json!({ "kind": format!("clap:{id}"), "track": track.to_string() }));
        let fx = studio.fx(track).last().unwrap().id;
        assert!(studio.plugins.is_running(fx));
        fx
    }

    fn remove_slot() {
        let (mut s, path, track) = studio();
        let fx = add(&mut s, track, EDITOR);
        assert_eq!(s.plugins.editor_wake(), None, "no editor, no waking");
        assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
        assert_eq!(s.plugins.editors_open(), 1);
        let wake = s.plugins.editor_wake().unwrap();
        assert!(wake >= Duration::from_millis(30), "{wake:?}: not faster than a frame every 30 ms");
        s.wait(0.05);
        s.act("fx.remove", json!({ "fx": fx.to_string() }));
        for _ in 0..5 {
            s.wait(0.02);
        }
        assert!(!s.plugins.is_running(fx));
        assert_eq!(s.plugins.editors_open(), 0);
        assert_eq!(count(&gui_calls(&path), "destroy"), 1);
        // Back with an undo, closed; open again, then the project goes with it open.
        assert!(s.session.undo());
        s.frame();
        s.loaded();
        assert!(s.plugins.is_running(fx) && !s.plugins.editor_is_open(fx));
        assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
        // The bundle must outlive the studio, to be asked for its calls.
        let _bundles = s.close();
        let calls = gui_calls(&path);
        assert_eq!((count(&calls, "create"), count(&calls, "destroy")), (2, 2));
        assert_eq!(calls.last().map(String::as_str), Some("destroy"));
        all_on_main(&path, None);
    }

    fn restart_keeps_editor() {
        let (mut s, path, track) = studio();
        let fx = add(&mut s, track, EDITOR);
        s.plugins.open_editor(fx, "Test Editor — Track").unwrap();
        let activations = s.value(fx, PARAM_ACTIVATIONS).unwrap();
        s.plugins.set_param(fx, PARAM_RESTART, 1.0);
        for _ in 0..5 {
            s.wait(0.02);
        }
        assert!(s.value(fx, PARAM_ACTIVATIONS).unwrap() > activations, "it was restarted");
        assert!(s.plugins.editor_is_open(fx));
        let ticks = s.value(fx, PARAM_TICKS).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        s.frame();
        assert!(s.value(fx, PARAM_TICKS).unwrap() > ticks);
        assert_eq!(count(&gui_calls(&path), "create"), 1);
        assert_eq!(s.value(fx, PARAM_GUI_THREAD_ERRORS), Some(0.0));
        all_on_main(&path, None);
    }

    fn place_remembered() {
        let (mut s, _path, track) = studio();
        let fx = add(&mut s, track, EDITOR);
        s.plugins.open_editor(fx, "Test Editor — Track").unwrap();
        let window = s.plugins.with_handle(fx, |h| h.editor_window()).flatten().unwrap();
        window.setFrameTopLeftPoint(NSPoint::new(120.0, 640.0));
        s.frame();
        s.plugins.close_editor(fx);
        s.plugins.open_editor(fx, "Test Editor — Track").unwrap();
        let again = s.plugins.with_handle(fx, |h| h.editor_place()).flatten().unwrap();
        assert_eq!(again, (120.0, 640.0));
    }

    fn no_editor() {
        let (_dir, path, mut handle) = load("moody.test.gain");
        assert!(!handle.has_editor());
        assert!(handle.open_editor("Test Gain", None).unwrap_err().0.contains("has no editor"));
        let (mut s, _, track) = studio();
        let fx = add(&mut s, track, "moody.test.gain");
        assert!(!s.plugins.has_editor(fx));
        assert_eq!(s.plugins.open_editor(fx, "Test Gain — Track"), Ok(false));
        assert_eq!(s.plugins.open_editor(FxId::new(), "Nothing"), Ok(false), "a slot that does not run");
        assert!(gui_calls(&path).is_empty());
    }

    fn broken_editor() {
        let (_dir, path, mut handle) = load("moody.test.editor-broken");
        assert!(handle.has_editor(), "it says it has one");
        let e = handle.open_editor("Test Broken Editor", None).unwrap_err();
        assert!(e.0.contains("could not open its editor"), "{e}");
        assert!(handle.editor_window().is_none() && !handle.editor_is_open());
        assert_eq!(count(&gui_calls(&path), "destroy"), 0, "what was never created is not destroyed");
        tick_for(&mut handle, 0.02);
        drop(handle);
        all_on_main(&path, None);
    }

    fn key(window: &NSWindow, text: &str, held: NSEventModifierFlags, repeat: bool) -> Retained<NSEvent> {
        let text = NSString::from_str(text);
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            held,
            0.0,
            window.windowNumber(),
            None,
            &text,
            &text,
            repeat,
            49,
        )
        .unwrap()
    }

    fn space_to_transport() {
        let (_dir, _path, mut handle, window) = opened(EDITOR);
        let view = &views(&window)[0];
        // The test plug-in's view uses no keys: they go up the responder chain to ours.
        view.keyDown(&key(&window, " ", NSEventModifierFlags::empty(), false));
        view.keyDown(&key(&window, " ", NSEventModifierFlags::empty(), true));
        let space: u32 = tick_for(&mut handle, 0.0).iter().map(|t| t.space).sum();
        assert_eq!(space, 1, "held down, it is still one press");
        assert_eq!(handle.tick().space, 0);
    }

    /// A press of the left button at `at`, in the window's coordinates.
    fn press(window: &NSWindow, at: NSPoint) -> Retained<NSEvent> {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown,
            at,
            NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )
        .unwrap()
    }

    fn host_bar() {
        let (_dir, _path, mut handle, window) = opened(EDITOR);
        let ground = [0x40, 0x20, 0x60, 0xff];
        handle.set_editor_bar(&EditorBar { track: "Bass".into(), works: true, ground, ..EditorBar::default() });
        // The bar lies over the title bar, which the content (the plug-in's alone) is under.
        assert_eq!(content(&window), gui::SIZE);
        let frame = window.frame().size;
        let title_h = frame.height - gui::SIZE.1;
        assert!(title_h >= 26.0, "a title bar {title_h} high, a document window's as the main window's, not a utility's");
        // SAFETY: the content view's superview is the window's frame view, held by it.
        let whole = unsafe { window.contentView().unwrap().superview() }.unwrap();
        let mid = frame.height - title_h / 2.0;
        let at = |x: f64| {
            let hit = whole.hitTest(NSPoint::new(x, mid)).expect("something is under the point");
            (hit.class().name().to_str().unwrap().to_owned(), hit)
        };
        // The system's lights on the left, as the main window has them; the bar after them.
        let close = window.standardWindowButton(NSWindowButton::CloseButton).expect("a close light");
        assert!(!close.isHidden(), "the close light is shown");
        let light = close.frame();
        let (on_light, _) = at(light.origin.x + light.size.width / 2.0);
        assert_ne!(on_light, "MoodyEditorHostBar", "the light is the system's");
        let zoom = window.standardWindowButton(NSWindowButton::ZoomButton).expect("a zoom light");
        assert!(!zoom.isEnabled(), "zoom is greyed: an editor's size is the plug-in's");
        let (_, bar) = at(frame.width / 2.0);
        // The bar spans the whole title bar under the lights, so nothing of the system's
        // shows round them; its switch comes after them (6 points on, 4 in, 9 to its middle).
        assert_eq!(bar.frame().origin.x, 0.0, "the bar is under the lights too");
        let switch_x = zoom.frame().origin.x + zoom.frame().size.width + 19.0;
        assert_eq!(at(switch_x).0, "MoodyEditorHostBar", "the switch is the bar's");
        assert_eq!(at(frame.width - 13.0).0, "MoodyEditorHostBar", "the right end is the bar's: no cross there");

        if std::env::var_os("MOODY_LOOK").is_some() {
            let bounds = whole.bounds();
            let rep = whole.bitmapImageRepForCachingDisplayInRect(bounds).unwrap();
            whole.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
            // SAFETY: an empty dictionary of properties is what PNG takes.
            let png =
                unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.unwrap();
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/look/editor");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("bar.png"), png.to_vec()).unwrap();
        }

        // The switch: a press is one bypass, told once.
        bar.mouseDown(&press(&window, NSPoint::new(switch_x, mid)));
        let bypass: u32 = tick_for(&mut handle, 0.0).iter().map(|t| t.bypass).sum();
        assert_eq!(bypass, 1);
        assert_eq!(handle.tick().bypass, 0);
        assert!(handle.editor_is_open(), "the switch does not close it");
        // A bar told the same again changes nothing; bypassed, it is told.
        handle.set_editor_bar(&EditorBar { track: "Bass".into(), works: false, ground, ..EditorBar::default() });
        assert!(!handle.editor_bar().works);
        // The system's close light closes it.
        // SAFETY: the light is the panel's own button, clicked as a hand would, with no sender.
        unsafe { close.performClick(None) };
        assert!(tick_for(&mut handle, 0.0).iter().any(|t| t.editor_closed));
        assert!(!handle.editor_is_open());
    }

    fn hide_and_show() {
        let (_dir, path, mut handle, _window) = opened(EDITOR);
        handle.set_param(PARAM_GUI_REQUEST, gui::HIDE);
        tick_for(&mut handle, 0.05);
        assert!(!handle.editor_is_open());
        assert_eq!(gui_calls(&path).last().map(String::as_str), Some("hide"));
        handle.set_param(PARAM_GUI_REQUEST, gui::SHOW);
        tick_for(&mut handle, 0.05);
        assert!(handle.editor_is_open());
        assert_eq!(gui_calls(&path).last().map(String::as_str), Some("show"));
        // Opening a hidden one shows it.
        handle.set_param(PARAM_GUI_REQUEST, gui::HIDE);
        tick_for(&mut handle, 0.05);
        handle.open_editor("Test Editor — Bass", None).unwrap();
        assert!(handle.editor_is_open());
        assert_eq!(count(&gui_calls(&path), "create"), 1);
        all_on_main(&path, Some(&handle));
    }

    fn floating_editor() {
        let (_dir, path, mut handle) = load("moody.test.editor-floating");
        handle.open_editor("Test Floating Editor — Bass", None).unwrap();
        assert!(handle.editor_is_open() && handle.editor_window().is_none(), "the window is the plug-in's");
        assert_eq!(
            gui_calls(&path),
            ["is_api_supported", "is_api_supported", "create floating", "suggest_title Test Floating Editor — Bass", "show"]
        );
        // The plug-in's window was closed, and it destroyed its editor.
        handle.set_param(PARAM_GUI_REQUEST, gui::CLOSED);
        let ticks = tick_for(&mut handle, 0.05);
        assert!(ticks.iter().any(|t| t.editor_closed) && !handle.editor_is_open());
        let calls = gui_calls(&path);
        assert_eq!(calls.last().map(String::as_str), Some("destroy"));
        assert_eq!(count(&calls, "hide"), 0, "what closed itself is not hidden");
        all_on_main(&path, Some(&handle));
    }

    fn only_on_main_thread() {
        let (_dir, path) = editors();
        let (has, opened) = std::thread::scope(|s| {
            s.spawn(|| {
                let mut handle = PluginHandle::load(&path, EDITOR).unwrap();
                (handle.has_editor(), handle.open_editor("Test Editor", None).map_err(|e| e.0))
            })
            .join()
            .unwrap()
        });
        assert!(has);
        assert!(opened.unwrap_err().contains("main thread"));
        assert!(!gui_calls(&path).iter().any(|c| c.starts_with("create")));
    }

    /// The same for VST3 editors, through `moody-test-vst3`'s view.
    mod v3 {
        use super::super::common::vst3::{self as t, gui};
        use super::*;

        fn load(id: &str) -> (crate::common::Bundles, PathBuf, PluginHandle) {
            let (dir, path) = vst3_editors();
            let handle = PluginHandle::load(&path, id).unwrap();
            (dir, path, handle)
        }

        fn opened() -> (crate::common::Bundles, PathBuf, PluginHandle, Retained<NSWindow>) {
            let (dir, path, mut handle) = load(t::EDITOR);
            handle.open_editor("Test Editor — Bass", None).unwrap();
            let window = handle.editor_window().expect("an embedded editor has a window of Moody's");
            (dir, path, handle, window)
        }

        /// Every view call came on the main thread, and the plug-in counted none that did not.
        fn all_on_main(path: &Path, handle: Option<&PluginHandle>) {
            let calls = vst3_gui_calls(path);
            assert!(calls.iter().all(|c| !c.contains("off the main thread")), "{calls:?}");
            if let Some(handle) = handle {
                assert_eq!(value(handle, t::PARAM_GUI_THREAD_ERRORS), 0.0);
                assert_eq!(value(handle, PARAM_THREAD_ERRORS), 0.0);
            }
        }

        pub fn opens_in_a_window() {
            let (_dir, path, handle, window) = opened();
            assert_eq!(window.title().to_string(), "Test Editor — Bass");
            assert_eq!(content(&window), gui::SIZE);
            let views = views(&window);
            assert_eq!(views.len(), 1, "the plug-in's view is the one in our content view");
            assert_eq!(view_size(&views[0]), gui::SIZE);
            assert!(window.styleMask().contains(NSWindowStyleMask::Resizable));
            assert!(!window.isVisible(), "kept off the screen in tests");
            assert!(handle.editor_is_open());
            assert_eq!(
                vst3_gui_calls(&path),
                ["createView", "isPlatformTypeSupported", "setFrame", "getSize", "canResize", "attached"]
            );
            all_on_main(&path, Some(&handle));
            // What the window shows is the plug-in's view, in its colour.
            let view = window.contentView().unwrap();
            let bounds = view.bounds();
            let rep = view.bitmapImageRepForCachingDisplayInRect(bounds).unwrap();
            view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
            let (r, g, b) = gui::COLOUR;
            let want = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).colorUsingColorSpace(&rep.colorSpace()).unwrap();
            let want = (want.redComponent(), want.greenComponent(), want.blueComponent());
            let (w, h) = (rep.pixelsWide(), rep.pixelsHigh());
            for (x, y) in [(1, 1), (w / 2, h / 2), (w - 2, h - 2)] {
                let got = rep.colorAtX_y(x, y).unwrap();
                let got = (got.redComponent(), got.greenComponent(), got.blueComponent());
                let near = |a: f64, b: f64| (a - b).abs() < 1.5 / 255.0;
                assert!(near(got.0, want.0) && near(got.1, want.1) && near(got.2, want.2), "{got:?} at {x}, {y}; want {want:?}");
            }
        }

        pub fn closing_removes_once() {
            let (_dir, path, mut handle, window) = opened();
            window.performClose(None);
            let ticks = tick_for(&mut handle, 0.0);
            assert!(ticks.iter().any(|t| t.editor_closed));
            assert!(!handle.editor_is_open() && handle.editor_window().is_none());
            let calls = vst3_gui_calls(&path);
            assert_eq!(calls[calls.len() - 2..], ["removed", "setFrame none"]);
            assert_eq!(count(&calls, "removed"), 1);
            assert!(views(&window).is_empty(), "the plug-in took its view away");
            assert!(window.delegate().is_none(), "the window calls nothing any more");
            handle.close_editor();
            assert_eq!(count(&vst3_gui_calls(&path), "removed"), 1);
            // It opens again, with a new view.
            handle.open_editor("Test Editor — Bass", None).unwrap();
            assert_eq!(count(&vst3_gui_calls(&path), "createView"), 2);
            drop(handle);
            assert_eq!(count(&vst3_gui_calls(&path), "removed"), 2);
            all_on_main(&path, None);
        }

        pub fn resize_both_ways() {
            let (_dir, path, mut handle, window) = opened();
            let delegate = window.delegate().unwrap();
            let frame = delegate.windowWillResize_toSize(&window, NSSize::new(2000.0, 2000.0));
            let allowed = window.contentRectForFrameRect(NSRect::new(NSPoint::ZERO, frame)).size;
            assert_eq!((allowed.width, allowed.height), gui::MAX, "the view's constraint holds");
            window.setContentSize(NSSize::new(500.0, 350.0));
            assert!(vst3_gui_calls(&path).contains(&"onSize 500x350".to_string()), "{:?}", vst3_gui_calls(&path));
            assert_eq!(view_size(&views(&window)[0]), (500.0, 350.0));

            // The plug-in asks for a size: the window takes it, its top-left corner staying put,
            // and the view is told.
            let place = handle.editor_place().unwrap();
            handle.set_param(t::PARAM_GUI_REQUEST, gui::RESIZE);
            tick_for(&mut handle, 0.02);
            assert_eq!(content(&window), gui::ASKED);
            assert_eq!(view_size(&views(&window)[0]), gui::ASKED);
            assert_eq!(handle.editor_place().unwrap(), place);
            all_on_main(&path, Some(&handle));
        }

        pub fn drop_handle() {
            let (_dir, path, mut handle, window) = opened();
            let mut fx = handle.take_fx().unwrap();
            moody_plugins::Fx::prepare(&mut fx, 48000.0, 256);
            drop(handle);
            let calls = vst3_gui_calls(&path);
            assert_eq!(calls[calls.len() - 2..], ["removed", "setFrame none"]);
            assert!(views(&window).is_empty() && window.delegate().is_none());
            drop(fx);
            all_on_main(&path, None);
        }

        fn studio() -> (Studio, PathBuf, TrackId) {
            let (dir, path) = vst3_editors();
            let mut studio = Studio::with(dir, Session::new(Project::new()));
            let noise = studio.noise;
            let track = studio.track(noise, |_| {});
            (studio, path, track)
        }

        fn add(studio: &mut Studio, track: TrackId, id: &str) -> FxId {
            studio.act("fx.add", json!({ "kind": format!("vst3:{id}"), "track": track.to_string() }));
            let fx = studio.fx(track).last().unwrap().id;
            assert!(studio.plugins.is_running(fx));
            fx
        }

        pub fn remove_and_restart() {
            let (mut s, path, track) = studio();
            let fx = add(&mut s, track, t::EDITOR);
            assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
            assert_eq!(s.plugins.editor_wake(), None, "a VST3 editor has no timers to tick for");
            s.wait(0.05);
            let activations = s.value(fx, PARAM_ACTIVATIONS).unwrap();
            s.plugins.set_param(fx, PARAM_RESTART, 1.0);
            for _ in 0..5 {
                s.wait(0.02);
            }
            assert!(s.value(fx, PARAM_ACTIVATIONS).unwrap() > activations, "it was restarted");
            assert!(s.plugins.editor_is_open(fx), "with its editor open");
            assert_eq!(count(&vst3_gui_calls(&path), "createView"), 1);
            s.act("fx.remove", json!({ "fx": fx.to_string() }));
            for _ in 0..5 {
                s.wait(0.02);
            }
            assert!(!s.plugins.is_running(fx));
            assert_eq!(s.plugins.editors_open(), 0);
            assert_eq!(count(&vst3_gui_calls(&path), "removed"), 1);
            assert!(s.session.undo());
            s.frame();
            s.loaded();
            assert_eq!(s.plugins.open_editor(fx, "Test Editor — Track"), Ok(true));
            let _bundles = s.close();
            let calls = vst3_gui_calls(&path);
            assert_eq!((count(&calls, "createView"), count(&calls, "removed")), (2, 2));
            all_on_main(&path, None);
        }

        pub fn no_editor() {
            let (_dir, path, mut handle) = load(t::GAIN);
            assert!(handle.has_editor(), "VST3 tells only when asked");
            let e = handle.open_editor("Test Gain", None).unwrap_err();
            assert!(e.0.contains("has no editor"), "{e}");
            assert!(!handle.has_editor(), "and is not asked again");
            assert!(handle.open_editor("Test Gain", None).unwrap_err().0.contains("has no editor"));
            let (mut s, _, track) = studio();
            let fx = add(&mut s, track, t::GAIN);
            assert!(s.plugins.open_editor(fx, "Test Gain — Track").is_err());
            assert_eq!(s.plugins.open_editor(fx, "Test Gain — Track"), Ok(false));
            assert!(vst3_gui_calls(&path).is_empty());
        }

        pub fn broken_editor() {
            let (_dir, path, mut handle) = load(t::BROKEN);
            let e = handle.open_editor("Test Broken Editor", None).unwrap_err();
            assert!(e.0.contains("could not open its editor"), "{e}");
            assert!(handle.editor_window().is_none() && !handle.editor_is_open());
            let calls = vst3_gui_calls(&path);
            assert_eq!(calls.last().map(String::as_str), Some("setFrame none"), "{calls:?}");
            assert_eq!(count(&calls, "removed"), 0, "what was never attached is not removed");
            assert!(handle.has_editor(), "it has one; it failed this time");
            tick_for(&mut handle, 0.02);
            drop(handle);
            all_on_main(&path, None);
        }

        pub fn space_to_transport() {
            let (_dir, _path, mut handle, window) = opened();
            let view = &views(&window)[0];
            view.keyDown(&key(&window, " ", NSEventModifierFlags::empty(), false));
            view.keyDown(&key(&window, " ", NSEventModifierFlags::empty(), true));
            let space: u32 = tick_for(&mut handle, 0.0).iter().map(|t| t.space).sum();
            assert_eq!(space, 1, "held down, it is still one press");
        }

        pub fn only_on_main_thread() {
            let (_dir, path) = vst3_editors();
            let opened = std::thread::scope(|s| {
                s.spawn(|| {
                    let mut handle = PluginHandle::load(&path, t::EDITOR).unwrap();
                    handle.open_editor("Test Editor", None).map_err(|e| e.0)
                })
                .join()
                .unwrap()
            });
            assert!(opened.unwrap_err().contains("main thread"));
            assert!(!vst3_gui_calls(&path).iter().any(|c| c == "createView"));
        }
    }
}
