//! Range operations (D-5) and moving sections with their time (D-6): what each kind of thing
//! does at, before, after and across the edges of the range, undo, round trips, frozen
//! tracks, the clipboard, and bars that are not whole.

use moody_core::{Error, Recorded, Session, add_recordings};
use moody_model::*;
use serde_json::{Value, json};

/// 120 bpm in 4/4: a bar is 2 s, and the range 4 to 8 s is bars 3 and 4.
const A: f64 = 4.0;
const B: f64 = 8.0;

struct Song {
    s: Session,
    gtr: TrackId,
    keys: TrackId,
    source: SourceId,
    /// On Gtr, by name: A 0–4 (ends on the range), B 3–5 (across its start), C 5–7 (inside),
    /// D 7–10 (across its end), E 8–12 (starts on its end).
    items: Vec<(&'static str, ItemId)>,
    /// On Keys: 2–10, over the whole range, with fades and a level.
    over: ItemId,
}

fn song() -> Song {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 48_000 * 60 };
    let (gtr, mut keys) = (Track::new("Gtr"), Track::new("Keys"));
    let mut lane = AutoLane::mix(AutoTarget::Gain, "Gain");
    lane.points = vec![AutoPoint::new(1.0, -10.0), AutoPoint::new(6.0, 0.0), AutoPoint::new(12.0, -20.0)];
    keys.automation.lanes.push(lane);
    let (g, k, gl, kl) = (gtr.id, keys.id, gtr.lanes[0].id, keys.lanes[0].id);
    let spans = [("A", 0.0, 4.0), ("B", 3.0, 5.0), ("C", 5.0, 7.0), ("D", 7.0, 10.0), ("E", 8.0, 12.0)];
    let items: Vec<(&str, Item)> = spans.iter().map(|(n, a, b)| (*n, Item::new(source.id, *a, b - a, *a + 1.0))).collect();
    let mut over = Item::new(source.id, 2.0, 8.0, 0.0);
    over.gain_db = -3.0;
    over.fade_in = Fade { len: 0.5, shape: FadeShape::Linear, bend: 0.0 };
    over.fade_out = Fade { len: 0.5, shape: FadeShape::Linear, bend: 0.0 };
    let over_id = over.id;
    let ids = items.iter().map(|(n, i)| (*n, i.id)).collect();
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source.clone()))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: gtr })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: keys })?;
        for (_, item) in items {
            t.apply(Op::InsertItem { lane: gl, item })?;
        }
        t.apply(Op::InsertItem { lane: kl, item: over })?;
        let mut props = t.project().props.clone();
        let mut master = AutoLane::mix(AutoTarget::Gain, "Master");
        master.points = vec![AutoPoint::new(0.0, 0.0), AutoPoint::new(10.0, -6.0)];
        props.master.automation.lanes.push(master);
        props.tempo.set_point(TempoPoint::new(32.0, 100.0, false)).unwrap();
        props.tempo.set_signature(Signature { bar: 10, beats_per_bar: 3, beat_unit: 4 }).unwrap();
        props.sections = vec![
            Section::new("Intro", 0.0, 4.0),
            Section::new("Verse", 4.0, 4.0),
            Section::new("Chorus", 8.0, 8.0),
            Section::new("M1", 4.0, 0.0),
            Section::new("M2", 6.0, 0.0),
            Section::new("M3", 8.0, 0.0),
        ];
        t.apply(Op::SetProject { props })
    })
    .unwrap();
    s.run("range.set", json!({ "start": A, "end": B })).unwrap();
    Song { s, gtr: g, keys: k, source: source.id, items: ids, over: over_id }
}

impl Song {
    fn id(&self, name: &str) -> ItemId {
        self.items.iter().find(|(n, _)| *n == name).unwrap().1
    }

    fn item(&self, id: ItemId) -> Option<Item> {
        self.s.project().item(id).map(|r| r.item.clone())
    }

    fn lane(&self, track: TrackId) -> Vec<Item> {
        self.s.project().track(track).unwrap().lanes[0].items.clone()
    }

    fn props(&self) -> ProjectProps {
        self.s.project().props.clone()
    }

    fn sections(&self) -> Vec<(String, f64, f64)> {
        self.props().sections.iter().map(|s| (s.name.clone(), s.start, s.len)).collect()
    }

    fn section(&self, name: &str) -> SectionId {
        self.props().sections.iter().find(|s| s.name == name).unwrap().id
    }

    fn keys_lane(&self) -> AutoLane {
        self.s.project().track(self.keys).unwrap().automation.lanes[0].clone()
    }
}

/// What a lane plays at `t`: the source and the time in it, and the item's level.
fn heard(items: &[Item], t: f64) -> Vec<(SourceId, i64, i64)> {
    let mut out: Vec<_> = items
        .iter()
        .filter(|i| i.start <= t && t < i.end())
        .map(|i| (i.source().unwrap(), ((i.offset().unwrap() + t - i.start) * 1e6).round() as i64, (i.gain_db * 1e6) as i64))
        .collect();
    out.sort();
    out
}

/// Times from 0 to `until`, every 0.05 s, leaving out those within 0.06 s of `skip`.
fn times(until: f64, skip: &[f64]) -> impl Iterator<Item = f64> + '_ {
    (0..(until * 20.0) as usize).map(|n| n as f64 * 0.05 + 0.013).filter(move |t| skip.iter().all(|s| (t - s).abs() > 0.06))
}

