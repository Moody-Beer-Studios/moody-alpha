//! The rig the window tests drive: the real window code with a simulated pointer and
//! keyboard, no window and no audio device. Shared by every test file that drives the
//! window; each uses what it needs.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use moody_model::{Item, ItemId, Parent, Track, TrackId};
use moody_ui::{App, Options};
use std::path::{Path, PathBuf};
use std::time::Instant;

mod look;
mod windows;
use egui_kittest::{LazyRenderer, TestRenderer};

pub const CMD: Modifiers = Modifiers { alt: false, ctrl: false, shift: false, mac_cmd: true, command: true };

pub const SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: false };

pub const NONE: Modifiers = Modifiers::NONE;

/// A shortcut as this platform shows it, from how a Mac does (`⇧⌘D`): `Ctrl+Shift+D` where
/// Ctrl is the command key, in the order the keymap writes them.
/// What the assistant sends with in a test: a service that is never there, and keys kept
/// in memory, so that no test reaches the network or the keychain. A test that wants
/// answers gives its own (`App::use_assistant`).
pub fn stand_in() -> moody_assistant::Client {
    let nothing = |request: &moody_assistant::Request| {
        Err(moody_assistant::Failure::Unreachable {
            host: moody_assistant::host_of(&request.url),
            why: "no service in the tests".into(),
        })
    };
    moody_assistant::Client::new(
        std::sync::Arc::new(moody_assistant::StandIn::new(nothing)),
        std::sync::Arc::new(moody_assistant::MemoryKeys::default()),
    )
}

/// Where a rig keeps crash reports, in its own folder, and a sending that never reaches Sentry:
/// it takes the report as sent.
pub fn reports_in(home: &Path) -> moody_ui::Reports {
    let send = |report: &moody_report::Report| {
        moody_report::discard(report);
        Ok(())
    };
    moody_ui::Reports { dir: home.join("Reports"), send }
}

pub fn keys(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        return mac.to_string();
    }
    let key = mac.trim_start_matches(['⌃', '⌥', '⇧', '⌘']);
    let held = &mac[..mac.len() - key.len()];
    // What a Mac has on ⌃ is on Alt+Shift elsewhere (`keymap::CONTROL`).
    let names = [('⌘', "Ctrl+"), ('⌃', "Alt+Shift+"), ('⌥', "Alt+"), ('⇧', "Shift+")];
    names.iter().filter(|(glyph, _)| held.contains(*glyph)).map(|(_, name)| *name).collect::<String>() + key
}

pub struct Rig {
    pub ctx: egui::Context,
    pub app: App,
    pub time: f64,
    /// Mesh vertices in the last frame: the waveforms.
    pub vertices: usize,
    /// The test's name, which the pictures of `look` are named after.
    pub test: String,
    /// Draws the last frame when `look` asks for it. Until then it only gathers the
    /// textures each frame hands over, so tests that never look pay nothing for it.
    pub renderer: LazyRenderer,
    /// What the last frame drew.
    pub output: egui::FullOutput,
    /// The second window the pointer and the keys are in (`windows.rs`): none is the main one.
    pub window: Option<String>,
    /// The main window's size, 1440 × 900 unless a test makes it narrower.
    pub size: Vec2,
    /// Another app is the active one: no window of the rig's has the keys (`behind`).
    pub behind: bool,
}

/// Points per pixel of the rig's window: a Retina screen, as on the machines Moody is
/// built on, so pictures show text as sharp as it is there.
pub const PIXELS_PER_POINT: f32 = 2.0;

/// A 4 s, 48 kHz file of a decaying tone, written once per test into Cargo's temp folder.
pub fn wav(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let samples: Vec<f32> = (0..48_000 * 4).flat_map(|i| [(i as f32 * 0.05).sin() * (1.0 - i as f32 / 192_000.0); 2]).collect();
    moody_engine::save_wav(&path, 48_000, &samples).unwrap();
    path
}

/// An empty folder for one test, inside Cargo's temp folder.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    moody_core::canonical(&dir).unwrap()
}

