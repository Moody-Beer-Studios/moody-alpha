//! The Render panel (`⌘3`): ticking sources under ranges, the names it will write, its
//! settings, rendering in the background with a bar per job, cancel, the files it wrote and
//! presets saved and loaded. Nothing plays and no device is opened.

use crate::rig::*;
use eframe::egui::{Key, Pos2, Rect, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::TestRenderer;
use moody_engine::render::{Channels, Depth, FileResult, Format, Instances, Outcome, Range, Source};
use moody_ui::{Control, Field, RenderLayout};
use serde_json::json;
use std::time::{Duration, Instant};

impl Rig {
    /// A window with the tracks "Drums" (a folder holding "Kick") and "Bass", and the
    /// sections "Verse" (0–2 s) and "Chorus" (2–4 s), the Render panel open.
    pub(crate) fn for_render(test: &str) -> Rig {
        let mut rig = Rig::with_tracks(test, &["kick", "bass"]);
        let ids = rig.track_ids();
        let session = rig.app.session_mut();
        session.view_mut().selection.tracks = [ids[0]].into();
        session.run("track.add", json!({})).unwrap();
        let folder = *session.view().selection.tracks.iter().next().unwrap();
        session.run("track.rename", json!({ "name": "Drums" })).unwrap();
        session.run("track.move_to", json!({ "index": 0 })).ok();
        session.view_mut().selection.tracks = [ids[0]].into();
        session.run("track.move_into", json!({ "parent": folder.to_string() })).unwrap();
        session.view_mut().selection.tracks = [ids[0]].into();
        session.run("track.rename", json!({ "name": "Kick" })).unwrap();
        session.view_mut().selection.tracks = [ids[1]].into();
        session.run("track.rename", json!({ "name": "Bass" })).unwrap();
        session.run("section.add", json!({ "name": "Verse", "at_bar": 1, "bars": 1 })).unwrap();
        session.run("section.add", json!({ "name": "Chorus", "at_bar": 2, "bars": 1 })).unwrap();
        session.view_mut().selection.tracks.clear();
        rig.key(Key::Num3, CMD);
        assert!(rig.app.render_shown());
        rig.frame(vec![], NONE);
        rig
    }

    pub(crate) fn panel(&self) -> RenderLayout {
        self.app.render_layout().expect("the Render panel is not shown")
    }

    pub(crate) fn id_of(&self, name: &str) -> Source {
        let project = self.app.session().project();
        let tracks = project.tracks_flat();
        Source::Track(tracks.iter().find(|(t, _)| t.props.name == name).unwrap_or_else(|| panic!("no track {name}")).0.id)
    }

    pub(crate) fn section(&self, name: &str) -> Range {
        Range::Section(self.sections().iter().find(|s| s.name == name).unwrap().id)
    }

    pub(crate) fn cell(&self, source: Source, range: Range) -> Pos2 {
        self.panel().cell(source, range).expect("no such cell").center()
    }

    /// Asks the window to close, as its close button or ⌘Q would; whether it held back.
    fn close_window(&mut self) -> bool {
        let mut input = eframe::egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(1440.0, 900.0))),
            time: Some(self.time),
            focused: true,
            ..Default::default()
        };
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(PIXELS_PER_POINT);
        root.events.push(ViewportEvent::Close);
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        self.renderer.handle_delta(&mut output.textures_delta);
        let commands = output.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default();
        commands.contains(&ViewportCommand::CancelClose)
    }

    /// Lets frames pass until no render runs, for at most a while. The device runs meanwhile,
    /// as a real one does: a render lent the playing plug-ins waits for its audio thread.
    pub(crate) fn rendered(&mut self) {
        let deadline = Instant::now() + HUNG;
        while self.app.rendering() {
            assert!(Instant::now() < deadline, "the render never ended");
            std::thread::sleep(Duration::from_millis(5));
            self.wait(0.005);
        }
        self.frame(vec![], NONE);
    }
}

fn names(rig: &Rig, rect: Rect) -> Vec<String> {
    rig.texts_in(rect)
}