#[test]
fn deleting_time_closes_the_gap_on_every_track_and_in_the_song() {
    let mut song = song();
    let before = song.s.project().clone();
    let (gtr_before, keys_lane_before) = (song.lane(song.gtr), song.keys_lane());
    song.s.run("cursor.set", json!({ "seconds": 9.0 })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    assert_eq!(song.s.undo_title(), Some("Delete time"));

    // Item by item: on the edge stays, across is cut, inside goes, after moves.
    let span = |id| song.item(id).map(|i| (i.start, i.len, i.offset().unwrap()));
    assert_eq!(span(song.id("A")), Some((0.0, 4.0, 1.0)), "ends on the range: as it was");
    assert_eq!(span(song.id("B")), Some((3.0, 1.0, 4.0)), "across the start: cut there");
    assert_eq!(span(song.id("C")), None, "inside: gone");
    assert_eq!(span(song.id("D")), Some((4.0, 2.0, 9.0)), "across the end: what is after it moves up");
    assert_eq!(span(song.id("E")), Some((4.0, 4.0, 9.0)), "starts on the end: moved");
    // The item over the whole range is two now, cut where the time went, with no fade there.
    let keys = song.lane(song.keys);
    let shape: Vec<_> = keys.iter().map(|i| (i.start, i.len, i.offset().unwrap(), i.fade_in.len, i.fade_out.len)).collect();
    assert_eq!(shape, [(2.0, 2.0, 0.0, 0.5, 0.0), (4.0, 2.0, 6.0, 0.0, 0.5)]);
    assert_eq!(keys[0].id, song.over, "the piece before keeps the id");
    assert!(keys.iter().all(|i| i.gain_db == -3.0));

    // Everything outside the range is heard as it was, before it and moved up after it.
    let gtr = song.lane(song.gtr);
    for t in times(12.0, &[A]) {
        let was = if t < A { t } else { t + (B - A) };
        assert_eq!(heard(&gtr, t), heard(&gtr_before, was), "Gtr at {t}");
    }
    // The automation too: the values on both sides of the cut are kept by points there.
    let lane = song.keys_lane();
    for t in times(12.0, &[A]) {
        let was = if t < A { t } else { t + (B - A) };
        let (now, then) = (lane.value_at(t).unwrap(), keys_lane_before.value_at(was).unwrap());
        assert!((now - then).abs() < 1e-9, "Keys gain at {t}: {now} against {then}");
    }
    let (master, master_before) = (&song.props().master.automation.lanes[0], &before.props.master.automation.lanes[0]);
    for t in times(12.0, &[A]) {
        let was = if t < A { t } else { t + (B - A) };
        assert!((master.value_at(t).unwrap() - master_before.value_at(was).unwrap()).abs() < 1e-9, "master at {t}");
    }

    // Sections: the verse was the range; the chorus moves up; markers in it go.
    let mut sections = song.sections();
    sections.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        sections,
        [("Chorus".into(), 4.0, 8.0), ("Intro".into(), 0.0, 4.0), ("M3".into(), 4.0, 0.0)],
        "M1 at the start of the range was in it, M3 at its end moves to the join"
    );
    // The tempo change at bar 9 and the signature at bar 11 are two bars earlier.
    let tempo = song.props().tempo;
    assert_eq!(tempo.points()[1], TempoPoint::new(24.0, 100.0, false));
    assert_eq!(tempo.signatures()[1].bar, 8);
    assert_eq!(song.s.view().cursor, 5.0, "the playhead stays over what it was over");
    assert_eq!(song.s.view().range, None);

    song.s.undo();
    assert_eq!(*song.s.project(), before, "undo puts back everything, bit for bit");
}

#[test]
fn insert_silence_opens_a_gap_as_long_as_the_range_and_delete_takes_it_out_again() {
    let mut song = song();
    let before = song.s.project().clone();
    let gtr_before = song.lane(song.gtr);
    song.s.run("range.insert_silence", Value::Null).unwrap();
    let gtr = song.lane(song.gtr);
    for t in times(16.0, &[A, B]) {
        let was = match t {
            t if t < A => Some(t),
            t if t >= B => Some(t - (B - A)),
            _ => None,
        };
        assert_eq!(heard(&gtr, t), was.map_or_else(Vec::new, |was| heard(&gtr_before, was)), "at {t}");
    }
    let verse = song.sections().into_iter().find(|s| s.0 == "Verse");
    assert_eq!(verse, Some(("Verse".into(), 8.0, 4.0)), "the verse begins where the gap does, so it moves");
    assert_eq!(song.props().tempo.points()[1].beat, 40.0);
    assert_eq!(song.s.view().range, Some((A, B)), "the range is the silence now");

    // And deleting it gives back the song: the same tempo map and sections, and the same sound.
    song.s.run("range.delete_time", Value::Null).unwrap();
    assert_eq!(song.props().tempo, before.props.tempo);
    assert_eq!(song.props().sections, before.props.sections);
    let gtr = song.lane(song.gtr);
    for t in times(12.0, &[A]) {
        assert_eq!(heard(&gtr, t), heard(&gtr_before, t), "at {t}");
    }
}