impl Rig {
    /// A rig around `app`, before its first frame.
    pub fn with_app(test: &str, mut app: App) -> Self {
        // A gesture that is not in the table of gestures fails the test.
        app.strict_gestures();
        // Only the external-client scenario needs a real listening socket.
        app.set_mcp_enabled(false);
        let ctx = egui::Context::default();
        // As eframe does in the real window: what egui's own fonts lack comes from the
        // system's. A character no font has fails the test instead of drawing a box.
        ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Panic);
        moody_ui::add_fonts(&ctx);
        let mut rig = Self {
            ctx,
            app,
            time: 0.0,
            vertices: 0,
            test: test.to_string(),
            renderer: LazyRenderer::default(),
            output: Default::default(),
            window: None,
            size: vec2(1440.0, 900.0),
            behind: false,
        };
        if Self::starts_with_windows() {
            rig.own_windows();
        }
        rig
    }

    /// A window with two tracks, "one" and "two", each holding one item from 0 to 4 s.
    pub fn new(test: &str) -> Self {
        Self::open(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))])
    }

    /// A window started with `paths`, as from the command line, once all audio has loaded.
    /// Ideas and the peaks cache go to folders of this test.
    pub fn open(test: &str, paths: Vec<PathBuf>) -> Self {
        Self::open_with_keymap(test, paths, None)
    }

    /// As `open`, with `keymap` as the keymap file.
    pub fn open_with_keymap(test: &str, paths: Vec<PathBuf>, keymap: Option<&str>) -> Self {
        Self::open_with_files(test, paths, keymap, None)
    }

    /// As `open_with_keymap`, with `settings` as the settings file. The themes folder is
    /// empty.
    pub fn open_with_files(test: &str, paths: Vec<PathBuf>, keymap: Option<&str>, settings: Option<&str>) -> Self {
        Self::open_on(test, paths, keymap, settings, None)
    }

    /// A window on the simulated device pair, stepped by `wait`, with `paths` as `open`.
    /// Nothing real is opened and nothing plays.
    pub fn simulated(test: &str, paths: Vec<PathBuf>) -> Self {
        Self::open_on(test, paths, None, None, Some(moody_engine::Drive::Stepped))
    }

    /// A window on simulated devices standing for `devices`, the first the system's
    /// default, stepped by `wait`. Nothing real is opened and nothing plays.
    pub fn with_devices(test: &str, paths: Vec<PathBuf>, devices: Vec<moody_engine::SimSpec>) -> Self {
        Self::open_full(test, paths, None, None, Some(moody_engine::Drive::Stepped), Some(devices))
    }

    /// As `open_with_files`, on the simulated device when `device` says how to drive it.
    pub fn open_on(
        test: &str,
        paths: Vec<PathBuf>,
        keymap: Option<&str>,
        settings: Option<&str>,
        device: Option<moody_engine::Drive>,
    ) -> Self {
        Self::open_full(test, paths, keymap, settings, device, None)
    }

    /// As `open_on`, on simulated devices standing for `devices` when given.
    pub fn open_full(
        test: &str,
        paths: Vec<PathBuf>,
        keymap: Option<&str>,
        settings: Option<&str>,
        device: Option<moody_engine::Drive>,
        devices: Option<Vec<moody_engine::SimSpec>>,
    ) -> Self {
        let dirs = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home"));
        std::fs::create_dir_all(&dirs).unwrap();
        let _ = std::fs::remove_file(dirs.join("keymap.toml"));
        let _ = std::fs::remove_file(dirs.join("macros.toml"));
        let _ = std::fs::remove_file(dirs.join("layouts.toml"));
        let _ = std::fs::remove_dir_all(dirs.join("device-maps"));
        let _ = std::fs::remove_file(dirs.join("settings.toml"));
        // What an earlier run chose for the machine (devices, monitor section) is not kept.
        let _ = std::fs::remove_file(dirs.join("settings.json"));
        let _ = std::fs::remove_dir_all(dirs.join("themes"));
        let _ = std::fs::remove_file(dirs.join("assistant.toml"));
        let _ = std::fs::remove_dir_all(dirs.join("Reports"));
        if let Some(settings) = settings {
            std::fs::write(dirs.join("settings.toml"), settings).unwrap();
        }
        if let Some(keymap) = keymap {
            std::fs::write(dirs.join("keymap.toml"), keymap).unwrap();
        }
        let options = Options {
            paths,
            started: Instant::now(),
            audio: device.is_some(),
            simulated: device,
            ideas_dir: dirs.join("Ideas"),
            cache_dir: dirs.join("Cache"),
            machine_path: dirs.join("settings.json"),
            settings_path: dirs.join("settings.toml"),
            themes_dir: dirs.join("themes"),
            keymap_path: dirs.join("keymap.toml"),
            plugin_dirs: Vec::new(),
            finder: false,
            title_bar: false,
            assistant: Some(stand_in()),
            reports: Some(reports_in(&dirs)),
            updates: None,
        };
        let mut app = App::new(options);
        if let Some(devices) = devices {
            app.simulate_devices(devices);
        }
        let mut rig = Self::with_app(test, app);
        for _ in 0..3 {
            rig.frame(vec![], NONE);
        }
        let deadline = Instant::now() + HUNG;
        while rig.app.loading() > 0 {
            assert!(Instant::now() < deadline, "the audio never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(2));
            // Loading takes real time, not window time: the clock the autosave goes by
            // must not run on while a slow machine decodes.
            let time = rig.time;
            rig.frame(vec![], NONE);
            rig.time = time + 1e-4;
        }
        rig.frame(vec![], NONE);
        assert!(
            rig.app.message().is_empty()
                || rig.app.message().starts_with("Recovered")
                || rig.app.message().starts_with("output: "),
            "{}",
            rig.app.message()
        );
        rig
    }

    /// Another app becomes the active one, and a frame passes: the system tells the window
    /// it lost the keys.
    pub fn behind(&mut self) {
        self.behind = true;
        self.frame(vec![], NONE);
    }

    /// Moody becomes the active app again, and a frame passes.
    pub fn in_front(&mut self) {
        self.behind = false;
        self.frame(vec![], NONE);
    }

    /// How long after the last frame the main window asked to come round again by itself.
    pub fn redraw_wait(&self) -> std::time::Duration {
        self.output.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay)
    }

    /// Lets `secs` of window time pass.
    pub fn wait(&mut self, secs: f64) {
        self.app.advance_device(secs);
        self.app.plugins_mut().pass_time(secs);
        self.time += secs;
        self.frame(vec![], NONE);
    }

    /// Holds the pointer and the buttons as they are for `secs` of window time, a frame
    /// every sixtieth of a second, as the window repaints while something moves.
    pub fn hold(&mut self, secs: f64, modifiers: Modifiers) {
        for _ in 0..(secs * 60.0).round() as usize {
            self.app.advance_device(1.0 / 60.0);
            self.app.plugins_mut().pass_time(1.0 / 60.0);
            self.frame(vec![], modifiers);
        }
    }

    /// As `wait`, and returns what the simulated output played meanwhile: interleaved
    /// stereo at 48 kHz.
    pub fn listen(&mut self, secs: f64) -> Vec<f32> {
        let heard = self.app.hear_device(secs);
        self.time += secs;
        self.frame(vec![], NONE);
        heard
    }

    /// Waits for the plug-ins being loaded, and runs the frame that puts them in the engine.
    pub fn loaded(&mut self) {
        self.app.plugins().wait_for_loads();
        self.frame(vec![], NONE);
    }

    /// Whether some piece of text drawn in the last frame is `text`.
    pub fn shows(&self, text: &str) -> bool {
        self.texts().iter().any(|(_, t)| t == text)
    }

    /// Every text drawn once the pointer has rested on `at`: the tooltip's among them.
    pub fn tip_at(&mut self, at: Pos2) -> Vec<String> {
        self.move_to(at, NONE);
        self.wait(1.0);
        self.frame(vec![], NONE);
        self.frame(vec![], NONE);
        self.texts().into_iter().map(|(_, text)| text).collect()
    }

    /// The pointer's shape the last frame asked for.
    pub fn pointer_shape(&self) -> egui::CursorIcon {
        self.output.platform_output.cursor_icon
    }

    pub fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.frame_of(events, Some(modifiers));
    }

    /// A frame with no events at all, as the window has when it comes round by itself: what
    /// it then asks for (`redraw_wait`) is its own, not egui's answer to an event.
    pub fn quiet_frame(&mut self) {
        self.frame_of(vec![], None);
    }

    fn frame_of(&mut self, events: Vec<Event>, modifiers: Option<Modifiers>) {
        let mut events = events;
        // In a second window they are that window's, and the main one has no keys.
        self.windows_before(&mut events, modifiers.unwrap_or_default());
        if let Some(modifiers) = modifiers {
            events.insert(0, Event::ModifiersChanged(modifiers));
        }
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: self.window.is_none() && !self.behind,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        self.windows_after();
        self.renderer.handle_delta(&mut output.textures_delta);
        self.vertices = output
            .shapes
            .iter()
            .map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh) => mesh.vertices.len(),
                _ => 0,
            })
            .sum();
        self.output = output;
    }

    /// The point in the lanes at `secs` on the timeline, `part` of the way down track `row`.
    pub fn at(&self, secs: f64, row: usize, part: f32) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32, l.lanes.top() + self.down(row, part))
    }

    /// How far down the lanes track `row` is, `part` of its own row further: the rows are
    /// not all as high as each other once a track has a height of its own. As they are
    /// scrolled.
    pub fn down(&self, row: usize, part: f32) -> f32 {
        let l = self.app.layout();
        let (top, h) = l.rows.get(row).copied().unwrap_or((row as f32 * l.track_h, l.track_h));
        top + part * h - l.scroll_y
    }

    /// A point in the header of the track on `row` at its lower edge, where its height is
    /// dragged from.
    pub fn grip(&self, row: usize) -> Pos2 {
        let l = self.app.layout();
        pos2(self.header_x(), l.lanes.top() + self.down(row, 1.0) - 2.0)
    }

    /// A point on the headers' right edge, where their width is dragged from.
    pub fn headers_edge(&self) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() - 2.0, l.lanes.top() + self.down(0, 0.5))
    }

    /// Drags the headers' right edge until they are `width` wide (or as near as it goes).
    pub fn widen_headers(&mut self, width: f32) {
        // Not a second press of a double click, which would put the width back.
        self.wait(1.0);
        let from = self.headers_edge();
        let by = width - self.app.header_width();
        self.drag(from, from + vec2(by, 0.0), NONE);
    }

    /// Drags the lower edge of the header of track `row` until the row is `h` high (or
    /// where the drag snaps to).
    pub fn set_height(&mut self, row: usize, h: f32) {
        // Not a second press of a double click, which would put the height back.
        self.wait(1.0);
        let from = self.grip(row);
        let by = h - self.app.layout().rows[row].1;
        self.drag(from, from + vec2(0.0, by), NONE);
    }

    pub fn press(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)], modifiers);
        self.frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers }], modifiers);
    }

    /// A press and release of the secondary button at `pos`.
    pub fn right_click(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)], modifiers);
        for pressed in [true, false] {
            let button = PointerButton::Secondary;
            self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers }], modifiers);
        }
    }

    pub fn move_to(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)], modifiers);
    }

    pub fn release(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers }], modifiers);
    }

    pub fn click(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.press(pos, modifiers);
        self.release(pos, modifiers);
    }

    pub fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.press(from, modifiers);
        self.move_to(from + (to - from) * 0.5, modifiers);
        self.move_to(to, modifiers);
        self.release(to, modifiers);
    }

    /// A drag from `from` by `step`, then ⇧ pressed and twice `step` more, then ⇧ let go and
    /// `step` again: as far as 2.2 × `step` at the plain rate wherever ⇧ goes ten times finer
    /// and changing it mid-drag never jumps. Gives the value read just before each change of ⇧
    /// and just after it, through `read`.
    pub fn drag_shift_mid_way<T>(&mut self, from: Pos2, step: Vec2, read: impl Fn(&Rig) -> T) -> [T; 4] {
        self.press(from, NONE);
        self.move_to(from + step, NONE);
        let before_down = read(self);
        self.move_to(from + step, SHIFT);
        let after_down = read(self);
        self.move_to(from + step * 3.0, SHIFT);
        let before_up = read(self);
        self.move_to(from + step * 3.0, NONE);
        let after_up = read(self);
        self.move_to(from + step * 4.0, NONE);
        self.release(from + step * 4.0, NONE);
        [before_down, after_down, before_up, after_up]
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        let modifiers = mac_control(modifiers);
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }], modifiers);
        }
    }

    /// Puts the playhead at `secs` and selects the item of the first track.
    pub fn stand_at(&mut self, secs: f64) {
        let ruler = pos2(self.at(secs, 0, 0.0).x, self.app.layout().ruler.center().y);
        self.click(ruler, CMD);
        self.click(self.at(secs, 0, 0.6), NONE);
        assert!((self.app.session().view().cursor - secs).abs() < 1e-3);
    }

    /// Types `text`, a frame per letter.
    pub fn text(&mut self, text: &str) {
        for letter in text.chars() {
            self.frame(vec![Event::Text(letter.to_string())], NONE);
        }
    }

    /// Runs `title` from the palette, with `answers` typed into what it asks, Enter after each.
    pub fn palette(&mut self, title: &str, answers: &[&str]) {
        self.key(Key::K, CMD);
        self.text(title);
        self.key(Key::Enter, NONE);
        for answer in answers {
            self.text(answer);
            self.key(Key::Enter, NONE);
        }
    }

    /// The line of the open settings window called `id`, which must be in sight.
    pub fn settings_row(&self, id: &str) -> moody_ui::SettingsRow {
        let layout = self.app.settings_layout().expect("the settings window is open");
        layout.rows.iter().find(|row| row.id == id).unwrap_or_else(|| panic!("{id} is not in sight: {:?}", layout.found)).clone()
    }

    /// In the open settings window: a click on a place in the column at the left.
    pub fn settings_show(&mut self, place: &str) {
        let layout = self.app.settings_layout().expect("the settings window is open");
        let rect = layout.place_rect(place).unwrap_or_else(|| panic!("there is no place {place}"));
        self.click(rect.center(), NONE);
    }

    /// In the open settings window: opens the list of a line and clicks the choice that
    /// reads `title`.
    pub fn settings_choose(&mut self, id: &str, title: &str) {
        self.click(self.settings_row(id).control.center(), NONE);
        let menu = self.app.settings_layout().unwrap().menu.clone();
        let choice = menu.iter().find(|(_, said)| said == title).unwrap_or_else(|| panic!("{title} is not offered: {menu:?}"));
        self.click(choice.0.center(), NONE);
    }

    /// What the status line at the foot of the window says, piece by piece from the left,
    /// without the dots between them.
    pub fn status(&self) -> Vec<String> {
        let line = self.app.layout().status;
        let mut pieces: Vec<(egui::Rect, String)> = self.texts().into_iter().filter(|(rect, _)| line.intersects(*rect)).collect();
        pieces.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
        pieces.into_iter().map(|(_, text)| text).filter(|text| text != "·").collect()
    }

    pub fn home(test: &str) -> PathBuf {
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home"))
    }

    /// Writes `text` to a file of the test's config folder and lets the watcher see it:
    /// the clock moves on, and the file's time with it.
    pub fn write_config(&mut self, test: &str, name: &str, text: &str) {
        let path = Self::home(test).join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
        self.wait(1.0);
    }

    pub fn keymap_path(test: &str) -> PathBuf {
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home")).join("keymap.toml")
    }

    pub fn tracks(&self) -> Vec<&Track> {
        self.app.session().project().all_tracks()
    }

    /// The items of track `row`, in time order.
    pub fn items(&self, row: usize) -> Vec<Item> {
        self.tracks()[row].items().cloned().collect()
    }

    pub fn selected(&self) -> usize {
        self.app.session().view().selection.items.len()
    }
}

