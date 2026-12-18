//! MIDI files in the window (I-7, N-6): the Render panel's rows of tracks with MIDI, the
//! `.mid` names beside the audio's, a track that plays to hardware writing its `.mid` alone,
//! the files written; "Export MIDI of the selected tracks…" and "…of the project…"; a
//! `.mid` dropped on a lane.

use crate::render::{bytes, wrote};
use crate::rig::*;
use moody_engine::render::smf::{Part, Song};
use moody_engine::render::{MidiFiles, Range, Source, song as song_of};
use moody_model::{
    Clip, Control, ControlKind, FxKind, FxSlot, Item, MidiIn, MidiOut, Note, Op, PPQ, Parent, PluginFormat, Track, TrackSlot,
};
use moody_ui::Control as Button;
use serde_json::json;

/// Adds a track called `name` that takes MIDI, with an item of `clip` over the first two
/// seconds; one that plays to the Helix, with no instrument, when `hardware`, else one with
/// a synth (not installed here: its audio would render dry, as silence).
pub(crate) fn midi_track(rig: &mut Rig, name: &str, clip: Clip, hardware: bool) -> Source {
    let index = rig.app.session().project().tracks.len();
    let mut track = Track::new(name);
    track.props.midi_in = Some(MidiIn::default());
    if hardware {
        track.props.midi_out = Some(MidiOut { port: "Helix".into(), channel: 0 });
    } else {
        let synth =
            FxKind::Plugin { format: PluginFormat::Clap, id: "com.example.synth".into(), name: "Synth".into(), state: None };
        track.props.fx = vec![FxSlot::new(synth)];
    }
    track.lanes[0].items.push(Item::new_midi(clip, 0.0, 2.0));
    let id = track.id;
    let slot = TrackSlot { parent: Parent::Root, index };
    rig.app.session_mut().edit("Add a track", |t| t.apply(Op::InsertTrack { slot, track })).unwrap();
    rig.frame(vec![], NONE);
    Source::Track(id)
}

pub(crate) fn keys_clip() -> Clip {
    Clip::new(
        vec![Note::new(0, PPQ, 60, 100), Note::new(PPQ, PPQ, 64, 90)],
        vec![Control { at: 0, ch: 0, kind: ControlKind::Program { bank: Some(2) }, value: 5 }],
    )
}

pub(crate) fn pedal_clip() -> Clip {
    Clip::new(vec![], vec![Control { at: 0, ch: 0, kind: ControlKind::Cc(69), value: 2 }])
}

fn preview(rig: &Rig) -> Vec<String> {
    rig.app
        .render_preview()
        .into_iter()
        .map(|n| match n {
            Ok(n) => n.note.map_or(n.name.clone(), |note| format!("{} ({note})", n.name)),
            Err(why) => format!("refused: {why}"),
        })
        .collect()
}