#[test]
fn cut_then_paste_at_the_same_place_gives_back_the_song() {
    let mut song = song();
    let before = song.s.project().clone();
    let (gtr_before, keys_before) = (song.lane(song.gtr), song.lane(song.keys));
    let keys_lane_before = song.keys_lane();
    song.s.run("range.cut", Value::Null).unwrap();
    assert_eq!(song.s.undo_title(), Some("Cut time"));
    assert!(song.s.clipboard().is_some_and(|c| c.len == B - A));
    song.s.run("cursor.set", json!({ "seconds": A })).unwrap();
    song.s.run("range.paste", Value::Null).unwrap();
    assert_eq!(song.s.undo_title(), Some("Paste time"));
    assert_eq!(song.s.view().range, Some((A, B)), "the range is what was pasted");

    let props = song.props();
    assert_eq!(props.tempo, before.props.tempo);
    assert_eq!(props.sections, before.props.sections, "the verse and its marker come back with their ids");
    let (gtr, keys) = (song.lane(song.gtr), song.lane(song.keys));
    for t in times(16.0, &[A, B]) {
        assert_eq!(heard(&gtr, t), heard(&gtr_before, t), "Gtr at {t}");
        assert_eq!(heard(&keys, t), heard(&keys_before, t), "Keys at {t}");
    }
    assert_eq!(song.item(song.id("C")).map(|i| i.start), Some(5.0), "an item wholly cut comes back as itself");
    let lane = song.keys_lane();
    for t in times(16.0, &[A, B]) {
        assert!((lane.value_at(t).unwrap() - keys_lane_before.value_at(t).unwrap()).abs() < 1e-9, "Keys gain at {t}");
    }
}

#[test]
fn copy_changes_nothing_and_paste_inserts_at_the_playhead() {
    let mut song = song();
    let before = song.s.project().clone();
    song.s.run("range.copy", Value::Null).unwrap();
    assert_eq!(*song.s.project(), before);
    assert_eq!(song.s.undo_title(), Some("Set up"), "copying is no step to undo");
    // Pasted at 0: the copy of bars 3 and 4 comes first, and the whole song moves on.
    song.s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    song.s.run("range.paste", Value::Null).unwrap();
    let names: Vec<String> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| s.0).collect();
    assert_eq!(names, ["Verse", "Intro", "Verse", "Chorus"]);
    let verses: Vec<SectionId> = song.props().sections.iter().filter(|s| s.name == "Verse").map(|s| s.id).collect();
    assert_ne!(verses[0], verses[1], "the copy has an id of its own");
    assert_eq!(song.item(song.id("E")).map(|i| i.start), Some(12.0));
    assert_eq!(song.s.view().cursor, 0.0);
}

#[test]
fn duplicate_repeats_the_range_after_itself_and_moves_the_range_onto_the_copy() {
    let mut song = song();
    let gtr_before = song.lane(song.gtr);
    song.s.run("range.duplicate", Value::Null).unwrap();
    assert_eq!(song.s.undo_title(), Some("Duplicate time"));
    assert_eq!(song.s.view().range, Some((B, B + (B - A))));
    let gtr = song.lane(song.gtr);
    for t in times(16.0, &[A, B, 12.0]) {
        let was = match t {
            t if t < B => t,
            t if t < 12.0 => t - (B - A),
            t => t - (B - A),
        };
        assert_eq!(heard(&gtr, t), heard(&gtr_before, was), "at {t}");
    }
    let names: Vec<String> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| s.0).collect();
    assert_eq!(names, ["Intro", "Verse", "Verse", "Chorus"]);
    // Again: the copy is copied, so the bars go on repeating.
    song.s.run("range.duplicate", Value::Null).unwrap();
    assert_eq!(song.sections().iter().filter(|s| s.0 == "Verse").count(), 3);
}

#[test]
fn a_range_that_is_not_whole_bars_gives_the_bar_at_the_join_a_signature_of_its_own() {
    let mut song = song();
    let e_before = song.item(song.id("E")).unwrap();
    song.s.run("range.set", json!({ "start": 4.0, "end": 5.0 })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    let tempo = song.props().tempo;
    let sigs: Vec<_> = tempo.signatures().iter().map(|s| (s.bar, s.beats_per_bar, s.beat_unit)).collect();
    assert_eq!(sigs[..3], [(0, 4, 4), (2, 2, 4), (3, 4, 4)], "bar 3 has half a bar left");
    let note = song.s.view().note.clone().unwrap();
    assert!(note.contains("bar 3 is 2/4"), "{note}");
    // What came after is on the same bar and beat as before.
    let e = song.item(song.id("E")).unwrap();
    assert_eq!(e.start, e_before.start - 1.0);
    let (old, new) = (Project::new().props.tempo.clone(), tempo);
    assert_eq!(new.bar_at_secs(e.start), old.bar_at_secs(e_before.start), "bar 5 starts where E does");
}

#[test]
fn bars_of_their_own_in_a_click_region_ripple_with_the_bars() {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let mut pattern = ClickPattern::default();
    for bar in [2, 5] {
        pattern.set_bar(bar, Some(BarClick { bar, subdivision: 2, levels: vec![1.0, 0.0], ..BarClick::default() }));
    }
    let click = Track::new("Click");
    let lane = click.lanes[0].id;
    let id = click.id;
    let item = Item::click(pattern, 0.0, 32.0);
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: click })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    let bars = |s: &Session| -> Vec<Vec<u32>> {
        let lane = &s.project().track(id).unwrap().lanes[0];
        lane.items.iter().map(|i| i.click_pattern().unwrap().bars.iter().map(|b| b.bar).collect()).collect()
    };
    // Bars 3 and 4 go: bar 3's own pattern with them, and bar 6's is bar 4's now.
    s.run("range.set", json!({ "start": 4.0, "end": 8.0 })).unwrap();
    s.run("range.delete_time", Value::Null).unwrap();
    assert_eq!(bars(&s), [vec![3]], "one region still, shorter");
    assert_eq!(s.project().track(id).unwrap().lanes[0].items[0].len, 28.0);
    // Bar 4 (its own pattern) repeated after itself: the copy has it too, and the region grows.
    s.run("range.set", json!({ "start": 6.0, "end": 8.0 })).unwrap();
    s.run("range.duplicate", Value::Null).unwrap();
    assert_eq!(bars(&s), [vec![3, 4]]);
    assert_eq!(s.project().track(id).unwrap().lanes[0].items[0].len, 30.0);
}