pub const ALT: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: false, command: false };
/// `⇧⌥`: the pencil for a range.
pub const PEN: Modifiers = Modifiers { alt: true, ctrl: false, shift: true, mac_cmd: false, command: false };
/// `⌘⌥`: stretches and warp markers.
pub const STRETCH: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: true, command: true };

impl Rig {
    /// A point on the name of track `row` in its header.
    pub fn name_of(&self, row: usize) -> Pos2 {
        let name = self.head(row).name;
        pos2(name.left() + 14.0, name.center().y)
    }

    /// Where the parts of the header of the track on `row` are.
    pub fn head(&self, row: usize) -> moody_ui::HeaderLayout {
        self.app.layout().headers[row]
    }

    pub fn track_names(&self) -> Vec<String> {
        self.tracks().iter().map(|t| t.props.name.clone()).collect()
    }

    pub fn selected_tracks(&self) -> usize {
        self.app.session().view().selection.tracks.len()
    }
}

pub fn range(rig: &Rig) -> Option<(f64, f64)> {
    rig.app.session().view().range
}

pub fn near(range: Option<(f64, f64)>, want: Option<(f64, f64)>) -> bool {
    match (range, want) {
        (Some((a, b)), Some((c, d))) => (a - c).abs() < 1e-3 && (b - d).abs() < 1e-3,
        (a, b) => a == b,
    }
}

impl Rig {
    /// Scrolls the lanes `secs` later with the wheel, over their middle.
    pub fn scroll_by(&mut self, secs: f64) {
        let l = self.app.layout();
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(-(secs * l.pps) as f32, 0.0),
            modifiers: NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        self.frame(vec![Event::PointerMoved(l.lanes.center()), wheel], NONE);
        self.wait(0.1);
    }

