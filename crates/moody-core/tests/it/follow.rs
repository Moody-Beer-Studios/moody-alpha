//! Drums that follow a track (16b): a part made on the drum track from a bass's notes, made
//! again when the bass moves, its point per section, and a hand edit that makes it notes.

use moody_core::Session;
use moody_core::follow::gm;
use moody_model::*;
use serde_json::json;

/// 120 bpm in 4/4: a bar is two seconds.
const BAR: f64 = 2.0;

struct Song {
    s: Session,
    bass: TrackId,
    drums: TrackId,
    riff: ItemId,
}

impl Song {
    /// A bass track with four bars of a riff (a note on every beat, the one loudest), and a
    /// drum track with the General MIDI map; two sections of two bars each.
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        s.run("section.add", json!({ "name": "Verse", "bars": 2 })).unwrap();
        s.run("section.add", json!({ "name": "Chorus", "at_bar": 3, "bars": 2 })).unwrap();
        s.run("track.add_instrument", json!({ "kind": "", "name": "Drums" })).unwrap();
        let drums = one(&s.view().selection.tracks);
        s.edit("Drum map", |t| {
            let mut track = t.project().track(drums).unwrap().clone();
            track.props.drum_map = Some("General MIDI".into());
            t.apply(Op::SetTrack { id: drums, props: track.props })
        })
        .unwrap();
        s.run("track.add_instrument", json!({ "kind": "", "name": "Bass" })).unwrap();
        let bass = one(&s.view().selection.tracks);
        let lane = s.project().track(bass).unwrap().lanes[0].id;
        let notes = (0..16).map(|i| Note::new(i * PPQ, PPQ / 2, 40, if i % 4 == 0 { 120 } else { 70 })).collect();
        let item = Item::new_midi(Clip::new(notes, Vec::new()), 0.0, 4.0 * BAR);
        let riff = item.id;
        s.edit("Riff", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
        s.view_mut().selection.tracks = [bass].into();
        s.view_mut().selection.items.clear();
        Self { s, bass, drums, riff }
    }

    fn part(&self) -> Item {
        let track = self.s.project().track(self.drums).unwrap();
        track.lanes.iter().flat_map(|l| l.items.iter()).next().expect("a part on the drum track").clone()
    }

    fn hits(&self, pitch: u8) -> Vec<f64> {
        let part = self.part();
        let tempo = self.s.project().props.tempo.clone();
        let mut out: Vec<f64> = part
            .midi()
            .unwrap()
            .heard(part.start, part.end(), &tempo)
            .into_iter()
            .filter(|(_, _, n)| n.pitch == pitch)
            .map(|(on, _, _)| (on * 1e6).round() / 1e6)
            .collect();
        out.dedup();
        out
    }

    fn section(&self, name: &str) -> SectionId {
        self.s.project().props.sections.iter().find(|s| s.name == name).unwrap().id
    }
}

fn one<T: Copy>(set: &std::collections::BTreeSet<T>) -> T {
    *set.iter().next().unwrap()
}

#[test]
fn a_new_part_lands_on_the_drum_track_over_the_bass_in_one_step() {
    let mut g = Song::new();
    let steps = g.s.undo_titles().len();
    g.s.run("follow.new", json!({})).unwrap();
    let part = g.part();
    assert_eq!((part.start, part.len), (0.0, 4.0 * BAR));
    assert_eq!(part.name.as_deref(), Some("Follows Bass"));
    assert_eq!(part.follow.as_ref().unwrap().source, Some(g.bass));
    assert_eq!(g.s.undo_titles().len(), steps + 1);
    // The bass's one of each bar has a kick; a crash starts each section.
    for bar in 0..4 {
        assert!(g.hits(gm::KICK).contains(&(bar as f64 * BAR)), "no kick on bar {bar}");
    }
    assert_eq!(g.hits(gm::CRASH), vec![0.0, 2.0 * BAR]);
    assert!(g.s.undo());
    assert!(g.s.project().track(g.drums).unwrap().lanes.iter().all(|l| l.items.is_empty()));
}

