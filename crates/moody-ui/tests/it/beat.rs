//! The beat video: a drum pattern and a synth line programmed in the window and played,
//! with two of this machine's plug-ins, EZdrummer 3 (VST3) and Surge XT (CLAP). The one
//! storyboard that loads third-party plug-ins, as its video was asked for. It is a module
//! of the showcase, whose `Show` it drives, and is run by `tests/beat.rs` on the main
//! thread: EZdrummer finishes loading its kit on the main run loop, which a test's thread
//! does not have.

use super::*;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const std::ffi::c_void;
    fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, seconds: f64, return_after_source_handled: u8) -> i32;
}

/// Runs what waits on the main run loop, for at most `secs`.
fn pump(secs: f64) {
    // SAFETY: the main thread's run loop, in its default mode.
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, secs, 0) };
}

/// The window on an empty project with the two plug-ins installed and no others: the scan
/// sees a folder with links to them.
fn open_beat(test: &str) -> Rig {
    let home = scratch(&format!("{test}-home"));
    let dir = home.join("Plugins");
    std::fs::create_dir_all(&dir).unwrap();
    let found = ["/Library/Audio/Plug-Ins/VST3/EZdrummer 3.vst3", "/Library/Audio/Plug-Ins/CLAP/Surge XT.clap"]
        .into_iter()
        .map(|installed| {
            let installed = Path::new(installed);
            assert!(installed.exists(), "{} is not installed", installed.display());
            let link = dir.join(installed.file_name().unwrap());
            std::os::unix::fs::symlink(installed, &link).unwrap();
            let plugins = moody_plugins::describe_bundle(&link).unwrap();
            (link, moody_plugins::Outcome::Plugins(plugins))
        })
        .collect();
    moody_plugins::prime_cache(&home.join("Cache"), found).unwrap();
    let options = Options {
        paths: vec![],
        started: Instant::now(),
        audio: true,
        simulated: Some(moody_engine::Drive::Stepped),
        ideas_dir: home.join("Ideas"),
        cache_dir: home.join("Cache"),
        machine_path: home.join("settings.json"),
        settings_path: home.join("settings.toml"),
        themes_dir: home.join("themes"),
        keymap_path: home.join("keymap.toml"),
        plugin_dirs: vec![dir],
        finder: false,
        title_bar: false,
        assistant: Some(crate::rig::stand_in()),
        reports: None,
        updates: None,
    };
    let mut rig = Rig::with_app(test, App::new(options));
    rig.ctx.options_mut(|o| o.zoom_with_keyboard = false);
    rig.wait(0.2);
    rig
}

/// Lets the plug-ins finish loading (EZdrummer reads its kit's samples on threads of its
/// own) without a frame of video passing.
fn settle(s: &mut Show, secs: f64) {
    s.rig.loaded();
    let until = Instant::now() + std::time::Duration::from_secs_f64(secs);
    while Instant::now() < until {
        pump(0.02);
        s.rig.app.hear_device(0.02);
        s.rig.frame(vec![], NONE);
    }
}