    /// The point in the Sections lane at `secs`.
    pub fn in_sections(&self, secs: f64) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32, l.sections.center().y)
    }

    /// The point in the Comments lane at `secs`.
    pub fn in_comments(&self, secs: f64) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32, l.comments.center().y)
    }

    /// The rows the Sections lane has: one, and more where regions overlap.
    pub fn section_rows(&self) -> usize {
        moody_model::section_rows(&self.sections()).1
    }

    /// The point at `secs` in the middle of row `row` of the Sections lane.
    pub fn in_section_row(&self, secs: f64, row: usize) -> Pos2 {
        let l = self.app.layout();
        let height = l.sections.height() / self.section_rows() as f32;
        pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32, l.sections.top() + (row as f32 + 0.5) * height)
    }

    /// Where the region called `name` is drawn: its stretch of time in its row.
    pub fn section_rect(&self, name: &str) -> egui::Rect {
        let sections = self.sections();
        let n = sections.iter().position(|s| s.name == name && !s.is_marker()).expect("no such region");
        let (rows, count) = moody_model::section_rows(&sections);
        let half = self.app.layout().sections.height() / count as f32 / 2.0;
        let (from, to) = (self.in_section_row(sections[n].start, rows[n]), self.in_section_row(sections[n].end(), rows[n]));
        egui::Rect::from_min_max(pos2(from.x, from.y - half), pos2(to.x, to.y + half))
    }

    /// The point in the Signature lane `dx` points right of the start of the timeline.
    /// The point in the Key lane `dx` points right of the start of the timeline.
    pub fn in_keys(&self, dx: f32) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + dx, l.keys.center().y)
    }

    pub fn in_signatures(&self, dx: f32) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + dx, l.signatures.center().y)
    }

    /// The point in the Tempo lane `dx` points right of the start of the timeline, `down`
    /// of the way from its top to its foot.
    pub fn in_tempo_at(&self, dx: f32, down: f32) -> Pos2 {
        let l = self.app.layout();
        pos2(l.lanes.left() + dx, l.tempo.top() + down * l.tempo.height())
    }

    /// The point in the Tempo lane `dx` points right of the start of the timeline, at the
    /// height its tempo is drawn at there.
    pub fn in_tempo(&self, dx: f32) -> Pos2 {
        let l = self.app.layout();
        let map = self.tempo();
        let bpm = map.bpm_at(map.beat_at(l.scroll_t + dx as f64 / l.pps));
        pos2(l.lanes.left() + dx, self.app.tempo_dot_y(bpm))
    }

    /// A point in the header of the Tempo lane at its lower edge, where its height is
    /// dragged from.
    pub fn tempo_grip(&self) -> Pos2 {
        pos2(self.header_x(), self.app.layout().tempo.bottom() - 2.0)
    }

    /// A drag of a take's body with the Select tool that lifts it first, 7 points up, so
    /// that it is carried to `to` and not swiped along its lane.
    pub fn carry(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.press(from, modifiers);
        self.move_to(from - vec2(0.0, 7.0), modifiers);
        self.move_to(to, modifiers);
        self.release(to, modifiers);
    }

    /// A swipe along a take's row: a drag of a take's body that sets out sideways. A press on
    /// a take's edge trims it instead.
    pub fn swipe(&mut self, from: Pos2, to: Pos2) {
        let along = (to.x - from.x).signum();
        self.press(from, NONE);
        self.move_to(pos2(from.x + along * 8.0, from.y), NONE);
        self.move_to(to, NONE);
        self.release(to, NONE);
    }

    /// A swipe from beside the takes of a row, with `⌥`.
    pub fn swipe_beside(&mut self, from: Pos2, to: Pos2) {
        self.drag(from, to, ALT);
    }

    pub fn double_click(&mut self, pos: Pos2) {
        self.click(pos, NONE);
        self.click(pos, NONE);
    }

    /// `⌥`-double-click: what names a section in place.
    pub fn name_click(&mut self, pos: Pos2) {
        self.click(pos, ALT);
        self.click(pos, ALT);
    }

    pub fn sections(&self) -> Vec<moody_model::Section> {
        self.app.session().project().props.sections.clone()
    }

    pub fn tempo(&self) -> moody_model::TempoMap {
        self.app.session().project().props.tempo.clone()
    }

    /// A window with one section, from 4 s for 8 bars, made by double-clicking.
    pub fn with_section(test: &str) -> Self {
        let mut rig = Rig::new(test);
        rig.double_click(rig.in_sections(5.0));
        assert_eq!(rig.sections().len(), 1);
        rig.wait(1.0);
        rig
    }
}

impl Rig {
    /// A window with tracks "{test}-a", "{test}-b" and so on, one per name.
    pub fn with_tracks(test: &str, names: &[&str]) -> Self {
        Self::open(test, names.iter().map(|n| wav(&format!("{test}-{n}.wav"))).collect())
    }

    pub fn track_ids(&self) -> Vec<TrackId> {
        self.tracks().iter().map(|t| t.id).collect()
    }

    /// A point in the header of the track on `row`, at its left edge where there is nothing
    /// but the header to grab (a colour bar, a group's line), `part` of the way down.
    pub fn header(&self, row: usize, part: f32) -> Pos2 {
        let l = self.app.layout();
        // Every header begins at the same x; a row past the last is below them.
        pos2(l.headers[0].rect.left() + 4.0, l.lanes.top() + self.down(row, part))
    }

    /// The folding triangle of the header on `row`.
    pub fn triangle(&self, row: usize) -> Pos2 {
        self.head(row).triangle.center()
    }

    pub fn parent_of(&self, id: TrackId) -> Parent {
        self.app.session().project().slot_of(id).unwrap().parent
    }

    pub fn selected_track_ids(&self) -> Vec<TrackId> {
        self.app.session().view().selection.tracks.iter().copied().collect()
    }

    /// Finishes a recording on track `row` from `from` to `until` seconds, as the window
    /// does when the transport stops; no audio device is involved.
    pub fn record(&mut self, row: usize, from: f64, until: f64) {
        let track = self.tracks()[row].id;
        let source = moody_model::Source {
            id: moody_model::SourceId::new(),
            path: "take.wav".into(),
            hash: "take".into(),
            rate: 48_000,
            channels: 1,
            frames: 48_000 * 10,
        };
        let take = moody_core::Recorded { track, source, file_start: 0.0, from, until };
        moody_core::add_recordings(self.app.session_mut(), vec![take]).unwrap();
        self.frame(vec![], NONE);
    }

    /// The lanes of track `row`, each as its items' (start, end, plays), to the microsecond.
    pub fn shape(&self, row: usize) -> Vec<Vec<(f64, f64, bool)>> {
        let us = |t: f64| (t * 1e6).round() / 1e6;
        let lanes = self.tracks()[row].lanes.iter();
        lanes.map(|l| l.items.iter().map(|i| (us(i.start), us(i.end()), !i.mute)).collect()).collect()
    }

    /// What track `row` plays, as (start, end, index of the lane), to the microsecond.
    pub fn heard(&self, row: usize) -> Vec<(f64, f64, usize)> {
        let us = |t: f64| (t * 1e6).round() / 1e6;
        let track = self.tracks()[row];
        let lane = |id| track.lanes.iter().position(|l| l.id == id).unwrap();
        track.played(None).iter().map(|p| (us(p.item.start), us(p.item.end()), lane(p.lane))).collect()
    }

    /// The point at `secs`, `part` of the way down lane row `lane` of the first track,
    /// whose lanes are shown.
    pub fn on_lane(&self, secs: f64, lane: usize, part: f32) -> Pos2 {
        let l = self.app.layout();
        pos2(self.at(secs, 0, 0.0).x, l.lanes.top() + self.down(0, 1.0) + (lane as f32 + part) * l.sub_h)
    }
}

impl Rig {
    /// The middle of the column of headers, left of the lanes: the tracks', the take rows'
    /// and the Tempo lane's headers all begin and end at the same x.
    pub fn header_x(&self) -> f32 {
        self.app.layout().headers[0].rect.center().x
    }

    /// The header of lane row `lane` of the first track, whose take lanes are shown.
    pub fn take_head(&self, lane: usize) -> egui::Rect {
        let (top, bottom) = (self.on_lane(0.0, lane, 0.0).y, self.on_lane(0.0, lane, 1.0).y);
        egui::Rect::from_min_max(pos2(self.head(0).rect.left(), top), pos2(self.app.layout().lanes.left(), bottom))
    }

    /// Where the text `label` is drawn in the header of lane row `lane` of the first track:
    /// its name, or "S" on its button for hearing it alone.
    pub fn in_take_head(&self, lane: usize, label: &str) -> Pos2 {
        let head = self.take_head(lane);
        let found = self.texts().into_iter().find(|(r, text)| text == label && head.contains(r.center()));
        found.unwrap_or_else(|| panic!("no {label:?} in {:?}", self.texts_in(head))).0.center()
    }