#[test]
fn a_frozen_track_the_edit_reaches_refuses_it_and_says_which() {
    let mut song = song();
    for (id, name) in [(song.keys, "Keys"), (song.gtr, "Gtr")] {
        let props =
            TrackProps { freeze: Some(Freeze::new(SourceId::new(), "k")), ..song.s.project().track(id).unwrap().props.clone() };
        song.s.edit(&format!("Freeze {name}"), |t| t.apply(Op::SetTrack { id, props })).unwrap();
    }
    let before = song.s.project().clone();
    let why = match song.s.run("range.delete_time", Value::Null) {
        Err(Error::Refused(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why, "“Gtr” and “Keys” are frozen: unfreeze them to change the time of the song");
    assert_eq!(*song.s.project(), before);
    // After everything on them, the edit does not reach them.
    song.s.run("range.set", json!({ "start": 20.0, "end": 22.0 })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
}

#[test]
fn pasting_leaves_out_the_part_of_a_track_that_is_gone_and_says_so() {
    let mut song = song();
    song.s.run("range.copy", Value::Null).unwrap();
    song.s.view_mut().selection.tracks = [song.keys].into();
    song.s.run("track.delete", Value::Null).unwrap();
    song.s.run("cursor.set", json!({ "seconds": 12.0 })).unwrap();
    song.s.run("range.paste", Value::Null).unwrap();
    let note = song.s.view().note.clone().unwrap();
    assert!(note.contains("“Keys” is gone"), "{note}");
    let pasted = song.lane(song.gtr).into_iter().filter(|i| i.start >= 12.0 && i.start < 16.0).count();
    assert!(pasted >= 3, "Gtr's part is pasted: {pasted}");
}

/// One track with an item 0 to 10 s, recorded over from 3 to 7 s: two take lanes and a comp.
fn takes() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 960_000 };
    let track = Track::new("Vocal");
    let (id, lane) = (track.id, track.lanes[0].id);
    let item = Item::new(source.id, 0.0, 10.0, 0.0);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    let source =
        Source { id: SourceId::new(), path: "b.wav".into(), hash: "b".into(), rate: 48_000, channels: 1, frames: 960_000 };
    add_recordings(&mut s, vec![Recorded { track: id, source, file_start: 2.0, from: 3.0, until: 7.0 }]).unwrap();
    (s, id)
}

/// What a track with takes plays at `t`, piece by piece.
fn pieces_at(track: &Track, t: f64) -> Vec<(SourceId, i64)> {
    let mut out: Vec<_> = track
        .played(None)
        .into_iter()
        .filter(|p| p.item.start <= t && t < p.item.end())
        .map(|p| (p.item.source().unwrap(), ((p.item.offset().unwrap() + t - p.item.start) * 1e6).round() as i64))
        .collect();
    out.sort();
    out
}

#[test]
fn the_lanes_of_a_track_ripple_and_are_heard_as_they_were_around_the_cut() {
    let (mut s, id) = takes();
    let before = s.project().track(id).unwrap().clone();
    let project = s.project().clone();
    assert!(before.has_takes() && before.items().any(|i| i.mute));
    s.run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    s.run("range.delete_time", Value::Null).unwrap();
    let after = s.project().track(id).unwrap().clone();
    for t in times(8.0, &[3.0, 4.0, 5.0, 7.0]) {
        let was = if t < 4.0 { t } else { t + 2.0 };
        assert_eq!(pieces_at(&after, t), pieces_at(&before, was), "at {t}");
    }
    assert_eq!(after.lanes.len(), before.lanes.len());
    assert!(after.items().any(|i| i.mute), "what did not play still does not");
    s.undo();
    assert_eq!(*s.project(), project);

    // Duplicated, the stretch is copied with all its lanes and plays again after itself.
    s.run("range.set", json!({ "start": 2.0, "end": 6.0 })).unwrap();
    s.run("range.duplicate", Value::Null).unwrap();
    let after = s.project().track(id).unwrap().clone();
    for t in times(14.0, &[2.0, 3.0, 6.0, 7.0, 10.0, 11.0]) {
        let was = match t {
            t if t < 6.0 => t,
            t if t < 10.0 => t - 4.0,
            t => t - 4.0,
        };
        assert_eq!(pieces_at(&after, t), pieces_at(&before, was), "at {t}");
    }
}

#[test]
fn a_section_dragged_before_another_takes_its_time_and_everything_in_it_along() {
    let mut song = song();
    let before = song.s.project().clone();
    let gtr_before = song.lane(song.gtr);
    let chorus = song.section("Chorus");
    song.s.run("section.move_to", json!({ "id": chorus.to_string(), "to": 4.0 })).unwrap();
    assert_eq!(song.s.undo_title(), Some("Move section with its time"));
    let names: Vec<(String, f64, f64)> = song.sections().into_iter().filter(|s| s.2 > 0.0).collect();
    assert_eq!(names, [("Intro".into(), 0.0, 4.0), ("Chorus".into(), 4.0, 8.0), ("Verse".into(), 12.0, 4.0)]);
    assert_eq!(song.props().sections.iter().find(|s| s.name == "Chorus").unwrap().id, chorus, "it keeps its id");
    // The chorus' audio plays at 4 to 12 now, the verse's at 12 to 16.
    let gtr = song.lane(song.gtr);
    for t in times(16.0, &[4.0, 12.0]) {
        let was = match t {
            t if t < 4.0 => t,
            t if t < 12.0 => t + 4.0,
            t => t - 8.0,
        };
        assert_eq!(heard(&gtr, t), heard(&gtr_before, was), "at {t}");
    }
    song.s.undo();
    assert_eq!(*song.s.project(), before);

    // The same from the palette: the verse after the chorus.
    let verse = song.section("Verse");
    song.s.run("section.move_later", json!({ "id": verse.to_string() })).unwrap();
    let names: Vec<String> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| s.0).collect();
    assert_eq!(names, ["Intro", "Chorus", "Verse"]);
    song.s.run("section.move_earlier", json!({ "id": verse.to_string() })).unwrap();
    assert_eq!(song.props().tempo, before.props.tempo);
    let gtr = song.lane(song.gtr);
    for t in times(16.0, &[4.0, 8.0, 12.0]) {
        assert_eq!(heard(&gtr, t), heard(&gtr_before, t), "back where it was, at {t}");
    }
}