#[test]
fn a_midi_tracks_row_says_so_and_the_names_show_a_mid_beside_the_wav() {
    let mut rig = Rig::for_render("midi-render-names");
    let keys = midi_track(&mut rig, "Keys", keys_clip(), false);
    let pedal = midi_track(&mut rig, "Pedal", pedal_clip(), true);
    rig.click(rig.cell(keys, Range::Song), NONE);
    rig.click(rig.cell(pedal, Range::Song), NONE);
    let panel = rig.panel();
    // The rows of tracks with MIDI say it after their names; the others do not.
    assert_eq!(rig.texts_in(panel.row(keys).unwrap()), ["Keys", "MIDI"]);
    assert_eq!(rig.texts_in(panel.row(pedal).unwrap()), ["Pedal", "MIDI"]);
    assert_eq!(rig.texts_in(panel.row(rig.id_of("Bass")).unwrap()), ["Bass"]);

    // Audio only: the hardware track has none, so it writes its .mid, and says why.
    let name = rig.app.store().unwrap().name();
    assert_eq!(
        preview(&rig),
        [
            format!("{name} - Master - Song.wav"),
            format!("{name} - Keys - Song.wav"),
            format!("{name} - Pedal - Song.mid (plays to hardware: no audio)"),
        ]
    );
    rig.click(rig.panel().button(Button::Midi(MidiFiles::Also)).unwrap().center(), NONE);
    assert_eq!(rig.app.render_settings().midi, MidiFiles::Also);
    let shown = [
        format!("{name} - Master - Song.wav"),
        format!("{name} - Master - Song.mid"),
        format!("{name} - Keys - Song.wav"),
        format!("{name} - Keys - Song.mid"),
        format!("{name} - Pedal - Song.mid (plays to hardware: no audio)"),
    ];
    assert_eq!(preview(&rig), shown);
    // As drawn: each name on its line, the .mid under its .wav; the count on the button.
    let panel = rig.panel();
    let lines: Vec<String> = panel.names.iter().map(|(_, r)| rig.texts_in(*r).join("")).collect();
    assert_eq!(lines.len(), 5, "{lines:?}");
    for (line, name) in lines[..4].iter().zip(&shown) {
        assert_eq!(line, name, "{lines:?}");
    }
    // A name too long beside its note gives way in the middle; the note is whole.
    assert!(lines[4].ends_with(" - Pedal - Song.mid  plays to hardware: no audio"), "{lines:?}");
    assert_eq!(rig.texts_in(panel.render), ["Render 5 files"]);
    rig.look_at("names", panel.output);
    rig.look_at("rows", panel.matrix);

    // A .mid whose name is taken gets the next number, and says so.
    let renders = rig.app.store().unwrap().dir().join("Renders");
    std::fs::create_dir_all(&renders).unwrap();
    std::fs::write(renders.join(format!("{name} - Keys - Song.mid")), b"mine").unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(preview(&rig)[3], format!("{name} - Keys - Song 2.mid (name taken)"));

    // Only: no audio at all.
    rig.click(rig.panel().button(Button::Midi(MidiFiles::Only)).unwrap().center(), NONE);
    assert_eq!(preview(&rig).len(), 3);
    assert!(preview(&rig).iter().all(|n| n.contains(".mid")), "{:?}", preview(&rig));

    // A preset keeps it.
    rig.click(rig.panel().button(Button::Midi(MidiFiles::Also)).unwrap().center(), NONE);
    rig.click(rig.panel().save.center(), NONE);
    rig.text("With MIDI");
    rig.key(eframe::egui::Key::Enter, NONE);
    let file = rig.app.store().unwrap().dir().join("presets/render/With MIDI.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("midi = \"also\""), "{text}");
    rig.click(rig.panel().button(Button::Midi(MidiFiles::No)).unwrap().center(), NONE);
    rig.palette("Load render preset", &["With MIDI"]);
    assert_eq!(rig.app.render_settings().midi, MidiFiles::Also);
}

#[test]
fn rendering_from_the_panel_writes_the_mid_files_with_what_plays() {
    let mut rig = Rig::for_render("midi-render-files");
    midi_track(&mut rig, "Keys", keys_clip(), false);
    let pedal = midi_track(&mut rig, "Pedal", pedal_clip(), true);
    rig.click(rig.cell(pedal, rig.section("Verse")), NONE);
    rig.click(rig.panel().button(Button::Midi(MidiFiles::Also)).unwrap().center(), NONE);
    rig.click(rig.panel().render.center(), NONE);
    rig.rendered();
    let results = wrote(&rig, 0);
    let name = rig.app.store().unwrap().name();
    let names: Vec<&str> = results.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [format!("{name} - Master - Song.wav"), format!("{name} - Master - Song.mid"), format!("{name} - Pedal - Verse.mid")]
    );
    // The jobs list shows the .mid files as written, with no loudness.
    let output = rig.texts_in(rig.panel().output).join("|");
    assert!(output.contains(&format!("{name} - Pedal - Verse.mid")), "{output}");
    rig.look_at("jobs", rig.panel().output);

    let project = rig.app.session().project();
    let tracks: Vec<&Track> = project.tracks.iter().filter(|t| moody_engine::render::has_midi(t)).collect();
    let song = Song::from_bytes(&bytes(&results[1].path)).unwrap();
    assert_eq!(song.title, name);
    assert_eq!(song.tracks.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Keys", "Pedal"]);
    assert_eq!(bytes(&results[1].path), song_of(project, &tracks, &name, 0.0, project.end()).to_bytes());
    assert_eq!(song.tracks[0].clip, keys_clip());
    // The Verse: bar 1, two seconds; the pedal's patch is at its start.
    let verse = Song::from_bytes(&bytes(&results[2].path)).unwrap();
    assert_eq!(verse.tracks, vec![Part { name: "Pedal".into(), clip: pedal_clip() }]);
    assert_eq!(verse.markers, vec![(0, "Verse".to_string())]);
}

