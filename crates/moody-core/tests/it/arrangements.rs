//! Arrangements (O-3, O-8): making and changing them, what becomes of them when sections
//! change, and applying one to the timeline.

use moody_core::{Error, Session};
use moody_model::*;
use serde_json::{Value, json};

/// 120 bpm in 4/4, a bar 2 s: Intro 0–4, Verse 4–12, Chorus 12–20, Outro 20–24. On Gtr an
/// item a section, each from its own place in the file, and "long" 10–14 across the edge
/// of Verse and Chorus; on Keys a gain curve that slopes from 2 to 22 s.
struct Song {
    s: Session,
    gtr: TrackId,
    keys: TrackId,
}

fn song() -> Song {
    let mut s = Session::new(Project::new());
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 48_000 * 600 };
    let (mut gtr, mut keys) = (Track::new("Gtr"), Track::new("Keys"));
    let mut lane = AutoLane::mix(AutoTarget::Gain, "Gain");
    lane.points = vec![AutoPoint::new(2.0, 0.0), AutoPoint::new(22.0, -20.0)];
    keys.automation.lanes.push(lane);
    let (g, k) = (gtr.id, keys.id);
    for (start, len) in [(0.0, 4.0), (4.0, 6.0), (14.0, 6.0), (20.0, 4.0)] {
        gtr.lanes[0].items.push(Item::new(source.id, start, len, 100.0 + start));
    }
    keys.lanes[0].items.push(Item::new(source.id, 10.0, 4.0, 200.0));
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source.clone()))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track: gtr })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track: keys })?;
        let mut props = t.project().props.clone();
        props.sections = vec![
            Section::new("Intro", 0.0, 4.0),
            Section::new("Verse", 4.0, 8.0),
            Section::new("Chorus", 12.0, 8.0),
            Section::new("Outro", 20.0, 4.0),
            Section::new("Mark", 6.0, 0.0),
        ];
        t.apply(Op::SetProject { props })
    })
    .unwrap();
    Song { s, gtr: g, keys: k }
}

impl Song {
    fn run(&mut self, id: &str, args: Value) {
        self.s.run(id, args).unwrap_or_else(|e| panic!("{id}: {e}"));
    }

    fn refused(&mut self, id: &str, args: Value) -> String {
        match self.s.run(id, args) {
            Err(Error::Refused(why)) => why,
            other => panic!("{id} was not refused: {other:?}"),
        }
    }

    fn arrangements(&self) -> Vec<Arrangement> {
        self.s.project().props.arrangements.clone()
    }

    /// The names of the sections an arrangement plays, in order.
    fn order(&self, name: &str) -> Vec<String> {
        let project = self.s.project();
        let a = project.props.arrangements.iter().find(|a| a.name == name).unwrap_or_else(|| panic!("no arrangement {name}"));
        a.played(&project.props.sections).iter().map(|s| s.name.clone()).collect()
    }

    fn chosen(&self) -> Option<String> {
        let id = self.s.view().arrangement?;
        self.arrangements().into_iter().find(|a| a.id == id).map(|a| a.name)
    }

    fn regions(&self) -> Vec<(String, f64, f64)> {
        let sections = &self.s.project().props.sections;
        sections.iter().filter(|s| !s.is_marker()).map(|s| (s.name.clone(), s.start, s.len)).collect()
    }

    /// The items of a track's first lane: start, length and where in the file.
    fn items(&self, track: TrackId) -> Vec<(f64, f64, f64)> {
        let lane = &self.s.project().track(track).unwrap().lanes[0];
        lane.items.iter().map(|i| (i.start, i.len, i.offset().unwrap())).collect()
    }

    /// Verse, Chorus, Chorus, Intro as "Live", chosen.
    fn live(&mut self) {
        self.run("arrangement.new", json!({ "name": "Live" }));
        self.run("arrangement.remove_entry", json!({ "entry": 4 }));
        self.run("arrangement.move_entry", json!({ "entry": 1, "to": 3 }));
        self.run("arrangement.add_entry", json!({ "section": "Chorus", "at": 2 }));
    }
}

#[test]
fn a_new_arrangement_is_the_sections_as_they_lie_and_is_chosen() {
    let mut song = song();
    assert!(!song.s.enabled("arrangement.choose"), "there is none yet");
    song.run("arrangement.new", Value::Null);
    assert_eq!(song.s.undo_title(), Some("New arrangement of the sections as they lie"));
    assert_eq!(song.order("Arrangement 1"), ["Intro", "Verse", "Chorus", "Outro"], "the regions, not the marker");
    assert_eq!(song.chosen().as_deref(), Some("Arrangement 1"));
    song.run("arrangement.new", Value::Null);
    song.run("arrangement.new", json!({ "name": "Short" }));
    let names: Vec<String> = song.arrangements().into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["Arrangement 1", "Arrangement 2", "Short"]);
    assert!(song.s.run("arrangement.new", json!({ "name": "short" })).is_err(), "a name is used once");

    // A region inside another is not an entry of its own: the outer one plays it.
    song.run("section.add", json!({ "name": "Solo", "at_bar": 4, "bars": 1 }));
    song.run("arrangement.new", json!({ "name": "Nested" }));
    assert_eq!(song.order("Nested"), ["Intro", "Verse", "Chorus", "Outro"]);
}