#[test]
fn a_part_follows_the_bass_when_it_moves() {
    let mut g = Song::new();
    g.s.run("follow.new", json!({})).unwrap();
    g.s.run("follow.set_tightness", json!({ "percent": 100 })).unwrap();
    // Off the beat, a kick follows the bass only as the point goes right: at the right edge
    // it follows every note.
    g.s.run("follow.shift_points", json!({ "dx": 1.0, "dy": 0.0 })).unwrap();
    let before = g.hits(gm::KICK);
    g.s.view_mut().selection.items = [g.riff].into();
    g.s.run("item.move_by", json!({ "seconds": 0.25 })).unwrap();
    let after = g.hits(gm::KICK);
    assert_ne!(before, after, "the kicks did not follow the bass");
    assert!(after.contains(&0.25) || after.contains(&0.75), "{after:?}");
    // One step for the move and what it made.
    assert!(g.s.undo());
    assert_eq!(g.hits(gm::KICK), before);
}

#[test]
fn each_section_has_its_own_point() {
    let mut g = Song::new();
    g.s.run("follow.new", json!({})).unwrap();
    let part = g.part();
    g.s.view_mut().selection.items = [part.id].into();
    let (verse, chorus) = (g.section("Verse").to_string(), g.section("Chorus").to_string());
    g.s.run("follow.set_point", json!({ "section": verse, "x": 0.1, "y": 0.5 })).unwrap();
    g.s.run("follow.set_point", json!({ "section": chorus, "x": 0.95, "y": 0.5 })).unwrap();
    let hats = g.hits(gm::CLOSED_HAT).len() + g.hits(gm::OPEN_HAT).len();
    let in_verse = g.hits(gm::CLOSED_HAT).iter().filter(|t| **t < 2.0 * BAR).count();
    assert!(in_verse <= 8, "quarters in the verse, {in_verse}");
    // Sixteen in the chorus's first bar, and four before the fill that ends it.
    assert_eq!(hats - in_verse, 20, "sixteenths in the chorus");
}

#[test]
fn a_hit_changed_by_hand_makes_the_part_plain_notes_and_undo_follows_again() {
    let mut g = Song::new();
    g.s.run("follow.new", json!({})).unwrap();
    let part = g.part();
    g.s.view_mut().selection.items = [part.id].into();
    g.s.run("note.set_velocity", json!({ "item": part.id.to_string(), "notes": "0", "velocity": 10 })).unwrap();
    assert!(g.part().follow.is_none(), "the part still follows");
    let notes = g.part().midi().unwrap().clip.notes.clone();
    // It no longer follows: the bass moving leaves it be.
    g.s.view_mut().selection.items = [g.riff].into();
    g.s.run("item.move_by", json!({ "seconds": 0.25 })).unwrap();
    assert_eq!(g.part().midi().unwrap().clip.notes, notes);
    assert!(g.s.undo());
    assert!(g.s.undo());
    assert!(g.part().follow.is_some());
}

#[test]
fn keep_as_notes_stops_following_and_another_take_changes_the_hits() {
    let mut g = Song::new();
    g.s.run("follow.new", json!({})).unwrap();
    g.s.view_mut().selection.items = [g.part().id].into();
    g.s.run("follow.shift_points", json!({ "dx": 0.4, "dy": 0.0 })).unwrap();
    let first = g.part().midi().unwrap().clip.notes.clone();
    g.s.run("follow.another_take", json!({})).unwrap();
    assert_ne!(g.part().midi().unwrap().clip.notes, first);
    g.s.run("follow.keep_notes", json!({})).unwrap();
    assert!(g.part().follow.is_none());
    assert!(g.s.run("follow.another_take", json!({})).is_err());
}

#[test]
fn following_another_track_renames_the_part_unless_it_was_named_by_hand() {
    let mut g = Song::new();
    g.s.run("follow.new", json!({})).unwrap();
    g.s.view_mut().selection.items = [g.part().id].into();
    g.s.run("follow.set_source", json!({ "track": "" })).unwrap();
    assert_eq!(g.part().name.as_deref(), Some("Drums"));
    assert!(g.s.run("follow.set_source", json!({ "track": g.drums.to_string() })).is_err());
}