    /// The point in the ruler at `secs`, `part` of the way down it: its upper half places
    /// the playhead, its lower half draws a range.
    pub fn on_ruler(&self, secs: f64, part: f32) -> Pos2 {
        let ruler = self.app.layout().ruler;
        pos2(self.at(secs, 0, 0.0).x, ruler.top() + part * ruler.height())
    }

    /// A point in the lanes where nothing is: below the tracks, near the right.
    pub fn empty_lanes(&self) -> Pos2 {
        let l = self.app.layout();
        let below = l.lanes.top() + l.rows_height;
        pos2(l.lanes.right() - 0.1 * l.lanes.width(), (below + l.lanes.bottom()) * 0.5)
    }
}

/// Track 0 holds its own item, cut short to end at 3.5 s, and the second, trimmed to
/// start 1 s into its audio and moved up from track 1 to start at 3 s: a crossfade from
/// 3 to 3.5 s with source left on both sides. Returns the ids, earlier first.
pub fn overlapped(test: &str) -> (Rig, ItemId, ItemId) {
    let mut rig = Rig::new(test);
    let (a, b) = (rig.items(0)[0].id, rig.items(1)[0].id);
    let session = rig.app.session_mut();
    session.view_mut().selection.items = [a].into();
    session.run("item.trim_by", serde_json::json!({ "end": -0.5 })).unwrap();
    session.view_mut().selection.items = [b].into();
    session.run("item.trim_by", serde_json::json!({ "start": 1.0 })).unwrap();
    session.run("item.move_by", serde_json::json!({ "seconds": 2.0, "tracks": -1.0, "crossfade_max": -1.0 })).unwrap();
    rig.frame(vec![], NONE);
    rig.app.session_mut().view_mut().selection.items.clear();
    (rig, a, b)
}

pub fn item_of(rig: &Rig, id: ItemId) -> Item {
    rig.app.session().project().item(id).unwrap().item.clone()
}

impl Rig {
    /// Puts the playhead at `secs` with a click on the ruler (⌘ keeps it off the grid).
    pub fn playhead_to(&mut self, secs: f64) {
        self.click(self.on_ruler(secs, 0.15), CMD);
        // While playing, the playhead runs a little ahead of the place it was put.
        assert!((self.app.session().view().cursor - secs).abs() < 0.06);
    }

    pub fn cursor(&self) -> f64 {
        self.app.session().view().cursor
    }

    /// The first item of lane `lane` of track 0.
    pub fn lane_item(&self, lane: usize) -> Item {
        self.tracks()[0].lanes[lane].items[0].clone()
    }

    /// A point just inside the left (or right) end of an item that is at `secs`.
    pub fn edge(&self, secs: f64, right: bool, lane: usize) -> Pos2 {
        self.on_lane(secs, lane, 0.5) + vec2(if right { -2.0 } else { 2.0 }, 0.0)
    }
}

impl Rig {
    /// The bar numbers (from 1) and tempos of the tempo points.
    pub fn points(&self) -> Vec<(u32, f64, bool)> {
        let map = self.tempo();
        map.points().iter().map(|p| (map.bar_at(p.beat).0 + 1, p.bpm, p.ramp)).collect()
    }

    /// A tempo point at bar 3, 4 s in, made by double-clicking and then settled.
    pub fn with_tempo_point(test: &str) -> Self {
        let mut rig = Rig::new(test);
        rig.double_click(rig.in_tempo(5.0 * 60.0));
        assert_eq!(rig.points(), [(1, 120.0, false), (3, 120.0, false)]);
        rig.wait(1.0);
        rig
    }
}

pub const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: false };

/// The keys a test presses as ⌃ with a key, as they are pressed here: ⌃ on a Mac, Alt+Shift
/// elsewhere, where what a Mac has on ⌃ is (`keymap::CONTROL`). ⌃ with the pointer stays.
fn mac_control(modifiers: Modifiers) -> Modifiers {
    match cfg!(target_os = "macos") || !modifiers.ctrl || modifiers.command {
        true => modifiers,
        false => Modifiers { ctrl: false, alt: true, shift: true, ..modifiers },
    }
}

impl Rig {
    /// The middle of the line of the open context menu that is titled `title`.
    /// In the menu or in its open submenu.
    pub fn menu_row(&self, title: &str) -> Pos2 {
        let menu = self.app.context_menu_rect().expect("no context menu is open");
        let sub = self.app.context_submenu_rect().unwrap_or(Rect::NOTHING);
        let found = self.texts().into_iter().find(|(r, text)| text == title && (menu.contains_rect(*r) || sub.contains_rect(*r)));
        found.unwrap_or_else(|| panic!("no line {title:?} in {:?}", self.texts_in(menu))).0.center()
    }

    /// Clicks the line of the open context menu titled `title`, first opening the submenu
    /// it is in when it is in one.
    pub fn choose(&mut self, title: &str) {
        let lines = self.app.context_menu().expect("no context menu is open");
        let holder = lines.iter().find_map(|line| match line {
            moody_ui::MenuItem::Sub { title: sub, items }
                if items.iter().any(|i| matches!(i, moody_ui::MenuItem::Action { title: t, .. } if t == title)) =>
            {
                Some(*sub)
            }
            _ => None,
        });
        if let Some(sub) = holder.filter(|_| !self.submenu_holds(title)) {
            let at = self.menu_row(sub);
            self.click(at, NONE);
        }
        let at = self.menu_row(title);
        self.click(at, NONE);
    }

    /// Whether a submenu is open that holds `title`.
    fn submenu_holds(&self, title: &str) -> bool {
        let lines = self.app.context_submenu().unwrap_or_default();
        lines.iter().any(|i| matches!(i, moody_ui::MenuItem::Action { title: t, .. } if t == title))
    }