#[test]
fn entries_are_added_taken_out_and_moved_and_a_section_plays_as_often_as_wanted() {
    let mut song = song();
    song.live();
    assert_eq!(song.order("Live"), ["Verse", "Chorus", "Chorus", "Intro"]);
    song.run("arrangement.add_entry", json!({ "section": "outro" }));
    assert_eq!(song.order("Live").last().map(String::as_str), Some("Outro"), "with no place it goes after the last");
    // With no section named it is the one under the cursor.
    song.run("cursor.set", json!({ "seconds": 5.0 }));
    song.run("arrangement.add_entry", json!({ "at": 1 }));
    assert_eq!(song.order("Live"), ["Verse", "Verse", "Chorus", "Chorus", "Intro", "Outro"]);
    song.s.undo();
    song.s.undo();
    assert_eq!(song.order("Live"), ["Verse", "Chorus", "Chorus", "Intro"]);

    assert_eq!(song.refused("arrangement.remove_entry", json!({ "entry": 5 })), "“Live” has 4 entries");
    assert_eq!(song.refused("arrangement.add_entry", json!({ "section": "Mark" })), "there is no section \"Mark\"");
    assert_eq!(song.refused("arrangement.add_entry", json!({ "section": "Bridge" })), "there is no section \"Bridge\"");
    song.run("cursor.set", json!({ "seconds": 30.0 }));
    assert_eq!(song.refused("arrangement.add_entry", Value::Null), "there is no section under the cursor");
}

#[test]
fn an_entry_plays_as_many_times_as_it_says() {
    let mut song = song();
    song.live();
    song.run("arrangement.remove_entry", json!({ "entry": 3 }));
    song.run("arrangement.set_repeats", json!({ "entry": 2, "times": 2 }));
    assert_eq!(song.s.undo_title(), Some("Set how many times an entry plays"));
    assert_eq!(song.arrangements()[0].entries.len(), 3, "three entries");
    assert_eq!(song.order("Live"), ["Verse", "Chorus", "Chorus", "Intro"], "four sections played");
    song.run("arrangement.add_entry", json!({ "section": "Outro", "times": 3 }));
    assert_eq!(song.order("Live")[4..], ["Outro", "Outro", "Outro"]);
    for times in [0.0, 1.5, 100.0] {
        let why = song.refused("arrangement.set_repeats", json!({ "entry": 1, "times": times }));
        assert_eq!(why, "an entry plays from 1 to 99 times");
    }
    // Applied, it is the song with the Chorus twice, as two entries would make it.
    song.run("arrangement.remove_entry", json!({ "entry": 4 }));
    song.run("arrangement.apply", Value::Null);
    let expect = [("Verse", 0.0, 8.0), ("Chorus", 8.0, 8.0), ("Chorus", 16.0, 8.0), ("Intro", 24.0, 4.0)];
    assert_eq!(song.regions(), expect.map(|(n, a, l)| (n.to_string(), a, l)));
    assert!(song.arrangements()[0].entries.iter().all(|e| e.times == 1), "each section as it lies now, once");
}

#[test]
fn arrangements_are_duplicated_renamed_chosen_and_deleted() {
    let mut song = song();
    song.live();
    song.run("arrangement.duplicate", Value::Null);
    assert_eq!(song.chosen().as_deref(), Some("Live 2"));
    assert_eq!(song.order("Live 2"), song.order("Live"));
    song.run("arrangement.rename", json!({ "name": "Record" }));
    song.run("arrangement.choose", json!({ "arrangement": "live" }));
    assert_eq!(song.chosen().as_deref(), Some("Live"));
    song.run("arrangement.choose", json!({ "arrangement": "2" }));
    assert_eq!(song.chosen().as_deref(), Some("Record"));
    song.run("arrangement.choose", Value::Null);
    assert_eq!(song.chosen(), None, "the timeline as it lies");
    assert_eq!(song.refused("arrangement.delete", Value::Null), "no arrangement is chosen");

    // Choosing is no undo step; deleting the one chosen leaves the timeline, and undo of
    // the making of one that is chosen does too.
    let title = song.s.undo_title().map(String::from);
    song.run("arrangement.choose", json!({ "arrangement": "Record" }));
    assert_eq!(song.s.undo_title().map(String::from), title);
    song.run("arrangement.delete", Value::Null);
    assert_eq!((song.chosen(), song.arrangements().len()), (None, 1));
    song.s.undo();
    song.run("arrangement.choose", json!({ "arrangement": "Record" }));
    song.s.undo();
    song.s.undo();
    song.s.undo();
    assert_eq!((song.chosen(), song.arrangements().len()), (None, 1), "“Record” was never made");
}