#[test]
fn export_midi_of_the_selected_tracks_and_of_the_project_write_mid_files_only() {
    let mut rig = Rig::for_render("midi-export");
    let Source::Track(keys) = midi_track(&mut rig, "Keys", keys_clip(), false) else { unreachable!() };
    let Source::Track(pedal) = midi_track(&mut rig, "Pedal", pedal_clip(), true) else { unreachable!() };
    let renders = rig.app.store().unwrap().dir().join("Renders");
    let name = rig.app.store().unwrap().name();

    // Nothing with MIDI selected: said, nothing written.
    let Source::Track(bass) = rig.id_of("Bass") else { unreachable!() };
    rig.app.session_mut().view_mut().selection.tracks = [bass].into();
    rig.palette("Export MIDI of the selected tracks", &[]);
    assert_eq!(rig.app.message(), "select the tracks with MIDI to export");
    assert!(rig.app.render_results().is_empty());

    // Each selected track with MIDI, a file of its own, into the render folder (there is no
    // chooser in a test).
    rig.app.session_mut().view_mut().selection.tracks = [keys, pedal, bass].into();
    rig.palette("Export MIDI of the selected tracks", &[]);
    rig.rendered();
    let files = wrote(&rig, 0);
    let names: Vec<&str> = files.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, [format!("{name} - Keys - Song.mid"), format!("{name} - Pedal - Song.mid")]);
    assert!(files.iter().all(|f| f.path.parent() == Some(renders.as_path())));
    assert_eq!(Song::from_bytes(&bytes(&files[0].path)).unwrap().tracks[0].clip, keys_clip());
    assert_eq!(rig.app.render_settings().midi, MidiFiles::No, "the panel's settings are its own");

    // The project: one file of every track with MIDI, into the folder asked for.
    let out = scratch("midi-export-out");
    rig.app.run_menu_with("render.midi_project", json!({ "folder": out.to_string_lossy() }));
    rig.rendered();
    let files = wrote(&rig, 1);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, out.join(format!("{name} - Master - Song.mid")));
    let song = Song::from_bytes(&bytes(&files[0].path)).unwrap();
    assert_eq!(song.tracks.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Keys", "Pedal"]);
}

#[test]
fn a_dropped_mid_becomes_a_midi_item_per_track_at_its_place_in_one_undo_step() {
    let mut rig = Rig::for_render("midi-drop");
    midi_track(&mut rig, "Keys", Clip::default(), true);
    rig.key(eframe::egui::Key::Num3, CMD);
    let file = scratch("midi-drop-file").join("Groove.mid");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let song = Song {
        title: "Groove".into(),
        tempo: vec![(0, 90.0)],
        tracks: vec![
            Part {
                name: "Lead".into(),
                clip: Clip::new(vec![Note::new(0, 960, 72, 100), Note::new(1920, 960, 74, 100)], vec![]),
            },
            Part { name: "".into(), clip: Clip::new(vec![Note::new(960, 480, 36, 120)], vec![]) },
        ],
        len: 3840,
        ..Song::default()
    };
    std::fs::write(&file, song.to_bytes()).unwrap();
    let before = rig.tracks().len();
    let row = rig.tracks().iter().position(|t| t.props.name == "Keys").unwrap();
    // Dropped on the Keys lane at 1 s (beat 2): the first part there, the other on a new track.
    let at = rig.at(1.0, row, 0.5);
    rig.drop_file(&file, at);
    let tracks = rig.tracks();
    assert_eq!(tracks.len(), before + 1, "{:?}", rig.track_names());
    let keys = rig.items(row);
    // It landed over the end of the item that was there (R-5), which is cut and muted there.
    let us = |t: f64| (t * 1e6).round() / 1e6;
    let lanes: Vec<Vec<(f64, bool)>> =
        rig.tracks()[row].lanes.iter().map(|l| l.items.iter().map(|i| (us(i.start), !i.mute)).collect()).collect();
    assert_eq!(lanes, [vec![(0.0, true), (us(keys[2].start), false)], vec![(us(keys[2].start), true)]]);
    let dropped = keys.iter().find(|i| i.start > 0.5 && !i.mute).expect("an item where it was dropped");
    assert!((dropped.start - 1.0).abs() < 0.02, "{}", dropped.start);
    let midi = dropped.midi().unwrap();
    assert_eq!(midi.clip.notes, song.tracks[0].clip.notes);
    // To the file's end: four beats at the song's 120 bpm, not the file's 90.
    assert!((dropped.len - 2.0).abs() < 1e-6, "{}", dropped.len);
    let new = &rig.tracks()[row + 1];
    assert_eq!(new.props.name, "Groove 2");
    assert!(new.takes_midi());
    assert_eq!(new.lanes[0].items[0].midi().unwrap().clip.notes, song.tracks[1].clip.notes);
    // Off a bar line, its own tempo is not asked about: it could not be used there.
    assert_eq!(
        rig.app.message(),
        "imported “Groove.mid”: 2 MIDI items; its tempo and signatures are left out: it is not imported onto a bar line"
    );
    assert!(rig.app.palette().is_none());
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.tracks().len(), before);
    assert_eq!(rig.items(row).len(), 1);

    // What is not a MIDI file says so.
    let bad = file.with_file_name("Bad.mid");
    std::fs::write(&bad, b"not a midi file").unwrap();
    rig.drop_file(&bad, at);
    assert!(rig.app.message().starts_with("“Bad.mid” cannot be read: not a MIDI file"), "{}", rig.app.message());
}
