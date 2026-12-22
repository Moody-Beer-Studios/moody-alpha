//! Plug-in editors from the window: opened for a slot, titled with its track, Space in them
//! plays, and they close with the command and with their slot.
//!
//! AppKit works on the main thread only, which libtest does not run tests on, so this binary
//! has no harness (`harness = false` in Cargo.toml) and `main` runs the tests in turn on the
//! main thread. The editor windows are made but kept off the screen.

// The rig of `it`; this binary uses only part of it.
#[path = "it/rig/mod.rs"]
#[allow(dead_code)]
mod rig;

fn main() {
    #[cfg(target_os = "macos")]
    {
        let mtm = objc2::MainThreadMarker::new().expect("the tests run on the main thread");
        let _ = objc2_app_kit::NSApplication::sharedApplication(mtm);
        moody_plugins::keep_editors_off_screen(true);
    }
    #[cfg(target_os = "macos")]
    let tests: &[(&str, fn())] = &[(
        "a_plugin_editor_opens_from_the_window_takes_space_for_the_transport_and_closes_with_its_slot",
        mac::an_editor_from_the_window,
    )];
    #[cfg(not(target_os = "macos"))]
    let tests: &[(&str, fn())] = &[];
    let filters: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    let chosen: Vec<_> =
        tests.iter().filter(|(n, _)| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()))).collect();
    println!("\nrunning {} test{}", chosen.len(), if chosen.len() == 1 { "" } else { "s" });
    let mut failed = 0;
    for (name, test) in &chosen {
        let ok = std::panic::catch_unwind(test).is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        failed += usize::from(!ok);
    }
    let (passed, filtered) = (chosen.len() - failed, tests.len() - chosen.len());
    let verdict = if failed == 0 { "ok" } else { "FAILED" };
    println!("\ntest result: {verdict}. {passed} passed; {failed} failed; 0 ignored; 0 measured; {filtered} filtered out\n");
    if failed > 0 {
        std::process::exit(101);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::rig::*;
    use eframe::egui::Key;
    use moody_model::FxId;
    use moody_ui::{App, Options};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Instant;

    /// The test plug-in with editors as a bundle in `dir`, built as `plugins.rs` builds it.
    fn editor_plugins(dir: &Path) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-clap");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--quiet", "-p", "moody-test-clap", "--target-dir"])
            .arg(&target)
            .status()
            .expect("cannot run cargo");
        assert!(status.success(), "the test plug-in did not build");
        let library =
            target.join("debug").join(format!("{}moody_test_clap{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX));
        // The name is what offers the plug-ins with editors.
        let path = dir.join("moody-editor.clap");
        let macos = path.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::copy(&library, macos.join("moody-editor")).unwrap();
        let plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleExecutable</key><string>moody-editor</string>\
         <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n";
        std::fs::write(path.join("Contents").join("Info.plist"), plist).unwrap();
        path
    }

    fn window(test: &str) -> Rig {
        let home = scratch(&format!("{test}-home"));
        let bundle = editor_plugins(&home.join("CLAP"));
        let found = moody_plugins::describe_bundle(&bundle).unwrap();
        moody_plugins::prime_cache(&home.join("Cache"), vec![(bundle, moody_plugins::Outcome::Plugins(found))]).unwrap();
        let options = Options {
            paths: vec![wav(&format!("{test}.wav"))],
            started: Instant::now(),
            audio: true,
            simulated: Some(moody_engine::Drive::Stepped),
            ideas_dir: home.join("Ideas"),
            cache_dir: home.join("Cache"),
            machine_path: home.join("settings.json"),
            settings_path: home.join("settings.toml"),
            themes_dir: home.join("themes"),
            keymap_path: home.join("keymap.toml"),
            plugin_dirs: vec![home.join("CLAP")],
            finder: false,
            title_bar: false,
            assistant: None,
            reports: None,
            updates: None,
        };
        let mut rig = Rig::with_app(test, App::new(options));
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while rig.app.loading() > 0 || rig.tracks().is_empty() {
            assert!(Instant::now() < deadline, "the audio never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(2));
            rig.frame(vec![], NONE);
        }
        rig.wait(0.1);
        rig
    }

    /// Adds the effect the palette finds for `search` to the first track.
    fn add(rig: &mut Rig, search: &str) -> FxId {
        rig.click(rig.header(0, 0.5), NONE);
        rig.key(Key::K, CMD);
        rig.text(search);
        rig.key(Key::Enter, NONE);
        rig.wait(0.05);
        rig.loaded();
        let id = rig.tracks()[0].props.fx.last().unwrap().id;
        assert!(rig.app.plugins().is_running(id));
        id
    }

    fn rig_bar(rig: &Rig, fx: FxId) -> moody_plugins::EditorBar {
        rig.app.plugins().with_handle(fx, |h| h.editor_bar().clone()).unwrap()
    }

    pub fn an_editor_from_the_window() {
        let mut rig = window("plugin-editor");
        let fx = add(&mut rig, "test editor");
        assert!(rig.app.open_plugin_editor(fx));
        assert!(rig.app.open_plugin_editor(fx), "open already: brought to the front");
        assert_eq!(rig.app.plugins().editors_open(), 1);
        let window = rig.app.plugins().with_handle(fx, |h| h.editor_window()).flatten().unwrap();
        let track = rig.tracks()[0].props.name.clone();
        assert_eq!(window.title().to_string(), format!("Test Editor — {track}"));
        assert!(rig.app.plugins().editor_wake().is_some(), "the window keeps ticking for the editor's timers");
        assert!(rig.app.message().is_empty(), "{}", rig.app.message());

        // Space that the plug-in does not use plays and stops, as in the window.
        let view = window.contentView().unwrap().subviews().objectAtIndex(0);
        let space = || {
            let text = objc2_foundation::NSString::from_str(" ");
            objc2_app_kit::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            objc2_app_kit::NSEventType::KeyDown,
            objc2_foundation::NSPoint::ZERO,
            objc2_app_kit::NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            &text,
            &text,
            false,
            49,
        )
        .unwrap()
        };
        assert!(!rig.app.playing());
        view.keyDown(&space());
        rig.wait(0.05);
        assert!(rig.app.playing());
        view.keyDown(&space());
        rig.wait(0.05);
        assert!(!rig.app.playing());

        // The host bar names the track; its switch bypasses the slot as the mixer's does, as
        // one undo step, and the bar follows.
        let bar = || rig_bar(&rig, fx);
        assert_eq!((bar().track, bar().works), (track.clone(), true));
        assert!(!bar().name.is_empty() && bar().colour.is_some(), "it names the plug-in and has the track's colour");
        let frame = window.frame().size;
        let title_h = frame.height - window.contentRectForFrameRect(window.frame()).size.height;
        // SAFETY: the content view's superview is the window's frame view, held by it.
        let whole = unsafe { window.contentView().unwrap().superview() }.unwrap();
        // The switch comes after the system's lights: 6 points on, 4 in, 9 to its middle.
        let zoom = window.standardWindowButton(objc2_app_kit::NSWindowButton::ZoomButton).unwrap().frame();
        let at = objc2_foundation::NSPoint::new(zoom.origin.x + zoom.size.width + 19.0, frame.height - title_h / 2.0);
        let press = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            objc2_app_kit::NSEventType::LeftMouseDown,
            at,
            objc2_app_kit::NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )
        .unwrap();
        whole.hitTest(at).unwrap().mouseDown(&press);
        rig.wait(0.05);
        assert!(rig.tracks()[0].props.fx.iter().find(|s| s.id == fx).unwrap().bypass);
        assert!(!rig_bar(&rig, fx).works);
        rig.key(Key::Z, CMD);
        rig.wait(0.05);
        assert!(!rig.tracks()[0].props.fx.iter().find(|s| s.id == fx).unwrap().bypass);
        assert!(rig_bar(&rig, fx).works);

        // The command closes it; it opens again; and goes with its slot.
        rig.key(Key::K, CMD);
        rig.text("close plug-in windows");
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.app.plugins().editors_open(), 0);
        assert!(rig.app.open_plugin_editor(fx));
        rig.key(Key::Z, CMD);
        for _ in 0..5 {
            rig.wait(0.02);
        }
        assert!(rig.tracks()[0].props.fx.is_empty());
        assert_eq!(rig.app.plugins().editors_open(), 0);
        assert!(!rig.app.open_plugin_editor(fx), "its slot is gone");

        // A plug-in without an editor opens none, and says nothing.
        let gain = add(&mut rig, "test gain");
        assert!(!rig.app.open_plugin_editor(gain));
        assert!(rig.app.message().is_empty(), "{}", rig.app.message());
    }
}