#[test]
fn renaming_or_moving_a_section_changes_no_arrangement_and_deleting_one_takes_its_entries_out() {
    let mut song = song();
    song.live();
    let before = song.arrangements();
    song.run("cursor.set", json!({ "seconds": 13.0 }));
    song.run("section.rename", json!({ "name": "Refrain" }));
    song.run("section.move_earlier", Value::Null);
    assert_eq!(song.arrangements(), before, "the entries are ids");
    assert_eq!(song.order("Live"), ["Verse", "Refrain", "Refrain", "Intro"]);
    assert_eq!(song.regions()[1], ("Refrain".into(), 4.0, 8.0), "it did move, with its time");

    // Deleted, with its time or without: its entries go in the same undo step.
    song.run("cursor.set", json!({ "seconds": 5.0 }));
    song.run("section.delete_time", Value::Null);
    assert_eq!(song.order("Live"), ["Verse", "Intro"]);
    song.s.undo();
    assert_eq!(song.order("Live"), ["Verse", "Refrain", "Refrain", "Intro"]);
    song.run("cursor.set", json!({ "seconds": 1.0 }));
    song.run("section.remove", Value::Null);
    assert_eq!(song.order("Live"), ["Verse", "Refrain", "Refrain"]);
    assert_eq!(song.arrangements()[0].entries.len(), 3, "not only passed over: taken out");
}

#[test]
fn arrangements_are_saved_with_the_project() {
    let mut song = song();
    song.live();
    let text = song.s.project().to_json();
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back.props.arrangements, song.arrangements());
    // A project without any says nothing of them.
    assert!(!Project::new().to_json().contains("arrangements"));
}

#[test]
fn applying_an_arrangement_rebuilds_the_timeline_in_its_order_as_one_undo_step() {
    let mut song = song();
    song.live();
    let before = song.s.project().clone();
    song.run("cursor.set", json!({ "seconds": 13.0 }));
    song.run("arrangement.apply", Value::Null);
    assert_eq!(song.s.undo_title(), Some("Apply arrangement to the timeline"));

    // Verse 0–8, Chorus 8–16, Chorus 16–24, Intro 24–28; the Outro is left out.
    let regions = song.regions();
    let expect = [("Verse", 0.0, 8.0), ("Chorus", 8.0, 8.0), ("Chorus", 16.0, 8.0), ("Intro", 24.0, 4.0)];
    assert_eq!(regions, expect.map(|(n, a, l)| (n.to_string(), a, l)));
    // Verse and Chorus follow each other on the timeline, so nothing is cut between them:
    // the item across their edge is whole. Each item plays its own place in the file.
    assert_eq!(song.items(song.gtr), [(0.0, 6.0, 104.0), (10.0, 6.0, 114.0), (18.0, 6.0, 114.0), (24.0, 4.0, 100.0)]);
    assert_eq!(song.items(song.keys), [(6.0, 4.0, 200.0), (16.0, 2.0, 202.0)], "whole, then the half in the Chorus again");
    assert_eq!(song.s.project().end(), 28.0, "nothing is left after the last entry");
    let marks: Vec<f64> = song.s.project().props.sections.iter().filter(|s| s.is_marker()).map(|s| s.start).collect();
    assert_eq!(marks, [2.0], "the marker in the Verse came with it");

    // The first of each section keeps its id; the arrangement is the timeline as it lies
    // now, which is what plays.
    let ids = |p: &Project, name: &str| -> Vec<SectionId> {
        p.props.sections.iter().filter(|s| s.name == name).map(|s| s.id).collect()
    };
    let now = song.s.project().clone();
    assert_eq!(ids(&now, "Verse"), ids(&before, "Verse"));
    assert_eq!(ids(&now, "Chorus")[0], ids(&before, "Chorus")[0]);
    assert_ne!(ids(&now, "Chorus")[1], ids(&before, "Chorus")[0]);
    let live = &now.props.arrangements[0];
    let all: Vec<SectionId> = now.props.sections.iter().filter(|s| !s.is_marker()).map(|s| s.id).collect();
    assert_eq!(live.entries, all.iter().copied().map(Entry::once).collect::<Vec<_>>());
    assert_eq!(live.legs(&now.props.sections).len(), 1, "no jump is left in it");
    assert_eq!(song.chosen(), None);
    // The playhead was 1 s into the Chorus and still is.
    assert_eq!(song.s.view().cursor, 9.0);

    // What could not be kept whole is said.
    let note = song.s.view().note.clone().unwrap();
    assert!(note.contains("1 item lay across the edge of a section and was split there"), "{note}");
    assert!(note.contains("1 automation curve was cut"), "{note}");

    song.s.undo();
    assert_eq!(*song.s.project(), before);
    song.s.redo();
    assert_eq!(*song.s.project(), now);
}