#[test]
fn a_section_is_duplicated_or_deleted_with_its_time() {
    let mut song = song();
    let verse = song.section("Verse").to_string();
    song.s.run("section.duplicate", json!({ "id": verse })).unwrap();
    let names: Vec<(String, f64)> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| (s.0, s.1)).collect();
    assert_eq!(names, [("Intro".into(), 0.0), ("Verse".into(), 4.0), ("Verse".into(), 8.0), ("Chorus".into(), 12.0)]);
    song.s.undo();
    song.s.run("section.move_to", json!({ "id": verse, "to": 16.0, "copy": true })).unwrap();
    let names: Vec<String> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| s.0).collect();
    assert_eq!(names, ["Intro", "Verse", "Chorus", "Verse"], "⌥: a copy at the end, the original stays");
    song.s.undo();
    song.s.run("section.delete_time", json!({ "id": verse })).unwrap();
    assert_eq!(song.item(song.id("E")).map(|i| i.start), Some(4.0));
    let names: Vec<String> = song.sections().into_iter().filter(|s| s.2 > 0.0).map(|s| s.0).collect();
    assert_eq!(names, ["Intro", "Chorus"]);
    assert!(matches!(
        song.s.run("section.move_earlier", json!({ "id": song.section("Intro").to_string() })),
        Err(Error::Refused(_))
    ));
}

/// The song with regions over its sections: "Part A" over Intro and Verse (0 to 8), "Solo"
/// in the Verse (5 to 7).
fn nested() -> Song {
    let mut song = song();
    song.s
        .edit("Nest", |t| {
            let mut props = t.project().props.clone();
            props.sections.push(Section::new("Part A", 0.0, 8.0));
            props.sections.push(Section::new("Solo", 5.0, 2.0));
            t.apply(Op::SetProject { props })
        })
        .unwrap();
    song
}

impl Song {
    fn regions(&self) -> Vec<(String, f64, f64)> {
        let mut out: Vec<_> = self.sections().into_iter().filter(|s| s.2 > 0.0).collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out
    }
}

fn span(name: &str, start: f64, len: f64) -> (String, f64, f64) {
    (name.into(), start, len)
}

#[test]
fn a_section_changes_places_with_its_neighbour_inside_the_regions_that_hold_both() {
    let mut song = nested();
    let gtr_before = song.lane(song.gtr);
    // Verse before Intro: both are in Part A, which holds them as before. The Solo is in
    // the Verse and goes with it.
    song.s.run("section.move_earlier", json!({ "id": song.section("Verse").to_string() })).unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 8.0, 8.0),
            span("Intro", 4.0, 4.0),
            span("Part A", 0.0, 8.0),
            span("Solo", 1.0, 2.0),
            span("Verse", 0.0, 4.0)
        ]
    );
    let gtr = song.lane(song.gtr);
    for t in times(16.0, &[4.0, 8.0]) {
        let was = match t {
            t if t < 4.0 => t + 4.0,
            t if t < 8.0 => t - 4.0,
            t => t,
        };
        assert_eq!(heard(&gtr, t), heard(&gtr_before, was), "at {t}");
    }
    // And back, the other way round: Part A ends where the Verse lands and still holds it.
    song.s.run("section.move_later", json!({ "id": song.section("Verse").to_string() })).unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 8.0, 8.0),
            span("Intro", 0.0, 4.0),
            span("Part A", 0.0, 8.0),
            span("Solo", 5.0, 2.0),
            span("Verse", 4.0, 4.0)
        ]
    );

    // The Verse has nothing beside it inside Part A after that, nor the Solo in the Verse;
    // Part A changes places with the Chorus and takes all it holds along.
    let run = |song: &mut Song, action: &str, name: &str| song.s.run(action, json!({ "id": song.section(name).to_string() }));
    let why = |result: Result<(), Error>| match result {
        Err(Error::Refused(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why(run(&mut song, "section.move_later", "Verse")), "“Verse” is the last section in “Part A”");
    assert_eq!(why(run(&mut song, "section.move_earlier", "Solo")), "“Solo” is the first section in “Verse”");
    run(&mut song, "section.move_earlier", "Chorus").unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 0.0, 8.0),
            span("Intro", 8.0, 4.0),
            span("Part A", 8.0, 8.0),
            span("Solo", 13.0, 2.0),
            span("Verse", 12.0, 4.0)
        ]
    );
}