#[test]
fn the_render_panel_lists_sources_down_and_ranges_across_and_ticks_cells_rows_and_columns() {
    let mut rig = Rig::for_render("render-matrix");
    let panel = rig.panel();
    let rows: Vec<String> = panel.rows.iter().flat_map(|(_, _, r)| rig.texts_in(*r)).collect();
    assert_eq!(rows, ["Master", "Drums", "Kick", "Bass"]);
    let depths: Vec<usize> = panel.rows.iter().map(|(_, d, _)| *d).collect();
    assert_eq!(depths, [0, 0, 1, 0], "a folder's tracks are indented under it");
    let columns: Vec<String> = panel.columns.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert_eq!(columns, ["Song", "Selection", "Verse", "Chorus"]);
    // The master over the song is ticked to begin with.
    assert_eq!(rig.app.render_ticks(), vec![(Source::Master, Range::Song)]);

    let (bass, verse) = (rig.id_of("Bass"), rig.section("Verse"));
    rig.click(rig.cell(bass, verse), NONE);
    rig.click(rig.cell(Source::Master, Range::Song), NONE);
    assert_eq!(rig.app.render_ticks(), vec![(bass, verse)]);
    // A column's head ticks it down, a row's name across; again, untick.
    let chorus = rig.panel().column(rig.section("Chorus")).unwrap().center();
    rig.click(chorus, NONE);
    assert_eq!(rig.app.render_ticks().len(), 5);
    rig.click(chorus, NONE);
    assert_eq!(rig.app.render_ticks(), vec![(bass, verse)]);
    let kick = rig.panel().row(rig.id_of("Kick")).unwrap().center();
    rig.click(kick, NONE);
    assert_eq!(rig.app.render_ticks().len(), 5);

    // The names it will write, as the pattern makes them, and how many.
    let preview = names(&rig, rig.panel().preview);
    let project = rig.app.store().unwrap().name();
    let want: Vec<String> =
        ["Kick - Song", "Kick - Verse", "Kick - Chorus", "Bass - Verse"].iter().map(|n| format!("{project} - {n}.wav")).collect();
    assert_eq!(preview[0], "Into Renders");
    // In the matrix's order, with what cannot be rendered said where it would be.
    let named: Vec<String> = preview[1..].iter().filter(|n| n.ends_with(".wav")).cloned().collect();
    assert_eq!(named, want);
    assert_eq!(preview[2], "Kick · Selection: there is no time selection");
    assert_eq!(names(&rig, rig.panel().render), ["Render 4 files"]);
    // ⌘3 again closes it, and the view keeps which panel was open.
    rig.key(Key::Num3, CMD);
    assert!(!rig.app.render_shown());
}

#[test]
fn the_settings_and_the_name_pattern_change_what_will_be_written() {
    let mut rig = Rig::for_render("render-settings");
    rig.click(rig.panel().button(Control::Format(Format::Flac)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().format, Format::Flac);
    assert!(rig.panel().button(Control::Bits(Depth::Float32)).is_none(), "FLAC has no float");
    rig.click(rig.panel().button(Control::Bits(Depth::Int16)).unwrap().center(), NONE);
    rig.click(rig.panel().button(Control::Rate(Some(44_100))).unwrap().center(), NONE);
    rig.click(rig.panel().button(Control::Channels(Channels::Mono)).unwrap().center(), NONE);
    rig.click(rig.panel().button(Control::Through(true)).unwrap().center(), NONE);
    let s = rig.app.render_settings().clone();
    assert_eq!(
        (s.format, s.depth, s.rate, s.channels, s.through_master),
        (Format::Flac, Depth::Int16, Some(44_100), Channels::Mono, true)
    );

    rig.click(rig.panel().field(Field::Pattern).unwrap().center(), NONE);
    rig.text("{source} {rate} {bits}");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.render_settings().pattern, "{source} {rate} {bits}");
    assert_eq!(names(&rig, rig.panel().preview)[1], "Master 44.1k 16.flac");
    // The tail: typed, then back to what the fx say.
    rig.click(rig.panel().field(Field::Tail).unwrap().center(), NONE);
    rig.text("1,5");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.render_settings().tail, Some(1.5));
    assert!(names(&rig, rig.panel().settings).contains(&"1.5 s".to_string()));
    rig.click(rig.panel().button(Control::TailAuto).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().tail, None);
    // Escape leaves a field as it was.
    rig.click(rig.panel().field(Field::Pattern).unwrap().center(), NONE);
    rig.text("nope");
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.render_settings().pattern, "{source} {rate} {bits}");
}