    /// The ids of the lines of the open context menu, separators left out.
    pub fn menu_ids(&self) -> Vec<&'static str> {
        // With the lines of its submenus.
        let lines = self.app.context_menu().expect("no context menu is open");
        moody_ui::MenuItem::flat(&lines)
            .into_iter()
            .filter_map(|line| match line {
                moody_ui::MenuItem::Action { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    }

    pub fn selected_items(&self) -> std::collections::BTreeSet<ItemId> {
        self.app.session().view().selection.items.clone()
    }

    pub fn undo_title(&self) -> Option<String> {
        self.app.session().undo_title().map(str::to_string)
    }
}

impl Rig {
    /// Selects track `row` and runs `action` on it.
    pub fn on_track(&mut self, row: usize, action: &str, args: serde_json::Value) {
        let id = self.tracks()[row].id;
        self.app.session_mut().view_mut().selection.tracks = [id].into();
        self.app.session_mut().run(action, args).unwrap();
        self.frame(vec![], NONE);
    }

    /// Arms track `row`, recording from input channel `first` (1-based).
    /// Lets go of the tracks, so that none is armed by being selected.
    pub fn select_no_tracks(&mut self) {
        self.app.session_mut().view_mut().selection.tracks.clear();
        self.frame(vec![], NONE);
    }

    /// By hand, as its R does: the selection is left as it was, so the track stays armed
    /// wherever the selection goes.
    pub fn arm(&mut self, row: usize, first: u16) {
        let id = self.tracks()[row].id;
        let was = std::mem::replace(&mut self.app.session_mut().view_mut().selection.tracks, [id].into());
        self.app.session_mut().run("track.set_input", serde_json::json!({ "first": first, "count": 1 })).unwrap();
        self.app.session_mut().view_mut().selection.tracks = was;
        self.toggle_arm(row);
    }

    /// Arms or disarms track `row` as its R does, selecting nothing.
    pub fn toggle_arm(&mut self, row: usize) {
        let id = self.tracks()[row].id;
        self.app.session_mut().run("track.toggle_arm", serde_json::json!({ "track": id.to_string() })).unwrap();
        self.frame(vec![], NONE);
    }

    /// The level meter of track `row`.
    pub fn meter(&self, row: usize) -> moody_ui::MeterReading {
        self.app.meter(self.tracks()[row].id).expect("the track has a meter")
    }
}

/// A 3 s stereo file of a constant `level`, for a meter to read.
pub fn flat(name: &str, level: f32) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    moody_engine::save_wav(&path, 48_000, &vec![level; 48_000 * 3 * 2]).unwrap();
    path
}

/// A file dropped from the Finder, as the window is handed it.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

impl Rig {
    /// Drops `path` (a file or a folder) on the window at `at`, as from the Finder.
    pub fn drop_file(&mut self, path: &Path, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)], NONE);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events: vec![Event::PointerMoved(at)],
            focused: true,
            ..Default::default()
        };
        input.dropped_files.push(std::sync::Arc::new(Dropped(path.to_path_buf())));
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        self.renderer.handle_delta(&mut output.textures_delta);
        self.output = output;
        self.frame(vec![], NONE);
    }

    /// A frame with `paths` dragged over the window from the Finder, the pointer at `at`
    /// (the real window learns it from the system; see `picker::pointer_in_window`).
    pub fn hover_files(&mut self, paths: &[&Path], at: Pos2) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events: vec![Event::PointerMoved(at)],
            focused: true,
            ..Default::default()
        };
        input.hovered_files =
            paths.iter().map(|p| egui::HoveredFile { path: Some(p.to_path_buf()), ..Default::default() }).collect();
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        self.renderer.handle_delta(&mut output.textures_delta);
        self.output = output;
    }

    /// Hovers `paths` at `at` until every one of them has been read, or a second has passed.
    pub fn hover_read(&mut self, paths: &[&Path], at: Pos2) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            self.hover_files(paths, at);
            if self.app.hovered_read() || std::time::Instant::now() > until {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Opens the project at `path` in a new window and waits for its audio, whatever the
    /// status line then says: for projects with files missing.
    pub fn reopen(test: &str, path: &Path) -> Self {
        Self::restart(test, vec![path.to_path_buf()])
    }

    /// A new window started with `paths`, as from the command line, with the test's config
    /// folder as the last window left it (settings, recent projects); waits for its audio.
    pub fn restart(test: &str, paths: Vec<PathBuf>) -> Self {
        let dirs = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home"));
        std::fs::create_dir_all(&dirs).unwrap();
        let options = Options {
            paths,
            started: Instant::now(),
            audio: false,
            simulated: None,
            ideas_dir: dirs.join("Ideas"),
            cache_dir: dirs.join("Cache"),
            machine_path: dirs.join("settings.json"),
            settings_path: dirs.join("settings.toml"),
            themes_dir: dirs.join("themes"),
            keymap_path: dirs.join("keymap.toml"),
            plugin_dirs: Vec::new(),
            finder: false,
            title_bar: false,
            assistant: Some(stand_in()),
            reports: Some(reports_in(&dirs)),
            updates: None,
        };
        let mut rig = Self::with_app(test, App::new(options));
        for _ in 0..3 {
            rig.frame(vec![], NONE);
        }
        rig.settle();
        rig
    }

    /// Frames until the transients and levels of every loaded file are found (D-8, D-11).
    pub fn analysed(&mut self) {
        let deadline = Instant::now() + HUNG;
        loop {
            let time = self.time;
            self.frame(vec![], NONE);
            self.time = time + 1e-4;
            if self.app.analysing() == 0 && self.app.loading() == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "the files were never analysed");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.frame(vec![], NONE);
    }

    /// Frames until no audio file is loading.
    pub fn settle(&mut self) {
        let deadline = Instant::now() + HUNG;
        loop {
            let time = self.time;
            self.frame(vec![], NONE);
            self.time = time + 1e-4;
            if self.app.loading() == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "the audio never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.frame(vec![], NONE);
    }
}

impl Rig {
    /// Opens the mixer with ⌘1.
    pub fn open_mixer(&mut self) {
        self.key(Key::Num1, CMD);
        assert!(self.app.mixer_shown());
    }

    /// Where everything in the mixer is; it must be shown.
    pub fn mixer(&self) -> moody_ui::MixerLayout {
        self.app.mixer_layout().expect("the mixer is not shown")
    }

    /// The mixer strip of the track on `row` of the track tree, counted as `tracks` does.
    pub fn strip(&self, row: usize) -> moody_ui::StripLayout {
        let id = self.tracks()[row].id;
        self.mixer().strip(Some(id)).cloned().expect("the track has no strip")
    }

    /// The master's strip.
    pub fn master(&self) -> moody_ui::StripLayout {
        self.mixer().strip(None).cloned().expect("there is no master strip")
    }

    /// Where the cap of the fader of `strip` is drawn now.
    pub fn fader_cap(&self, strip: &moody_ui::StripLayout, db: f64) -> Pos2 {
        let (foot, top) = strip.travel();
        pos2(strip.groove_x(), foot - (foot - top) * moody_ui::fader_pos(db) as f32)
    }

    pub fn gain(&self, row: usize) -> f64 {
        self.tracks()[row].props.gain_db
    }
}

/// The test plug-in (`moody-test-clap`) as a bundle called `name` in `dir`, built by a cargo
/// of its own as `moody-plugins`' tests build it: once per test binary, as tests running side
/// by side would otherwise copy it while another's cargo writes it. The name sets its mode:
/// one with `slow` in it takes 300 ms over its entry and over making each instance.
pub fn test_plugin_named(dir: &Path, name: &str) -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let library = BUILT.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-clap");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--quiet", "-p", "moody-test-clap", "--target-dir"])
            .arg(&target)
            .status()
            .expect("cannot run cargo");
        assert!(status.success(), "the test plug-in did not build");
        let name = format!("{}moody_test_clap{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        target.join("debug").join(name)
    });
    let path = dir.join(format!("{name}.clap"));
    if cfg!(target_os = "macos") {
        let macos = path.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::copy(library, macos.join(name)).unwrap();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>{name}</string>\
             <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n"
        );
        std::fs::write(path.join("Contents").join("Info.plist"), plist).unwrap();
    } else {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(library, &path).unwrap();
    }
    path
}

/// The VST3 test plug-in (`moody-test-vst3`) as a bundle in `dir`, built as `test_plugin_named`
/// builds the CLAP one, in a target directory of its own.
pub fn test_vst3_plugin(dir: &Path) -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let library = BUILT.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-vst3");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--quiet", "-p", "moody-test-vst3", "--target-dir"])
            .arg(&target)
            .status()
            .expect("cannot run cargo");
        assert!(status.success(), "the VST3 test plug-in did not build");
        let name = format!("{}moody_test_vst3{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        target.join("debug").join(name)
    });
    let path = dir.join("moody-test.vst3");
    let binary = vst3_binary(&path);
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::copy(library, &binary).unwrap();
    if cfg!(target_os = "macos") {
        let plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>moody-test</string>\
             <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n";
        std::fs::write(path.join("Contents").join("Info.plist"), plist).unwrap();
    }
    path
}

/// The library in a `.vst3` that `test_vst3_plugin` made, laid out as on this platform.
fn vst3_binary(bundle: &Path) -> PathBuf {
    let name = bundle.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if cfg!(target_os = "macos") {
        bundle.join("Contents").join("MacOS").join(name)
    } else {
        let file = if cfg!(windows) { format!("{name}.vst3") } else { format!("{name}.so") };
        bundle.join("Contents").join(moody_plugins::vst3_arch_folder()).join(file)
    }
}