#[test]
fn a_section_half_over_another_is_not_swapped_and_says_why() {
    let mut song = song();
    song.s
        .edit("Astride", |t| {
            let mut props = t.project().props.clone();
            props.sections.push(Section::new("Build", 6.0, 4.0));
            t.apply(Op::SetProject { props })
        })
        .unwrap();
    let before = song.s.project().clone();
    // Build lies over the end of the Verse and the start of the Chorus.
    for (name, action) in [("Build", "section.move_earlier"), ("Verse", "section.move_later"), ("Intro", "section.move_later")] {
        match song.s.run(action, json!({ "id": song.section(name).to_string() })) {
            Err(Error::Refused(why)) => assert!(why.contains("overlaps") && why.contains("drag it"), "{name}: {why}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(*song.s.project(), before);
    // Dragging says where, so that is done: the Verse to the end, cut out of Build.
    song.s.run("section.move_to", json!({ "id": song.section("Verse").to_string(), "to": 16.0 })).unwrap();
    assert_eq!(
        song.regions(),
        [span("Build", 4.0, 2.0), span("Chorus", 4.0, 8.0), span("Intro", 0.0, 4.0), span("Verse", 12.0, 4.0)]
    );
}

#[test]
fn a_nested_section_is_moved_and_duplicated_inside_the_region_it_is_in() {
    let mut song = nested();
    let solo = song.section("Solo").to_string();
    // Within the Verse the time only moves about in it: the Verse is not cut in two.
    song.s.run("section.move_to", json!({ "id": solo, "to": 4.5 })).unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 8.0, 8.0),
            span("Intro", 0.0, 4.0),
            span("Part A", 0.0, 8.0),
            span("Solo", 4.5, 2.0),
            span("Verse", 4.0, 4.0)
        ]
    );
    song.s.undo();
    // A copy right after it stays in the Verse and in Part A, which grow by it.
    song.s.run("section.duplicate", json!({ "id": solo })).unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 10.0, 8.0),
            span("Intro", 0.0, 4.0),
            span("Part A", 0.0, 10.0),
            span("Solo", 5.0, 2.0),
            span("Solo", 7.0, 2.0),
            span("Verse", 4.0, 6.0)
        ]
    );
    song.s.undo();
    // Out of both, into the Chorus: that is cut in two around it, as it always was.
    song.s.run("section.move_to", json!({ "id": solo, "to": 12.0 })).unwrap();
    assert_eq!(
        song.regions(),
        [
            span("Chorus", 6.0, 4.0),
            span("Chorus", 12.0, 4.0),
            span("Intro", 0.0, 4.0),
            span("Part A", 0.0, 6.0),
            span("Solo", 10.0, 2.0),
            span("Verse", 4.0, 2.0)
        ]
    );
    song.s.undo();
    // With the cursor in the Solo, an action without an id is for the Solo, the innermost.
    song.s.run("cursor.set", json!({ "seconds": 6.0 })).unwrap();
    song.s.run("section.delete_time", Value::Null).unwrap();
    assert_eq!(
        song.regions(),
        [span("Chorus", 6.0, 8.0), span("Intro", 0.0, 4.0), span("Part A", 0.0, 6.0), span("Verse", 4.0, 2.0)]
    );
}

#[test]
fn range_operations_need_a_range_and_paste_needs_a_copy() {
    let mut s = Session::new(Project::new());
    for id in ["range.cut", "range.copy", "range.delete_time", "range.insert_silence", "range.duplicate", "range.paste"] {
        assert!(!s.enabled(id), "{id}");
    }
    s.run("range.set", json!({ "start": 0.0, "end": 2.0 })).unwrap();
    s.run("range.copy", Value::Null).unwrap();
    assert!(s.enabled("range.paste"));
    let _ = song().source;
}