#[test]
fn mp3_swaps_bits_for_bitrate_drops_dither_and_stops_the_rate_at_48k() {
    let mut rig = Rig::for_render("render-mp3");
    let button = |rig: &Rig, c: Control| rig.panel().button(c);
    rig.click(button(&rig, Control::Bits(Depth::Int16)).unwrap().center(), NONE);
    rig.click(button(&rig, Control::Format(Format::Mp3)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().format, Format::Mp3);
    // Bitrate where Bits was, 320 lit; no Dither; Project, 44.1k and 48k.
    let settings = names(&rig, rig.panel().settings);
    assert!(settings.contains(&"Bitrate".to_string()) && !settings.contains(&"Bits".to_string()), "{settings:?}");
    assert!(!settings.contains(&"Dither".to_string()), "{settings:?}");
    for b in [128, 192, 256, 320] {
        assert!(button(&rig, Control::Bitrate(b)).is_some(), "{b} kbps");
    }
    assert!(button(&rig, Control::Bits(Depth::Int16)).is_none() && button(&rig, Control::Dither(None)).is_none());
    assert!(button(&rig, Control::Rate(Some(96_000))).is_none() && button(&rig, Control::Rate(Some(88_200))).is_none());
    assert!(button(&rig, Control::Rate(Some(48_000))).is_some());
    assert_eq!(rig.app.render_settings().bitrate, 320);
    rig.click(button(&rig, Control::Bitrate(192)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().bitrate, 192);
    rig.click(rig.panel().field(Field::Pattern).unwrap().center(), NONE);
    rig.text("{source} {rate} {bits}");
    rig.key(Key::Enter, NONE);
    assert_eq!(names(&rig, rig.panel().preview)[1], "Master 48k 192k.mp3");
    // A project at 96 kHz is written at 48: the Project button says so.
    rig.app.session_mut().run("project.set_rate", json!({ "rate": "96000" })).unwrap();
    rig.frame(vec![], NONE);
    assert!(names(&rig, rig.panel().settings).contains(&"Project (48k)".to_string()));
    assert_eq!(names(&rig, rig.panel().preview)[1], "Master 48k 192k.mp3");
    // WAV again: Bits and Dither as they were.
    rig.click(button(&rig, Control::Format(Format::Wav)).unwrap().center(), NONE);
    let s = rig.app.render_settings().clone();
    assert_eq!((s.format, s.depth), (Format::Wav, Depth::Int16));
    assert!(button(&rig, Control::Dither(None)).is_some() && button(&rig, Control::Rate(Some(96_000))).is_some());
    assert!(names(&rig, rig.panel().settings).contains(&"Project".to_string()));
    // Rendered as MP3 from the panel: a file that starts with a frame, measured as it decodes.
    rig.click(button(&rig, Control::Format(Format::Mp3)).unwrap().center(), NONE);
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    let results = rig.app.render_results();
    let mp3 = &results[0];
    assert!(!mp3.is_empty() && mp3.iter().all(|r| r.outcome == Outcome::Wrote && r.name.ends_with(".mp3")), "{mp3:?}");
    for result in mp3 {
        let bytes = std::fs::read(&result.path).unwrap();
        assert_eq!((bytes[0], bytes[1] & 0xe0), (0xff, 0xe0), "{} starts with a frame", result.name);
        assert!(result.reading.is_some_and(|r| r.true_peak.is_finite()), "{result:?}");
    }
}

#[test]
fn rendering_from_the_panel_writes_what_it_named_and_lists_each_file_to_reveal() {
    let mut rig = Rig::for_render("render-run");
    let bass = rig.id_of("Bass");
    rig.click(rig.cell(bass, rig.section("Chorus")), NONE);
    let preview: Vec<String> = names(&rig, rig.panel().preview)[1..].to_vec();
    rig.click(rig.panel().render.center(), NONE);
    assert!(rig.app.rendering() || !rig.app.render_results().is_empty());
    rig.frame(vec![], NONE);
    assert_eq!(rig.panel().jobs.len(), 1, "a bar for the job");
    rig.rendered();
    let results = rig.app.render_results();
    assert_eq!(results.len(), 1);
    let written: Vec<String> = results[0].iter().map(|r| r.name.clone()).collect();
    assert_eq!(written, preview, "what was written is what was named");
    let renders = rig.app.store().unwrap().dir().join("Renders");
    for result in &results[0] {
        assert_eq!(result.outcome, Outcome::Wrote);
        assert_eq!(result.path.parent().unwrap(), renders);
        let wav = hound_free_frames(&result.path);
        assert!(wav > 0);
    }
    // Each file is listed, and a click shows it in the Finder (only noted here).
    let panel = rig.panel();
    assert_eq!(panel.files.len(), 2);
    let listed = names(&rig, panel.output);
    assert!(listed.iter().any(|t| t.contains("done")), "{listed:?}");
    assert!(listed.iter().filter(|t| *t == "Reveal").count() == 2, "{listed:?}");
    rig.click(panel.files[1].1.center(), NONE);
    assert_eq!(rig.app.revealed(), [panel.files[1].0.clone()]);
    assert!(rig.app.message().contains("rendered 2 files"), "{}", rig.app.message());
    // The names that are taken now go on to the next number, and say why.
    assert_eq!(names(&rig, rig.panel().preview)[1], preview[0].replace(".wav", " 2.wav  name taken"));
    // How loud each came out, beside it.
    assert!(listed.iter().any(|t| t.ends_with("dBTP")), "{listed:?}");
    assert!(results[0].iter().all(|r| r.reading.is_some_and(|l| l.integrated > -40.0 && l.true_peak.is_finite())), "{results:?}");
}

/// The length of a WAV file in frames, from its header.
fn hound_free_frames(path: &std::path::Path) -> u64 {
    moody_engine::Audio::probe_wav(path).unwrap().2
}

#[test]
fn render_commands_reach_the_master_the_selected_tracks_and_a_preset_from_the_menus() {
    let mut rig = Rig::for_render("render-commands");
    let file = rig.app.menus().into_iter().find(|m| m.title == "File").unwrap();
    let titles: Vec<String> = file
        .lines()
        .into_iter()
        .filter_map(|i| match i {
            moody_ui::MenuItem::Action { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    for title in ["Render…", "Render master", "Render stems of selected tracks", "Render with preset…", "Save render preset as…"]
    {
        assert!(titles.iter().any(|t| t == title), "{title} is not in {titles:?}");
    }
    assert_eq!(rig.app.shortcut("render.panel").as_deref(), Some(keys("⌘3").as_str()));
    rig.app.run_menu("render.master");
    rig.rendered();
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.run_menu("render.selected_stems");
    rig.rendered();
    rig.palette("Render with preset", &["Stems"]);
    rig.rendered();
    let results = rig.app.render_results();
    let names: Vec<Vec<String>> = results.iter().map(|job| job.iter().map(|r| r.name.clone()).collect()).collect();
    let project = rig.app.store().unwrap().name();
    let n = |s: &str| format!("{project} - {s} - Song.wav");
    assert_eq!(names[0], [n("Master")]);
    assert_eq!(names[1], [n("Kick"), n("Bass")]);
    assert_eq!(names[2], [n("Drums"), n("Bass").replace(".wav", " 2.wav")]);
    assert!(results.iter().flatten().all(|r| r.outcome == Outcome::Wrote));
}

#[test]
fn a_preset_saved_from_the_panel_brings_back_its_ticks_and_settings() {
    let mut rig = Rig::for_render("render-preset");
    let (verse, chorus) = (rig.section("Verse"), rig.section("Chorus"));
    rig.click(rig.panel().column(verse).unwrap().center(), NONE);
    rig.click(rig.cell(Source::Master, Range::Song), NONE);
    rig.click(rig.cell(Source::Master, verse), NONE);
    rig.click(rig.cell(rig.id_of("Kick"), verse), NONE);
    rig.click(rig.panel().button(Control::Format(Format::Flac)).unwrap().center(), NONE);
    let ticks = rig.app.render_ticks();
    assert_eq!(ticks.len(), 2);
    rig.click(rig.panel().save.center(), NONE);
    rig.text("Verses");
    rig.key(Key::Enter, NONE);

    let file = rig.app.store().unwrap().dir().join("presets/render/Verses.toml");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}: {}", rig.app.message()));
    assert!(text.contains("sources = [\"all-stems\"]"), "every top-level track is all the stems: {text}");
    // A project's preset names the section by id too, so that a rename does not lose it.
    let verse_id = rig.sections().iter().find(|s| s.name == "Verse").unwrap().id;
    assert!(text.contains(&format!("ranges = [\"section:Verse#{verse_id}\"]")), "{text}");
    assert!(text.contains("format = \"flac\""));
    assert_eq!(names(&rig, rig.panel().settings).iter().filter(|t| *t == "Verses").count(), 1, "the preset's name is shown");

    // Changed, then loaded back.
    rig.click(rig.cell(Source::Master, chorus), NONE);
    rig.click(rig.panel().button(Control::Format(Format::Wav)).unwrap().center(), NONE);
    rig.click(rig.panel().load.center(), NONE);
    rig.text("Verses");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.render_settings().format, Format::Flac);
    let mut back = rig.app.render_ticks();
    back.sort();
    let mut ticks = ticks;
    ticks.sort();
    assert_eq!(back, ticks);
}

#[test]
fn a_render_is_cancelled_from_its_bar_and_leaves_no_partial_file() {
    let mut rig = Rig::for_render("render-cancel");
    // Ten minutes of tail: long enough to be stopped in.
    rig.click(rig.panel().field(Field::Tail).unwrap().center(), NONE);
    rig.text("600");
    rig.key(Key::Enter, NONE);
    rig.click(rig.cell(rig.id_of("Bass"), Range::Song), NONE);
    rig.click(rig.panel().render.center(), NONE);
    rig.frame(vec![], NONE);
    let cancel = rig.panel().jobs[0].1.expect("a running job can be cancelled");
    rig.click(cancel.center(), NONE);
    rig.rendered();
    let results = &rig.app.render_results()[0];
    assert!(results.iter().any(|r| r.outcome == Outcome::Cancelled), "{results:?}");
    let renders = rig.app.store().unwrap().dir().join("Renders");
    let left: Vec<String> = std::fs::read_dir(&renders)
        .map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    assert!(left.iter().all(|n| !n.ends_with(".part")), "{left:?}");
    for result in results.iter().filter(|r| r.outcome == Outcome::Cancelled) {
        assert!(!result.path.exists());
    }
    assert!(names(&rig, rig.panel().output).iter().any(|t| t.contains("cancelled")));
}

/// Runs `action` with `args` on the track called `name`.
pub(crate) fn on(rig: &mut Rig, name: &str, action: &str, args: serde_json::Value) {
    let Source::Track(id) = rig.id_of(name) else { unreachable!() };
    rig.app.session_mut().view_mut().selection.tracks = [id].into();
    rig.app.session_mut().run(action, args).unwrap();
    rig.app.session_mut().view_mut().selection.tracks.clear();
}

/// The files of each job that were written, in the order of the job.
pub(crate) fn wrote(rig: &Rig, job: usize) -> Vec<FileResult> {
    let results = rig.app.render_results()[job].clone();
    assert!(results.iter().all(|r| r.outcome == Outcome::Wrote), "{results:?}");
    results
}

pub(crate) fn bytes(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_window_and_moody_render_write_the_same_bytes_for_the_same_preset() {
    let mut rig = Rig::for_render("render-same");
    on(&mut rig, "Bass", "fx.add", json!({ "kind": "reverb" }));
    rig.app.session_mut().run("fx.add", json!({ "kind": "limiter", "track": "master" })).unwrap();
    rig.frame(vec![], NONE);
    let store = rig.app.store().unwrap().clone();
    let presets = store.dir().join("presets/render");
    std::fs::create_dir_all(&presets).unwrap();
    // Dithered FLAC of the master and the stems over the song and a section; dithered,
    // mono WAV at another rate of the stems through the master and a track in a folder.
    std::fs::write(
        presets.join("Flac.toml"),
        "sources = [\"master\", \"all-stems\"]\nranges = [\"song\", \"section:Chorus\"]\nformat = \"flac\"\nbits = 16\n\
         dither = true\ntail = 0.5\n",
    )
    .unwrap();
    std::fs::write(
        presets.join("Wav.toml"),
        "sources = [\"all-stems\", \"track:Kick\"]\nranges = [\"section:Verse\"]\nformat = \"wav\"\nbits = 16\nrate = 44100\n\
         dither = true\nchannels = \"mono\"\nthrough_master = true\npattern = \"{n} {source} {range} {rate} {bits}\"\n",
    )
    .unwrap();
    rig.app.write();
    for (n, preset) in ["Flac", "Wav"].into_iter().enumerate() {
        if n == 1 {
            // Changed and not saved: the journal holds it, and `moody render` reads it there.
            on(&mut rig, "Kick", "track.set_gain", json!({ "db": -4.5 }));
            rig.frame(vec![], NONE);
        }
        let out = scratch(&format!("render-same-{preset}"));
        let ask = moody_plugins::Headless {
            project: store.dir().to_path_buf(),
            preset: Some(preset.into()),
            out: Some(out.clone()),
            cache_dir: out.join("cache"),
            config_dir: out.join("config"),
            plugin_dirs: vec![out.join("plug-ins")],
            ..Default::default()
        };
        let mut said = Vec::new();
        let headless = moody_plugins::headless(&ask, &mut |line| said.push(line.to_string())).unwrap();
        assert_eq!(said.iter().any(|s| s.contains("from the journal")), n == 1, "{said:?}");
        rig.palette("Render with preset", &[preset]);
        rig.rendered();
        let window = wrote(&rig, n);
        assert!(window.len() >= 3, "{window:?}");
        let names = |files: &[FileResult]| files.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&headless), names(&window), "{said:?}");
        for (cli, gui) in headless.iter().zip(&window) {
            assert_eq!(cli.outcome, Outcome::Wrote);
            assert_eq!(cli.path.parent(), Some(out.as_path()));
            assert!(bytes(&cli.path) == bytes(&gui.path), "{} differs from the window's", cli.name);
            assert_eq!(cli.reading, gui.reading);
        }
    }
    // Each file has its own dither: the Drums folder holds only the Kick, so their stems
    // are the same sound, and would be the same bytes with the same noise.
    let wav = wrote(&rig, 1);
    let (drums, kick) = (&wav[0], &wav[2]);
    assert!(drums.name.contains("Drums") && kick.name.contains("Kick"));
    assert_eq!(drums.reading, kick.reading);
    assert!(bytes(&drums.path) != bytes(&kick.path));

    // MIDI (N-6): the master's .mid beside its audio, and a track that plays to hardware
    // as its .mid alone, over the song and a section, the same bytes both ways.
    use crate::midifile::{keys_clip, midi_track, pedal_clip};
    midi_track(&mut rig, "Keys", keys_clip(), true);
    midi_track(&mut rig, "Pedal", pedal_clip(), true);
    std::fs::write(
        presets.join("Midi.toml"),
        "sources = [\"master\", \"track:Pedal\"]\nranges = [\"song\", \"section:Chorus\"]\nbits = 16\nmidi = \"also\"\n",
    )
    .unwrap();
    rig.app.write();
    let out = scratch("render-same-Midi");
    let ask = moody_plugins::Headless {
        project: store.dir().to_path_buf(),
        preset: Some("Midi".into()),
        out: Some(out.clone()),
        cache_dir: out.join("cache"),
        config_dir: out.join("config"),
        plugin_dirs: vec![out.join("plug-ins")],
        ..Default::default()
    };
    let mut said = Vec::new();
    let headless = moody_plugins::headless(&ask, &mut |line| said.push(line.to_string())).unwrap();
    assert!(said.iter().any(|s| s.contains("Pedal - Song.mid: plays to hardware: no audio")), "{said:?}");
    rig.palette("Render with preset", &["Midi"]);
    rig.rendered();
    let window = wrote(&rig, 2);
    let names = |files: &[FileResult]| files.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&headless), names(&window));
    assert_eq!(window.iter().filter(|f| f.name.ends_with(".mid")).count(), 4, "{:?}", names(&window));
    assert_eq!(window.len(), 6, "{:?}", names(&window));
    for (cli, gui) in headless.iter().zip(&window) {
        assert_eq!(cli.outcome, Outcome::Wrote);
        assert!(bytes(&cli.path) == bytes(&gui.path), "{} differs from the window's", cli.name);
    }
}