impl Rig {
    /// A window with the test plug-in installed and one track, on the simulated device when
    /// `audio`, else with no device at all; `settings` as the settings file. The scan's
    /// cache is primed as a scan would leave it, so no helper process is needed and no
    /// plug-in of this machine is looked at.
    pub fn with_plugins(test: &str, audio: bool, settings: Option<&str>) -> Self {
        Self::with_plugin_bundles(test, audio, settings, false, "moody-test")
    }

    /// As `with_plugins`, with the VST3 test plug-in installed beside the CLAP one.
    pub fn with_vst3_plugins(test: &str) -> Self {
        Self::with_plugin_bundles(test, true, None, true, "moody-test")
    }

    /// As `with_plugins` on the simulated device, with the CLAP test plug-in in its slow
    /// mode: making an instance takes 300 ms, a frame of its own.
    pub fn with_slow_plugins(test: &str, settings: Option<&str>) -> Self {
        Self::with_plugin_bundles(test, true, settings, false, "moody-slow")
    }

    /// As `with_plugins` on the simulated device, opening the project at `path`.
    pub fn with_plugins_opening(test: &str, path: &Path) -> Self {
        Self::plugins_rig(test, true, None, false, "moody-test", vec![path.to_path_buf()])
    }

    fn with_plugin_bundles(test: &str, audio: bool, settings: Option<&str>, vst3: bool, name: &str) -> Self {
        Self::plugins_rig(test, audio, settings, vst3, name, vec![wav(&format!("{test}.wav"))])
    }

    /// How many instances of the CLAP test plug-in this rig's copy of it has now: made, and
    /// not yet destroyed (by the engine, a render, or one being loaded).
    pub fn clap_instances(&self) -> u32 {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}-home", self.test));
        let bundle = home.join("CLAP").join("moody-test.clap");
        let binary = if cfg!(target_os = "macos") { bundle.join("Contents").join("MacOS").join("moody-test") } else { bundle };
        // SAFETY: the library is the test plug-in, loaded already by the host, and the
        // function has this signature there.
        unsafe {
            let library = libloading::Library::new(&binary).unwrap();
            let count: libloading::Symbol<extern "C" fn() -> u32> = library.get(b"moody_test_clap_instances").unwrap();
            count()
        }
    }

    /// What the host did to this rig's test plug-ins that CLAP or VST3 forbids, as they
    /// counted it (`moody_test_clap_misbehaviour`): a line per kind. Empty when it behaved,
    /// or when the rig has no plug-ins.
    pub fn plugin_misbehaviour(&self) -> String {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}-home", self.test)).join("CLAP");
        let mut out = String::new();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let bundle = entry.path();
            let name = bundle.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let (binary, symbol): (_, &[u8]) = match bundle.extension().and_then(|e| e.to_str()) {
                Some("clap") if cfg!(target_os = "macos") => {
                    (bundle.join("Contents").join("MacOS").join(&name), b"moody_test_clap_misbehaviour")
                }
                Some("clap") => (bundle.clone(), b"moody_test_clap_misbehaviour"),
                Some("vst3") => (vst3_binary(&bundle), b"moody_test_vst3_misbehaviour"),
                _ => continue,
            };
            // SAFETY: the library is the test plug-in, loaded by the host while the window
            // lives, and the function has this signature there.
            unsafe {
                let Ok(library) = libloading::Library::new(&binary) else { continue };
                let Ok(said) = library.get::<unsafe extern "C" fn(*mut u8, usize) -> usize>(symbol) else { continue };
                let mut buf = vec![0u8; said(std::ptr::null_mut(), 0)];
                said(buf.as_mut_ptr(), buf.len());
                if !buf.is_empty() {
                    out.push_str(&format!("{}:\n{}", entry.file_name().to_string_lossy(), String::from_utf8_lossy(&buf)));
                }
            }
        }
        out
    }

    fn plugins_rig(test: &str, audio: bool, settings: Option<&str>, vst3: bool, name: &str, paths: Vec<PathBuf>) -> Self {
        let home = scratch(&format!("{test}-home"));
        let mut bundles = vec![test_plugin_named(&home.join("CLAP"), name)];
        if vst3 {
            bundles.push(test_vst3_plugin(&home.join("CLAP")));
        }
        let found = bundles
            .into_iter()
            .map(|bundle| {
                let plugins = moody_plugins::describe_bundle(&bundle).unwrap();
                (bundle, moody_plugins::Outcome::Plugins(plugins))
            })
            .collect();
        moody_plugins::prime_cache(&home.join("Cache"), found).unwrap();
        if let Some(settings) = settings {
            std::fs::write(home.join("settings.toml"), settings).unwrap();
        }
        let options = Options {
            paths,
            started: Instant::now(),
            audio,
            simulated: audio.then_some(moody_engine::Drive::Stepped),
            ideas_dir: home.join("Ideas"),
            cache_dir: home.join("Cache"),
            machine_path: home.join("settings.json"),
            settings_path: home.join("settings.toml"),
            themes_dir: home.join("themes"),
            keymap_path: home.join("keymap.toml"),
            plugin_dirs: vec![home.join("CLAP")],
            finder: false,
            title_bar: false,
            assistant: Some(stand_in()),
            reports: Some(reports_in(&home)),
            updates: None,
        };
        let mut rig = Rig::with_app(test, App::new(options));
        let deadline = Instant::now() + HUNG;
        while rig.app.loading() > 0 || rig.tracks().is_empty() {
            assert!(Instant::now() < deadline, "the audio never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(2));
            rig.frame(vec![], NONE);
        }
        rig.wait(0.1);
        rig
    }
}

impl Rig {
    /// The text the last frame drew in the lower zone that is not whole inside it: text
    /// that starts in the zone and crosses its bottom or right edge, or that the panel it
    /// is drawn in cuts. Empty when every panel kept to its room.
    pub fn texts_cut_in_lower_zone(&self) -> Vec<String> {
        let zone = self.app.lower_zone().expect("the lower zone is not shown");
        self.texts_cut_in(zone)
    }

    /// The text the last frame drew in `rect` that is not whole inside it, as
    /// `texts_cut_in_lower_zone` has it.
    pub fn texts_cut_in(&self, rect: egui::Rect) -> Vec<String> {
        let views = moody_ui::scrolled_views(&self.ctx);
        let mut cut = Vec::new();
        for clipped in &self.output.shapes {
            cut_texts(&clipped.shape, clipped.clip_rect, rect, &views, &mut cut);
        }
        cut
    }

    /// The text the last frame drew in the task's window titled `title`, inside the main
    /// window, that is not whole inside it: only what the window drew, not what it covers.
    pub fn texts_cut_in_task(&self, title: &str) -> Vec<String> {
        let rect = self.task_window(title);
        let views = moody_ui::scrolled_views(&self.ctx);
        let mut cut = Vec::new();
        for clipped in self.output.shapes.iter().filter(|c| rect.expand(1.0).contains_rect(c.clip_rect)) {
            cut_texts(&clipped.shape, clipped.clip_rect, rect, &views, &mut cut);
        }
        cut
    }

    /// Where the task's window titled `title` (Render, Media files, Arrangement) was drawn
    /// inside the main window, title line and all.
    pub fn task_window(&self, title: &str) -> egui::Rect {
        let windows = self.app.task_windows();
        let found = windows.iter().find(|(shown, _)| *shown == title);
        found.and_then(|(_, rect)| *rect).unwrap_or_else(|| panic!("no window \"{title}\" inside the main one: {windows:?}"))
    }