/// Writes the frames and the sound as the showcase does, for `tools/showcase/assemble.swift`.
pub(crate) fn run() {
    let every = std::env::var("SHOWCASE_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let frames = out_dir().join("frames");
    let _ = std::fs::remove_dir_all(&frames);
    std::fs::create_dir_all(&frames).unwrap();
    let mut show = Show {
        overlay: Overlay { pointer: pos2(900.0, 500.0), down: false, rings: vec![] },
        rig: open_beat("beat"),
        clicks: vec![],
        mods: NONE,
        caption: (String::new(), 0),
        badge: None,
        frame: 0,
        audio: vec![],
        band: Band::new(),
        saver: Saver::new(frames),
        every,
        scenes: vec![],
    };
    match std::env::var("MOODY_BEAT").as_deref() {
        Ok("key") => key_storyboard(&mut show),
        _ => beat_storyboard(&mut show),
    }
    show.finish();
}

/// Adds an instrument track of the plug-in found by typing `name` in the palette.
fn add_instrument(s: &mut Show, name: &str) -> usize {
    s.cmd(Key::K, "⌘K");
    s.type_text("Add instrument track");
    s.hold(0.4);
    s.key(Key::Enter, "↩");
    s.hold(0.5);
    s.type_text(name);
    s.hold(0.6);
    s.key(Key::Enter, "↩");
    settle(s, 1.0);
    s.hold(0.6);
    s.rig.tracks().len() - 1
}

/// Draws a bar's empty MIDI item at the start of `row` and opens it in the Editor.
fn draw_item(s: &mut Show, row: usize) -> moody_model::ItemId {
    s.hold_down(ALT, "⌥");
    s.click(s.rig.at(0.04, row, 0.5));
    assert_eq!(s.rig.items(row)[0].start, 0.0, "the item starts on bar 1");
    s.let_go();
    s.glide(s.rig.at(1.0, row, 0.5));
    for pressed in [true, false, true, false] {
        s.button(pressed);
    }
    s.hold(0.6);
    s.rig.items(row)[0].id
}

const STEP: f64 = BEAT / 4.0;

fn beat_storyboard(s: &mut Show) {
    s.scene("Drums");
    s.say("A new idea. ⌘K adds an instrument track: EZdrummer 3");
    s.hold(1.2);
    let drums = add_instrument(s, "EZdrummer");
    s.say("An ⌥-click makes a MIDI item; a double-click opens it in the Editor");
    let beat = draw_item(s, drums);
    s.say("A drum plug-in gets the drum grid: an ⌥-click in a row is a hit");
    s.hold(0.8);
    s.hold_down(ALT, "⌥");
    let hits: [(u8, &[usize]); 4] = [(36, &[0, 3, 6, 10]), (38, &[4, 12, 15]), (42, &[0, 2, 4, 6, 8, 10, 12]), (46, &[14])];
    for (pitch, steps) in hits {
        for step in steps {
            let at = s.rig.in_editor(*step as f64 * STEP + 0.01, pitch);
            s.glide(at);
            s.button(true);
            s.button(false);
            s.hold(0.06);
        }
        s.hold(0.3);
    }
    assert_eq!(s.rig.notes_of(beat).len(), 15, "{:?}", s.rig.notes_of(beat));
    s.let_go();

    s.scene("Synth");
    s.say("A second instrument track: Surge XT");
    let synth = add_instrument(s, "Surge");
    let line = draw_item(s, synth);
    let e = s.rig.editor();
    eprintln!("roll drums={} rows={:?}", e.drums, e.rows.iter().map(|r| r.pitch).collect::<Vec<_>>());
    s.say("A synth gets the piano roll; the wheel scrolls down to the bass");
    s.glide(s.rig.editor().notes.center());
    for _ in 0..60 {
        if s.rig.editor().row(43).is_some() {
            break;
        }
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -12.0),
            modifiers: NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        s.step(vec![wheel]);
        s.step(vec![]);
    }
    s.hold(0.4);
    s.say("⌥-drag for a note as long as the drag");
    s.hold_down(ALT, "⌥");
    let notes: [(usize, usize, u8); 7] = [(0, 3, 45), (3, 2, 45), (6, 2, 57), (8, 2, 45), (10, 2, 48), (12, 2, 50), (14, 2, 52)];
    for (step, len, pitch) in notes {
        let from = s.rig.in_editor(step as f64 * STEP + 0.01, pitch);
        let to = s.rig.in_editor((step + len) as f64 * STEP, pitch);
        s.drag(from, to, 0.3);
    }
    eprintln!("line: {:?}", s.rig.notes_of(line));
    assert_eq!(s.rig.notes_of(line).len(), 7);
    s.let_go();

    s.scene("Playback");
    s.say("⇧⌥-drag marks the bar; L loops it");
    s.hold_down(PEN, "⇧⌥");
    s.drag(s.rig.at(0.02, drums, 0.5), s.rig.at(BAR, drums, 0.5), 0.7);
    s.let_go();
    s.key(Key::L, "L");
    // The kit's samples are read by now, without a frame passing.
    settle(s, 6.0);
    s.say("Space plays: the drums and the bass line, round and round");
    s.key(Key::Enter, "↩");
    s.key(Key::Space, "Space");
    s.glide(pos2(1100.0, 300.0));
    for _ in 0..(8.2 * FPS) as usize {
        pump(0.0);
        s.step(vec![]);
    }
    s.key(Key::Space, "Space");
    s.say("Moody: a beat and a bass line, programmed in under a minute");
    s.hold(2.0);
}

/// Types a key into the Key lane at the bar that starts at `secs`: a double click opens
/// the field there.
fn type_key(s: &mut Show, secs: f64, text: &str) {
    let l = s.rig.app.layout();
    let at = pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32 + 12.0, l.keys.center().y);
    s.glide(at);
    for pressed in [true, false, true, false] {
        s.button(pressed);
    }
    s.hold(0.5);
    assert!(s.rig.app.lane_text().is_some(), "the key's field is open");
    s.type_text(text);
    s.hold(0.5);
    s.key(Key::Enter, "↩");
    s.hold(0.8);
}

/// The key changes as "bar name", bars counted from 1.
fn key_names(s: &Show) -> Vec<String> {
    let project = s.rig.app.session().project();
    project.props.keys.iter().map(|c| format!("{} {}", c.bar + 1, c.key.name())).collect()
}