#[test]
fn edits_made_while_it_renders_do_not_change_the_render_and_saving_does_not_wait_for_it() {
    let mut rig = Rig::for_render("render-snapshot");
    rig.palette("Load render preset", &["Stems"]);
    rig.click(rig.cell(Source::Master, Range::Song), NONE);
    rig.click(rig.panel().field(Field::Tail).unwrap().center(), NONE);
    rig.text("10");
    rig.key(Key::Enter, NONE);
    rig.click(rig.panel().button(Control::Bits(Depth::Int16)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_ticks().len(), 3);
    // The project untouched.
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    let before = wrote(&rig, 0);

    // Again, and while it renders: an item moved, a fader down, the master muted, one of
    // them undone, the project saved.
    rig.click(rig.panel().render.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.rendering());
    let item =
        rig.app.session().project().tracks_flat().iter().find(|(t, _)| t.props.name == "Bass").unwrap().0.lanes[0].items[0].id;
    rig.app.session_mut().view_mut().selection.items = [item].into();
    rig.app.session_mut().run("item.move_by", json!({ "seconds": 0.5 })).unwrap();
    on(&mut rig, "Kick", "track.set_gain", json!({ "db": -30.0 }));
    on(&mut rig, "Bass", "track.toggle_mute", json!({}));
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    rig.frame(vec![], NONE);
    rig.app.write();
    assert!(rig.app.rendering(), "the render still runs: nothing waited for it");
    rig.rendered();
    let after = wrote(&rig, 1);
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(a.name, b.name.replace(".wav", " 2.wav"));
        assert!(bytes(&a.path) == bytes(&b.path), "{} is not the untouched project's", a.name);
    }
    // The edits are there, in the project.
    let project = rig.app.session().project();
    let kick = project.tracks_flat().into_iter().find(|(t, _)| t.props.name == "Kick").unwrap().0;
    assert_eq!(kick.props.gain_db, -30.0);
}