    /// Fails when the task's window titled `title`, as it opens and at its least, draws text
    /// cut by an edge. It has its size back after.
    pub fn task_keeps_to_its_room(&mut self, title: &str, what: &str) {
        self.frame(vec![], NONE);
        let rect = self.task_window(title);
        let cut = self.texts_cut_in_task(title);
        assert!(cut.is_empty(), "{what}, at {:?}: {cut:#?}", rect.size());
        let size = self.app.size_task_window(title, None);
        self.frame(vec![], NONE);
        let least = self.task_window(title);
        assert!(least.area() < rect.area(), "{what}: the window did not get smaller");
        let cut = self.texts_cut_in_task(title);
        assert!(cut.is_empty(), "{what}, at its least ({:?}): {cut:#?}", least.size());
        self.app.size_task_window(title, size);
        self.frame(vec![], NONE);
    }

    /// Drags the lower zone's top edge as far down as it goes: the zone at its least.
    pub fn shortest_lower_zone(&mut self) {
        let zone = self.app.lower_zone().expect("the lower zone is not shown");
        let grip = pos2(zone.center().x, zone.top() + 2.0);
        self.drag(grip, grip + vec2(0.0, 600.0), NONE);
        self.frame(vec![], NONE);
    }
}

/// Whether `rect`, drawn clipped to `clip`, is cut only where a list scrolls: at an edge
/// of a scrolled view along the way it scrolls, which `clip` shares.
fn cut_by_scrolling(rect: egui::Rect, clip: egui::Rect, views: &[(egui::Rect, moody_ui::Axis)]) -> bool {
    views.iter().any(|(view, axis)| {
        if !view.expand(1.0).contains_rect(clip) {
            return false;
        }
        // The clip, open past each edge it shares with the view along the way it scrolls.
        let mut open = clip;
        let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
        match axis {
            moody_ui::Axis::Down => {
                if near(clip.top(), view.top()) {
                    open.min.y = f32::NEG_INFINITY;
                }
                if near(clip.bottom(), view.bottom()) {
                    open.max.y = f32::INFINITY;
                }
            }
            moody_ui::Axis::Across => {
                if near(clip.left(), view.left()) {
                    open.min.x = f32::NEG_INFINITY;
                }
                if near(clip.right(), view.right()) {
                    open.max.x = f32::INFINITY;
                }
            }
        }
        open.expand(1.0).contains_rect(rect)
    })
}

fn cut_texts(
    shape: &egui::Shape,
    clip: egui::Rect,
    zone: egui::Rect,
    views: &[(egui::Rect, moody_ui::Axis)],
    cut: &mut Vec<String>,
) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| cut_texts(shape, clip, zone, views, cut)),
        egui::Shape::Text(text) => {
            let rect = text.visual_bounding_rect();
            let words = text.galley.text();
            // Wholly clipped away is not drawn; a point of slack for antialiasing. A line a
            // scrolled list cuts at its edge is as it should be.
            if words.trim().is_empty()
                || !rect.intersects(clip)
                || !zone.contains(rect.intersect(clip).min)
                || (!clip.expand(1.0).contains_rect(rect) && cut_by_scrolling(rect, clip, views))
            {
                return;
            }
            if !zone.expand(1.0).contains_rect(rect) {
                cut.push(format!("{words:?} at {rect:?} crosses the zone's edge {zone:?}"));
            } else if !clip.expand(1.0).contains_rect(rect) {
                cut.push(format!("{words:?} at {rect:?} is cut by its panel {clip:?}"));
            }
        }
        _ => {}
    }
}

/// How long a test waits for work in the background (a render, a freeze, a media job)
/// before it calls it hung: far longer than any takes, as that work runs at a lowered
/// priority and a machine under heavy load can starve it for a long while.
pub const HUNG: std::time::Duration = std::time::Duration::from_secs(600);

impl Rig {
    /// Adds an automation lane of `target` to the track on `row`, through the action.
    pub fn automate(&mut self, row: usize, target: &str) -> moody_model::AutoId {
        self.on_track(row, "automation.add", serde_json::json!({ "target": target }));
        let lanes = &self.tracks()[row].automation.lanes;
        lanes.last().expect("the lane was added").id
    }

    /// Where every automation row shown is.
    pub fn auto_rows(&self) -> Vec<moody_ui::AutoRowLayout> {
        self.app.layout().automation
    }

    /// The automation row of lane `id`; it must be shown.
    pub fn auto_row(&self, id: moody_model::AutoId) -> moody_ui::AutoRowLayout {
        self.auto_rows().into_iter().find(|r| r.lane == id).expect("the lane has no row shown")
    }

    /// The point in the row of lane `id` at `secs` and `part` of the way up its values.
    pub fn on_auto(&self, id: moody_model::AutoId, secs: f64, part: f64) -> Pos2 {
        let row = self.auto_row(id);
        let l = self.app.layout();
        pos2(l.lanes.left() + ((secs - l.scroll_t) * l.pps) as f32, row.y_of(part))
    }

    /// The row under the automation rows of the track on `row`, where a row is added.
    pub fn auto_add(&self, row: usize) -> moody_ui::AutoAddLayout {
        let track = self.tracks()[row].id;
        self.app.layout().automation_adds.into_iter().find(|a| a.track == track).expect("the track's automation is not shown")
    }

    /// Where every take row shown is, the empty one left out.
    pub fn take_rows(&self) -> Vec<moody_ui::TakeRowLayout> {
        self.app.layout().take_rows
    }

    /// The lower edge of the header `head` of a row under a track: the grip of its height.
    pub fn sub_edge(&self, head: egui::Rect) -> Pos2 {
        pos2(head.center().x, head.bottom() - 2.0)
    }

    /// Drags the lower edge of the row with header `head` by `by` points.
    pub fn drag_sub_edge(&mut self, head: egui::Rect, by: f32) {
        // Not a second press of a double click, which would put the height back.
        self.wait(1.0);
        let from = self.sub_edge(head);
        self.drag(from, from + vec2(0.0, by), NONE);
    }

    /// The lane `id` as the document has it.
    pub fn auto_lane(&self, id: moody_model::AutoId) -> moody_model::AutoLane {
        let found = self.tracks().iter().find_map(|t| t.automation.lane(id).cloned());
        found.expect("there is no such lane")
    }

    /// Its points as (seconds, value).
    pub fn auto_points(&self, id: moody_model::AutoId) -> Vec<(f64, f64)> {
        self.auto_lane(id).points.iter().map(|p| (p.t, p.v)).collect()
    }
}

impl Rig {
    /// Where the Editor's parts are; it must be shown.
    pub fn editor(&self) -> moody_ui::EditorLayout {
        self.app.layout().editor.expect("the Editor is not shown")
    }

    /// The point in the Editor's notes at `secs` in the row of `pitch`.
    pub fn in_editor(&self, secs: f64, pitch: u8) -> Pos2 {
        self.editor().at(secs, pitch)
    }

    /// The middle of note `n` of the edited item as the Editor draws it.
    pub fn on_note(&self, n: usize) -> Pos2 {
        self.editor().note(n).unwrap_or_else(|| panic!("note {n} is not in sight")).center()
    }

    /// The notes of MIDI item `id`, as (start tick, length, pitch, velocity).
    pub fn notes_of(&self, id: ItemId) -> Vec<(i64, i64, u8, u8)> {
        let item = self.app.session().project().item(id).expect("there is no such item").item.clone();
        item.midi().expect("not a MIDI item").clip.notes.iter().map(|n| (n.at, n.len, n.pitch, n.vel)).collect()
    }

    /// The places of the selected notes of `id`.
    pub fn selected_notes(&self, id: ItemId) -> Vec<usize> {
        self.app.session().view().selection.notes.iter().filter(|(i, _)| *i == id).map(|(_, n)| *n).collect()
    }
}