#[test]
fn points_on_the_edges_keep_what_arrives_at_the_start_and_what_leaves_the_end() {
    let mut song = song();
    // Tempo points on the edges: the one at its start is the range's; the one at its end is the join's.
    song.s
        .edit("Tempo", |t| {
            let mut props = t.project().props.clone();
            props.tempo.set_point(TempoPoint::new(8.0, 90.0, false)).unwrap();
            props.tempo.set_point(TempoPoint::new(16.0, 110.0, false)).unwrap();
            t.apply(Op::SetProject { props })
        })
        .unwrap();
    let end = song.props().tempo.secs_at(16.0);
    let id = song.keys;
    let mut automation = song.s.project().track(id).unwrap().automation.clone();
    automation.lanes[0].points = [(2.0, 0.0), (A, -6.0), (A, -12.0), (end, -20.0), (end, -3.0), (end + 2.0, 0.0)]
        .iter()
        .map(|(t, v)| AutoPoint::new(*t, *v))
        .collect();
    song.s.edit("Points", |t| t.apply(Op::SetAutomation { owner: AutoOwner::Track(id), automation })).unwrap();
    song.s.run("range.set", json!({ "start": A, "end": end })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    let points: Vec<(f64, f64)> = song.keys_lane().points.iter().map(|p| (p.t, p.v)).collect();
    assert_eq!(points, [(2.0, 0.0), (A, -6.0), (A, -3.0), (A + 2.0, 0.0)]);
    let tempo: Vec<(f64, f64)> = song.props().tempo.points().iter().map(|p| (p.beat, p.bpm)).collect();
    assert_eq!(
        tempo[..2],
        [(0.0, 120.0), (8.0, 110.0)],
        "the point at the start went with the range; the one at its end is at the join"
    );
}

#[test]
fn hidden_tracks_ripple_too_and_the_note_says_how_many_changed() {
    let mut song = song();
    song.s.view_mut().hidden = [song.keys].into();
    let over = song.item(song.over).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    // Keys' item over the whole range is cut back to before it and after it, as on a shown track.
    let keys = song.lane(song.keys);
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_eq!((keys[0].start, keys[0].end()), (over.start, A));
    assert_eq!((keys[1].start, keys[1].end()), (A, over.end() - (B - A)));
    assert_eq!(song.s.view().note.as_deref(), Some("1 hidden track changed too"));

    // A hidden track the edit does not reach is not counted.
    song.s.view_mut().note = None;
    song.s.run("range.set", json!({ "start": 30.0, "end": 31.0 })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    assert!(!song.s.view().note.clone().unwrap_or_default().contains("hidden"), "{:?}", song.s.view().note);
}

#[test]
fn a_hidden_frozen_track_the_edit_reaches_is_named_in_the_refusal() {
    let mut song = song();
    let props = TrackProps {
        freeze: Some(Freeze::new(SourceId::new(), "k")),
        ..song.s.project().track(song.keys).unwrap().props.clone()
    };
    let keys = song.keys;
    song.s.edit("Freeze", |t| t.apply(Op::SetTrack { id: keys, props })).unwrap();
    song.s.view_mut().hidden = [song.keys].into();
    match song.s.run("range.delete_time", Value::Null) {
        Err(Error::Refused(why)) => assert!(why.starts_with("“Keys” is frozen"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_section_moved_past_a_hidden_track_says_so_once() {
    let mut song = song();
    song.s.view_mut().hidden = [song.keys].into();
    let intro = song.section("Intro");
    song.s.run("section.move_later", json!({ "id": intro.to_string() })).unwrap();
    assert_eq!(song.s.view().note.as_deref(), Some("1 hidden track changed too"));
}

#[test]
fn an_fx_parameters_lane_ripples_as_the_faders_do() {
    let mut song = song();
    song.s.view_mut().selection.tracks = [song.gtr].into();
    song.s.run("fx.add", json!({ "kind": "utility" })).unwrap();
    let fx = song.s.project().track(song.gtr).unwrap().props.fx[0].id;
    song.s.run("automation.add", json!({ "target": format!("fx:{fx}:width") })).unwrap();
    let lane = song.s.project().track(song.gtr).unwrap().automation.lanes[0].id;
    for (t, v) in [(2.0, 0.0), (6.0, 1.0), (10.0, 2.0)] {
        song.s.run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": t, "value": v })).unwrap();
    }
    let before = song.s.project().track(song.gtr).unwrap().automation.lanes[0].clone();
    song.s.run("range.delete_time", Value::Null).unwrap();
    let after = song.s.project().track(song.gtr).unwrap().automation.lanes[0].clone();
    for t in times(12.0, &[A]) {
        let was = if t < A { t } else { t + (B - A) };
        assert!((after.value_at(t).unwrap() - before.value_at(was).unwrap()).abs() < 1e-9, "at {t}: {:?}", after.points);
    }
}

/// The song with a frozen track "Bus" holding a fader lane after the range, and `more`.
fn with_frozen_bus(more: Option<AutoLane>) -> (Song, TrackId) {
    let mut song = song();
    let root = Parent::Root;
    let mut bus = Track::new("Bus");
    let mut gain = AutoLane::mix(AutoTarget::Gain, "Gain");
    gain.points = vec![AutoPoint::new(9.0, -6.0), AutoPoint::new(12.0, 0.0)];
    bus.automation.lanes.push(gain);
    bus.automation.lanes.extend(more);
    bus.props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    let id = bus.id;
    song.s.edit("Bus", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: bus })).unwrap();
    (song, id)
}

#[test]
fn a_frozen_tracks_fader_lane_ripples_and_its_fx_lanes_refuse() {
    // Its file holds the fx, not the fader: the fader's lane moves with the song.
    let (mut song, id) = with_frozen_bus(None);
    song.s.run("range.delete_time", Value::Null).unwrap();
    let points: Vec<f64> = song.s.project().track(id).unwrap().automation.lanes[0].points.iter().map(|p| p.t).collect();
    assert_eq!(points, [5.0, 8.0]);
    // An fx's lane is in the frozen file: the edit is refused.
    let mut width = AutoLane::mix(AutoTarget::Param { fx: FxId::new(), param: "width".into() }, "Utility · Width");
    width.points = vec![AutoPoint::new(9.0, 1.0)];
    let (mut song, _) = with_frozen_bus(Some(width));
    match song.s.run("range.delete_time", Value::Null) {
        Err(Error::Refused(why)) => assert!(why.starts_with("“Bus” is frozen"), "{why}"),
        other => panic!("{other:?}"),
    }
}

// ---- new time with a tempo map of its own (a MIDI file inserted) -------------------------

/// A file's map: 3/4 at 90 bpm, 60 from its second bar.
fn waltz_map() -> TempoMap {
    let points = vec![TempoPoint::new(0.0, 90.0, false), TempoPoint::new(3.0, 60.0, false)];
    TempoMap::new(points, vec![Signature { bar: 0, beats_per_bar: 3, beat_unit: 4 }]).unwrap()
}

fn signatures(song: &Song) -> Vec<(u32, u32, u32)> {
    song.props().tempo.signatures().iter().map(|s| (s.bar, s.beats_per_bar, s.beat_unit)).collect()
}

#[test]
fn new_time_with_a_map_of_its_own_moves_what_follows_and_the_songs_tempo_resumes_after_it() {
    let mut song = song();
    let before = song.s.project().clone();
    // A change of the song's on the place itself: it is what resumes after the new time.
    song.s.edit("Set up", |t| moody_core::retime(t, |map| map.set_point(TempoPoint::new(8.0, 110.0, false)))).unwrap();
    let with_change = song.s.project().clone();
    let (gtr_before, sections_before) = (song.lane(song.gtr), song.sections());
    let start_of = |sections: &[(String, f64, f64)], name: &str| sections.iter().find(|s| s.0 == name).unwrap().1;
    song.s.run("cursor.set", json!({ "seconds": 6.0 })).unwrap();
    // Two bars of the waltz at bar 3 (4 s): 3 beats at 90 and 3 at 60 are 5 s.
    let len = song.s.edit("Insert", |t| moody_core::insert_time(t, A, &waltz_map(), 6.0)).unwrap();
    assert!((len - 5.0).abs() < 1e-12, "{len}");
    let tempo = song.props().tempo;
    let points: Vec<(f64, f64)> = tempo.points().iter().map(|p| (p.beat, p.bpm)).collect();
    assert_eq!(points, [(0.0, 120.0), (8.0, 90.0), (11.0, 60.0), (14.0, 110.0), (38.0, 100.0)]);
    assert_eq!(signatures(&song), [(0, 4, 4), (2, 3, 4), (4, 4, 4), (12, 3, 4)]);
    assert!((tempo.bar_start_secs(4) - 9.0).abs() < 1e-9, "what follows starts on a bar line");
    // Before the place nothing moved; an item across it is cut, as silence cuts it; what
    // lies after is 5 s later.
    let gtr = song.lane(song.gtr);
    let was = |name: &str| gtr_before.iter().find(|i| i.id == song.id(name)).cloned().unwrap();
    assert_eq!(song.item(song.id("A")), Some(was("A")));
    let b = song.item(song.id("B")).unwrap();
    assert_eq!((b.start, b.len), (3.0, 1.0));
    assert!(gtr.iter().all(|i| i.end() <= A + 1e-9 || i.start >= A + 5.0 - 1e-9), "nothing lies in the new time");
    assert_eq!(gtr.len(), gtr_before.len() + 1, "B is in two");
    for name in ["C", "D", "E"] {
        assert!((song.item(song.id(name)).unwrap().start - (was(name).start + 5.0)).abs() < 1e-9, "{name}");
    }
    let sections = song.sections();
    assert_eq!(start_of(&sections, "Intro"), 0.0);
    for name in ["Verse", "M1", "Chorus", "M3"] {
        assert!((start_of(&sections, name) - (start_of(&sections_before, name) + 5.0)).abs() < 1e-9, "{name}: {sections:?}");
    }
    assert_eq!(song.s.view().cursor, 11.0, "the playhead stays over what it was over");
    assert_eq!(song.s.view().note, None, "whole bars: nothing to say");

    song.s.undo();
    assert_eq!(*song.s.project(), with_change, "undo puts back everything, bit for bit");
    song.s.undo();
    assert_eq!(*song.s.project(), before);
}

#[test]
fn new_time_that_is_not_whole_bars_ends_in_a_bar_of_its_own_length_and_the_bars_after_keep_their_beats() {
    let mut song = song();
    // Seven beats of the waltz: two bars and a beat.
    let len = song.s.edit("Insert", |t| moody_core::insert_time(t, A, &waltz_map(), 7.0)).unwrap();
    assert!((len - 6.0).abs() < 1e-12, "{len}");
    assert_eq!(signatures(&song), [(0, 4, 4), (2, 3, 4), (4, 1, 4), (5, 4, 4), (13, 3, 4)]);
    let tempo = song.props().tempo;
    let points: Vec<(f64, f64)> = tempo.points().iter().map(|p| (p.beat, p.bpm)).collect();
    assert_eq!(points, [(0.0, 120.0), (8.0, 90.0), (11.0, 60.0), (15.0, 120.0), (39.0, 100.0)]);
    assert!((tempo.bar_start_secs(5) - 10.0).abs() < 1e-9, "what follows starts on a bar line of the song");
    assert_eq!(song.s.view().note.as_deref(), Some("bar 5 is 1/4 now, so that the bars after it keep their beats"));
    assert_eq!(song.item(song.id("C")).unwrap().start, 11.0);
}