#[test]
fn quitting_while_it_renders_is_held_once_and_then_stops_it_leaving_no_file_half_written() {
    let mut rig = Rig::for_render("render-quit");
    rig.click(rig.panel().field(Field::Tail).unwrap().center(), NONE);
    rig.text("600");
    rig.key(Key::Enter, NONE);
    rig.click(rig.panel().render.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.rendering());
    assert!(rig.close_window(), "the first quit is held while a render runs");
    assert!(rig.app.message().contains("quit again"), "{}", rig.app.message());
    assert!(!rig.close_window(), "the second goes through");
    let renders = rig.app.store().unwrap().dir().join("Renders");
    // The window goes: what it holds goes with it, the render too.
    drop(rig);
    let left: Vec<String> = std::fs::read_dir(&renders)
        .map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_panel_keeps_its_ticks_and_settings_with_the_project_through_a_rename() {
    let mut rig = Rig::for_render("render-kept");
    let (bass, chorus) = (rig.id_of("Bass"), rig.section("Chorus"));
    rig.click(rig.cell(bass, chorus), NONE);
    rig.click(rig.panel().button(Control::Format(Format::Flac)).unwrap().center(), NONE);
    rig.click(rig.panel().field(Field::Pattern).unwrap().center(), NONE);
    rig.text("{n} {source}");
    rig.key(Key::Enter, NONE);
    let ticks = rig.app.render_ticks();
    // Renamed, so that only the ids find them again.
    on(&mut rig, "Bass", "track.rename", json!({ "name": "Low end" }));
    let id = rig.sections().iter().find(|s| s.name == "Chorus").unwrap().id;
    rig.app.session_mut().run("section.rename", json!({ "id": id.to_string(), "name": "Hook" })).unwrap();
    rig.frame(vec![], NONE);
    rig.app.write();
    let dir = rig.app.store().unwrap().dir().to_path_buf();
    let kept = std::fs::read_to_string(dir.join(".moody/render.toml")).unwrap();
    assert!(kept.contains("format = \"flac\"") && kept.contains("pattern = \"{n} {source}\""), "{kept}");
    drop(rig);

    let mut rig = Rig::open("render-kept-again", vec![dir]);
    rig.app.run_menu("render.panel");
    rig.frame(vec![], NONE);
    let mut back = rig.app.render_ticks();
    back.sort();
    let mut ticks = ticks;
    ticks.sort();
    assert_eq!(back, ticks);
    let s = rig.app.render_settings();
    assert_eq!((s.format, s.pattern.as_str()), (Format::Flac, "{n} {source}"));
    let preview = names(&rig, rig.panel().preview);
    assert!(preview.iter().any(|n| n.starts_with("01 Low end") || n.starts_with("02 Low end")), "{preview:?}");
}

#[test]
fn the_names_change_as_the_pattern_is_typed_and_say_what_is_wrong_with_them() {
    let mut rig = Rig::for_render("render-pattern");
    let (bass, kick) = (rig.id_of("Bass"), rig.id_of("Kick"));
    rig.click(rig.cell(bass, Range::Song), NONE);
    rig.click(rig.cell(kick, Range::Song), NONE);
    rig.click(rig.panel().field(Field::Pattern).unwrap().center(), NONE);
    // While it is typed, the tokens are listed over the names, and the names follow.
    rig.text("{source}");
    let preview = names(&rig, rig.panel().preview);
    assert!(preview[0].starts_with("{project} {source} {range}"), "{preview:?}");
    assert_eq!(&preview[1..], ["Master.wav", "Kick.wav", "Bass.wav"]);
    // A name used twice is numbered and says so; a character no disk takes is a dash.
    rig.key(Key::A, CMD);
    rig.text("Take: {range}");
    let preview = names(&rig, rig.panel().preview);
    assert_eq!(&preview[1..], ["Take- Song.wav", "Take- Song 2.wav  named twice", "Take- Song 3.wav  named twice"]);
    // A token that is not one is said in the record colour, and kept as typed.
    rig.key(Key::A, CMD);
    rig.text("{source} {sorce}");
    let preview = names(&rig, rig.panel().preview);
    assert_eq!(preview[0], "Not a token: {sorce}");
    assert_eq!(preview[1], "Master {sorce}.wav");
    // Nothing is taken until Enter.
    assert_eq!(rig.app.render_settings().pattern, moody_engine::render::DEFAULT_PATTERN);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.render_settings().pattern, "{source} {sorce}");
}