/// Draws notes an eighth step each: (step, steps long, pitch).
fn draw_line(s: &mut Show, item: moody_model::ItemId, notes: &[(usize, usize, u8)]) {
    const EIGHTH: f64 = BEAT / 2.0;
    for (step, len, pitch) in notes {
        let from = s.rig.in_editor(*step as f64 * EIGHTH + 0.02, *pitch);
        let to = s.rig.in_editor((*step + *len) as f64 * EIGHTH, *pitch);
        s.drag(from, to, 0.3);
        let at = *step as i64 * moody_model::PPQ / 2;
        assert!(s.rig.notes_of(item).iter().any(|n| n.0 == at && n.2 == *pitch), "{step} {pitch}: {:?}", s.rig.notes_of(item));
        s.hold(0.15);
    }
}

/// The key video: keys typed into the Key lane (A minor, then A Lydian and E major from
/// later bars) and a melody drawn in the piano roll, which marks each bar by its key.
fn key_storyboard(s: &mut Show) {
    s.scene("Key lane");
    s.say("A synth track (Surge XT) with a four-bar MIDI item, open in the piano roll");
    let synth = add_instrument(s, "Surge");
    let track = s.rig.tracks()[synth].id.to_string();
    s.rig.app.session_mut().run("item.add_midi", serde_json::json!({ "track": track, "start": 0.0, "len": 4.0 * BAR })).unwrap();
    let line = s.rig.items(synth)[0].id;
    s.glide(s.rig.at(1.0, synth, 0.5));
    for pressed in [true, false, true, false] {
        s.button(pressed);
    }
    s.hold(0.8);
    s.say("The Key lane, under Signature: a double click at bar 1, and the key is typed");
    type_key(s, 0.0, "A minor");
    assert_eq!(key_names(s), ["1 A Minor"]);
    s.say("The piano roll shows it: rows of the key light, the others dark, roots tinted");
    s.glide(s.rig.editor().notes.center());
    s.hold(2.2);

    s.scene("In key");
    s.say("⌥ draws: the light rows show where the key's notes are");
    s.hold_down(ALT, "⌥");
    draw_line(s, line, &[(0, 2, 69), (2, 1, 72), (3, 1, 71), (4, 2, 72), (6, 2, 64)]);
    draw_line(s, line, &[(8, 2, 65), (10, 1, 64), (11, 1, 62), (12, 2, 60)]);
    s.say("Nothing is forced: a G# on a dark row is drawn red, as a note outside the key");
    draw_line(s, line, &[(14, 2, 68)]);
    s.let_go();
    s.hold(1.2);

    s.scene("Key changes");
    s.say("The key changes with the song: A Lydian from bar 3");
    type_key(s, 2.0 * BAR, "A lydian");
    s.say("And E major from bar 4. A root alone would keep the scale");
    type_key(s, 3.0 * BAR, "E major");
    assert_eq!(key_names(s), ["1 A Minor", "3 A Lydian", "4 E Major"]);
    s.say("Each bar of the piano roll is lit by the key in force there");
    s.glide(s.rig.editor().notes.center());
    s.hold(2.4);
    s.hold_down(ALT, "⌥");
    draw_line(s, line, &[(16, 2, 64), (18, 1, 66), (19, 1, 68), (20, 2, 69), (22, 2, 71)]);
    draw_line(s, line, &[(24, 2, 71), (26, 1, 68), (27, 1, 66), (28, 4, 64)]);
    s.let_go();
    s.say("A key change is dragged along the bars like a signature: E major out and back to bar 4");
    let l = s.rig.app.layout();
    let x = |secs: f64| l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32 + 12.0;
    let y = l.keys.center().y;
    s.drag_path(pos2(x(3.0 * BAR), y), &[pos2(x(4.0 * BAR), y), pos2(x(5.0 * BAR), y), pos2(x(3.0 * BAR), y)], 3.0);
    assert_eq!(key_names(s), ["1 A Minor", "3 A Lydian", "4 E Major"]);
    s.hold(0.6);

    s.scene("Playback");
    s.say("⇧⌥-drag marks the four bars; L loops them; Space plays");
    s.hold_down(PEN, "⇧⌥");
    s.drag(s.rig.at(0.02, synth, 0.5), s.rig.at(4.0 * BAR, synth, 0.5), 0.8);
    s.let_go();
    s.key(Key::L, "L");
    settle(s, 1.0);
    s.key(Key::Enter, "↩");
    s.key(Key::Space, "Space");
    s.glide(pos2(1100.0, 300.0));
    for _ in 0..(8.4 * FPS) as usize {
        pump(0.0);
        s.step(vec![]);
    }
    s.key(Key::Space, "Space");
    s.say("Moody: a Key lane for the song, and a piano roll that follows it");
    s.hold(2.0);
}