#[test]
fn the_other_arrangements_stay_usable_after_one_is_applied() {
    let mut song = song();
    song.run("arrangement.new", json!({ "name": "Whole" }));
    song.live();
    song.run("arrangement.apply", json!({ "arrangement": "Live" }));
    // The Outro is gone from the song, so from "Whole" too; the rest it still names.
    assert_eq!(song.order("Whole"), ["Intro", "Verse", "Chorus"]);
    // And it can be applied in its turn: the song as it was, less the Outro.
    song.run("arrangement.apply", json!({ "arrangement": "Whole" }));
    let expect = [("Intro", 0.0, 4.0), ("Verse", 4.0, 8.0), ("Chorus", 12.0, 8.0)];
    assert_eq!(song.regions(), expect.map(|(n, a, l)| (n.to_string(), a, l)));
    assert_eq!(song.items(song.gtr), [(0.0, 4.0, 100.0), (4.0, 6.0, 104.0), (14.0, 6.0, 114.0)]);
    assert_eq!(song.items(song.keys), [(10.0, 4.0, 200.0)]);
}

#[test]
fn applying_the_sections_as_they_lie_changes_nothing_but_what_no_entry_names() {
    let mut song = song();
    let before = song.s.project().clone();
    song.run("arrangement.new", Value::Null);
    song.run("arrangement.apply", Value::Null);
    let now = song.s.project().clone();
    assert_eq!(now.tracks, before.tracks);
    assert_eq!(now.props.sections, before.props.sections);
    assert_eq!(now.props.tempo, before.props.tempo);
    assert_eq!(song.s.view().note, None, "nothing was cut");
}

#[test]
fn tempo_signatures_and_keys_come_with_their_sections() {
    let mut song = song();
    song.s
        .edit("Set up", |t| {
            let mut props = t.project().props.clone();
            // The Chorus (bars 7 to 10) is faster and in another key.
            props.tempo.set_point(TempoPoint::new(24.0, 240.0, false)).unwrap();
            props.keys =
                vec![KeyChange { bar: 0, key: Key::new(0, Scale::Major) }, KeyChange { bar: 6, key: Key::new(7, Scale::Major) }];
            let ends = props.tempo.secs_at(24.0);
            props.sections.retain(|s| s.name != "Outro" && s.name != "Chorus");
            props.sections.push(Section::new("Chorus", ends, 4.0));
            t.apply(Op::SetProject { props })
        })
        .unwrap();
    song.run("arrangement.new", json!({ "name": "Flip" }));
    song.run("arrangement.move_entry", json!({ "entry": 3, "to": 1 }));
    assert_eq!(song.order("Flip"), ["Chorus", "Intro", "Verse"]);
    song.run("arrangement.apply", Value::Null);
    let props = &song.s.project().props;
    assert_eq!(song.regions()[0], ("Chorus".into(), 0.0, 4.0));
    assert_eq!((props.tempo.bpm_at(0.0), props.tempo.bpm_at(16.0)), (240.0, 120.0), "the Chorus is 4 bars of 4 at 240");
    let keys: Vec<(u32, u8)> = props.keys.iter().map(|k| (k.bar, k.key.root)).collect();
    assert_eq!(keys, [(0, 7), (4, 0)], "G for the Chorus, then C");
}

#[test]
fn an_arrangement_with_nothing_to_play_or_a_frozen_track_is_not_applied() {
    let mut song = song();
    song.run("arrangement.new", json!({ "name": "Empty" }));
    for _ in 0..4 {
        song.run("arrangement.remove_entry", json!({ "entry": 1 }));
    }
    assert_eq!(song.refused("arrangement.apply", Value::Null), "“Empty” has no entries: there would be no song left");

    // A frozen track cannot change, so nothing does.
    song.live();
    let gtr = song.gtr;
    song.s
        .edit("Freeze", |t| {
            let mut props = t.project().track(gtr).unwrap().props.clone();
            props.freeze = Some(Freeze::new(SourceId::new(), "k"));
            t.apply(Op::SetTrack { id: gtr, props })
        })
        .unwrap();
    let before = song.s.project().clone();
    assert_eq!(song.refused("arrangement.apply", Value::Null), "“Gtr” is frozen: unfreeze it to change the time of the song");
    assert_eq!(*song.s.project(), before);
}