/// The test gain on the first track at `gain`, running.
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

/// What a render that reuses the playing plug-ins says of playback while it runs.
const LENT: &str = "a render is using the playing plug-ins: playback waits until it is done";

#[test]
fn a_render_that_reuses_the_playing_plugins_stops_playback_holds_it_until_done_and_makes_none() {
    let mut rig = Rig::with_plugins("render-reuse", true, None);
    with_gain(&mut rig, 0.5);
    rig.app.run_menu("render.panel");
    rig.frame(vec![], NONE);
    let settings = rig.panel().settings;
    let row = rig.texts_in(settings);
    assert!(["Plug-ins", "Reuse playing", "Own copies"].iter().all(|t| row.contains(&t.to_string())), "{row:?}");
    assert_eq!(rig.app.render_settings().plugins, Instances::Playing, "reused unless asked");
    let instances = rig.clap_instances();
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert!(rig.app.playing());
    rig.app.run_menu("render.master");
    assert!(!rig.app.playing(), "playback stops for it");
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing());
    assert_eq!(rig.app.message(), LENT);
    let deadline = Instant::now() + HUNG;
    while rig.app.rendering() {
        assert!(Instant::now() < deadline, "the render never ended");
        assert_eq!(rig.clap_instances(), instances, "no instance made for it");
        std::thread::sleep(Duration::from_millis(5));
        rig.wait(0.005);
    }
    let result = rig.app.render_results()[0][0].clone();
    assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
    let audio = moody_engine::Audio::load_wav(&result.path).unwrap();
    assert!(audio.channels[0].iter().any(|x| x.abs() > 0.01), "the render has sound");
    // Given back, it plays again.
    rig.wait(0.05);
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing(), "{}", rig.app.message());
    rig.key(Key::Space, NONE);

    // With own copies, playback goes on, and the render has an instance of its own.
    rig.click(rig.panel().button(Control::Plugins(Instances::Own)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().plugins, Instances::Own);
    rig.key(Key::Space, NONE);
    rig.app.run_menu("render.master");
    rig.frame(vec![], NONE);
    assert!(rig.app.playing(), "playback goes on");
    let deadline = Instant::now() + HUNG;
    let mut most = instances;
    while rig.app.rendering() {
        assert!(Instant::now() < deadline, "the render never ended");
        most = most.max(rig.clap_instances());
        std::thread::sleep(Duration::from_millis(5));
        rig.wait(0.005);
    }
    assert_eq!(most, instances + 1, "an instance of its own");
    assert!(rig.app.playing());
    assert_eq!(rig.app.render_results()[1][0].outcome, Outcome::Wrote);
    // The choice is kept with the project's render settings.
    rig.frame(vec![], NONE);
    let kept = std::fs::read_to_string(rig.app.store().unwrap().dir().join(".moody").join("render.toml")).unwrap();
    assert!(kept.contains("plugins = \"own\""), "{kept}");
}

#[test]
fn an_arrangement_is_a_column_of_the_render_panel_and_renders_as_long_as_it_plays() {
    let mut rig = Rig::for_render("render-arrangement");
    let session = rig.app.session_mut();
    session.run("arrangement.new", json!({ "name": "Live" })).unwrap();
    session.run("arrangement.add_entry", json!({ "section": "Verse" })).unwrap();
    session.run("arrangement.move_entry", json!({ "entry": 2, "to": 1 })).unwrap();
    let live = Range::Arrangement(session.project().props.arrangements[0].id);
    rig.frame(vec![], NONE);
    let columns: Vec<String> = rig.panel().columns.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert_eq!(columns, ["Song", "Selection", "Verse", "Chorus", "Live"], "after the sections");

    // Chorus, Verse, Verse: 6 s where the song is 4.
    rig.click(rig.cell(Source::Master, live), NONE);
    rig.click(rig.cell(Source::Master, Range::Song), NONE);
    let preview = names(&rig, rig.panel().preview);
    assert!(preview[1].ends_with(" - Master - Live.wav"), "{preview:?}");
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    let results = rig.app.render_results();
    assert_eq!(results[0][0].outcome, Outcome::Wrote, "{results:?}");
    let frames = hound_free_frames(&results[0][0].path);
    assert!((6 * 48_000..7 * 48_000).contains(&frames), "{frames} frames");
}

/// Clicks the setting `control`, the settings scrolled to it first when it is out of sight.
fn set(rig: &mut Rig, control: Control) {
    for _ in 0..40 {
        if let Some(r) = rig.panel().button(control) {
            return rig.click(r.center(), NONE);
        }
        let at = rig.panel().settings.center();
        let wheel = eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: eframe::egui::vec2(0.0, -40.0),
            modifiers: NONE,
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
        };
        rig.frame(vec![eframe::egui::Event::PointerMoved(at), wheel], NONE);
        rig.wait(0.1);
    }
    panic!("no setting {control:?}");
}

#[test]
fn stems_render_without_their_fx_and_normalized_and_each_file_draws_its_waveform_and_where_it_clipped() {
    use moody_engine::render::Normalize;
    let mut rig = Rig::for_render("render-waves");
    let bass = rig.id_of("Bass");
    rig.click(rig.cell(bass, Range::Song), NONE);
    // Far too loud: the Bass clips, and the master with it.
    on(&mut rig, "Bass", "track.set_gain", json!({ "db": 30.0 }));
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    let results = wrote(&rig, 0);
    assert!(results.iter().all(|r| r.reading.unwrap().integrated > 20.0), "however loud, it is measured: {results:?}");
    let clipped: Vec<usize> = results.iter().map(|r| r.wave.as_ref().unwrap().clips().len()).collect();
    assert!(clipped.iter().all(|c| *c > 0), "{clipped:?}");
    let listed = names(&rig, rig.panel().output);
    assert!(listed.iter().any(|t| t.contains("done in") && t.contains("real time") && t.contains("clips")), "{listed:?}");
    assert!(listed.iter().filter(|t| t.contains(" clip") && t.contains(": 0:")).count() >= 2, "{listed:?}");
    rig.look_at("clipped", rig.panel().output);

    // Stem fx off, each file to a peak of −3 dBTP.
    on(&mut rig, "Bass", "track.set_gain", json!({ "db": 0.0 }));
    set(&mut rig, Control::StemFx(false));
    set(&mut rig, Control::Normalize(Normalize::Peak(Normalize::PEAK)));
    rig.click(rig.panel().field(Field::Target).unwrap().center(), NONE);
    rig.text("-3");
    rig.key(Key::Enter, NONE);
    set(&mut rig, Control::NormalizeEach(true));
    let s = rig.app.render_settings().clone();
    assert_eq!((s.stem_fx, s.normalize, s.normalize_each), (false, Normalize::Peak(-3.0), true));
    assert!(names(&rig, rig.panel().settings).iter().any(|t| t.starts_with("dBTP")));
    rig.look_at("settings", rig.panel().settings);
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    for result in wrote(&rig, 1) {
        let peak = result.reading.unwrap().true_peak;
        assert!((peak + 3.0).abs() < 0.05, "{} at {peak} dBTP", result.name);
        assert!(result.gain.is_some());
        assert!(result.wave.as_ref().unwrap().clips().is_empty());
    }
    let listed = names(&rig, rig.panel().output);
    assert!(listed.iter().any(|t| t.contains("normalized")), "{listed:?}");
    rig.look_at("normalized", rig.panel().output);
}
