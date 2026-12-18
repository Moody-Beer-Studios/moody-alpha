//! Templates (`#templates`): the set-up, the song and the items taken apart, the tracks
//! chosen kept, and tracks brought into another project.

use moody_core::Session;
use moody_core::templates::{drop_items, drop_song, has_song, import, item_count, keep_tracks, song_summary, track_count};
use moody_model::*;
use std::collections::HashSet;

fn source(name: &str) -> Source {
    Source {
        id: SourceId::new(),
        path: format!("audio/{name}.wav"),
        hash: name.into(),
        rate: 48_000,
        channels: 1,
        frames: 480_000,
    }
}

/// A band: Click, Drums (a folder of Kick and Snare), Vocal and a Reverb bus, the drums
/// and the vocal sending to it, the vocal with two takes; 132 bpm, two sections.
struct Band {
    p: Project,
    drums: TrackId,
    kick: TrackId,
    snare: TrackId,
    vocal: TrackId,
    reverb: TrackId,
}

fn band() -> Band {
    let mut p = Project::new();
    p.props.tempo = TempoMap::constant(132.0, 7, 8).unwrap();
    p.props.sections = vec![Section::new("Verse", 0.0, 8.0), Section::new("Chorus", 8.0, 8.0)];
    let mut click = Track::new("Click");
    click.lanes[0].items = vec![Item::click(ClickPattern::default(), 0.0, 4.0), Item::click(ClickPattern::default(), 6.0, 10.0)];
    let reverb = Track::new("Reverb");
    let mut drums = Track::new("Drums");
    let (mut kick, snare, mut vocal) = (Track::new("Kick"), Track::new("Snare"), Track::new("Vocal"));
    kick.props.sends.push(Send::new(reverb.id, -12.0));
    vocal.props.sends.push(Send::new(reverb.id, -9.0));
    let (k, v) = (source("kick"), source("vocal"));
    kick.lanes[0].items.push(Item::new(k.id, 1.0, 4.0, 0.0));
    vocal.lanes[0].items.push(Item::new(v.id, 2.0, 4.0, 0.0));
    let mut take = Lane::new("Take 2");
    take.items.push(Item::new(v.id, 2.0, 4.0, 1.0));
    vocal.lanes.push(take);
    let ids = (drums.id, kick.id, snare.id, vocal.id, reverb.id);
    drums.children = vec![kick, snare];
    p.sources = vec![k, v];
    p.tracks = vec![click, drums, vocal, reverb];
    p.props.sets.push(VisibilitySet { id: SetId::new(), name: "Drums".into(), shown: vec![ids.0, ids.1, ids.2] });
    let (drums, kick, snare, vocal, reverb) = ids;
    Band { p, drums, kick, snare, vocal, reverb }
}

fn names(p: &Project) -> Vec<(String, usize)> {
    p.tracks_flat().into_iter().map(|(t, depth)| (t.props.name.clone(), depth)).collect()
}

#[test]
fn a_song_is_tempo_signature_and_sections_and_says_so() {
    let b = band();
    assert!(has_song(&b.p));
    assert_eq!(song_summary(&b.p), "132 bpm · 7/8 · Verse, Chorus");
    assert!(!has_song(&Project::new()));
    assert_eq!(track_count(&b.p), 5, "the folder is not counted");
    assert_eq!(item_count(&b.p), 3, "the click's regions are not counted");
}

#[test]
fn without_the_song_a_template_starts_as_a_new_project_and_keeps_one_click_region() {
    let mut p = band().p;
    drop_song(&mut p);
    assert!(!has_song(&p));
    let click = &p.tracks[0];
    assert!(click.is_click(), "it stays a click track");
    let regions: Vec<(f64, f64)> = click.items().map(|i| (i.start, i.end())).collect();
    assert_eq!(regions, vec![(0.0, 16.0)]);
    assert_eq!(item_count(&p), 3, "the items stay");
}

#[test]
fn without_the_items_every_lane_but_the_first_goes_and_the_sources_with_them() {
    let mut p = band().p;
    drop_items(&mut p);
    assert_eq!(item_count(&p), 0);
    assert!(p.sources.is_empty());
    let vocal = p.all_tracks().into_iter().find(|t| t.props.name == "Vocal").unwrap();
    assert_eq!(vocal.lanes.len(), 1, "the takes' lanes go");
    assert!(p.tracks[0].is_click(), "the click's regions are the song's");
    assert!(has_song(&p));
}

#[test]
fn leaving_out_a_bus_takes_the_sends_to_it_away() {
    let b = band();
    let mut p = b.p.clone();
    let keep: HashSet<TrackId> = [b.drums, b.kick, b.snare, b.vocal].into();
    let lost = keep_tracks(&mut p, &keep);
    assert_eq!(names(&p), [("Drums".into(), 0), ("Kick".into(), 1), ("Snare".into(), 1), ("Vocal".into(), 0)]);
    assert!(p.all_tracks().iter().all(|t| t.props.sends.is_empty()));
    assert_eq!(lost, ["Kick", "Vocal"]);
}

#[test]
fn leaving_out_a_folder_lifts_the_tracks_kept_inside_it_to_its_place() {
    let b = band();
    let mut p = b.p.clone();
    let keep: HashSet<TrackId> = [b.kick, b.vocal, b.reverb].into();
    keep_tracks(&mut p, &keep);
    assert_eq!(names(&p), [("Kick".into(), 0), ("Vocal".into(), 0), ("Reverb".into(), 0)]);
    assert_eq!(p.sources.len(), 2, "the kick's and the vocal's sound stay");
    assert_eq!(p.props.sets[0].shown, vec![b.kick], "the set forgets what went");
    let kick = p.track(b.kick).unwrap();
    assert_eq!(kick.props.sends[0].to, b.reverb, "its send still finds the bus");
}

#[test]
fn imported_tracks_land_below_the_selection_with_new_ids_and_find_sends_by_name() {
    let b = band();
    // The open song has a Reverb of its own, and Guitar selected.
    let mut here = Project::new();
    let (guitar, reverb) = (Track::new("Guitar"), Track::new("Reverb"));
    let (guitar_id, reverb_id) = (guitar.id, reverb.id);
    here.tracks = vec![guitar, reverb];
    let mut s = Session::new(here);
    s.view_mut().selection.tracks = [guitar_id].into();
    // Only the vocal comes, with its items.
    let done = s.edit("Import", |t| import(t, &b.p, &[b.vocal].into(), false)).unwrap();
    let p = s.project();
    assert_eq!(names(p), [("Guitar".into(), 0), ("Vocal".into(), 0), ("Reverb".into(), 0)]);
    let vocal = p.track(done.tracks[0]).unwrap();
    assert_ne!(vocal.id, b.vocal, "new ids, so it can come twice");
    assert_eq!(vocal.props.sends[0].to, reverb_id, "the send goes to the Reverb here, by its name");
    assert_eq!(vocal.lanes.len(), 2);
    assert_eq!(p.sources.len(), 1);
    assert_eq!(s.view().selection.tracks, [vocal.id].into());
    assert!(!has_song(p), "the song stays this one's");
    assert!(s.undo());
    assert_eq!(s.project().tracks.len(), 2, "one undo step");
}

#[test]
fn an_imported_send_that_finds_no_track_is_left_out_and_said() {
    let b = band();
    let mut s = Session::new(Project::new());
    let done = s.edit("Import", |t| import(t, &b.p, &[b.drums, b.kick, b.snare, b.reverb].into(), false)).unwrap();
    assert!(done.lost_sends.is_empty(), "the bus came along");
    let done = s.edit("Import", |t| import(t, &b.p, &[b.vocal].into(), false)).unwrap();
    assert!(done.lost_sends.is_empty(), "the Reverb imported before is here now, by its name");
    let mut s = Session::new(Project::new());
    let done = s.edit("Import", |t| import(t, &b.p, &[b.vocal].into(), false)).unwrap();
    assert_eq!(done.lost_sends, [("Vocal".to_string(), "Reverb".to_string())]);
    assert!(s.project().track(done.tracks[0]).unwrap().props.sends.is_empty());
}

#[test]
fn importing_the_song_alone_takes_its_tempo_and_sections_and_no_track() {
    let b = band();
    let mut s = Session::new(Project::new());
    let done = s.edit("Import", |t| import(t, &b.p, &HashSet::new(), true)).unwrap();
    assert!(done.tracks.is_empty());
    assert_eq!(song_summary(s.project()), "132 bpm · 7/8 · Verse, Chorus");
}

#[test]
fn a_source_whose_sound_is_here_already_is_that_one() {
    let b = band();
    let mut s = Session::new(Project::new());
    s.edit("Import", |t| import(t, &b.p, &[b.vocal].into(), false)).unwrap();
    s.edit("Import", |t| import(t, &b.p, &[b.vocal].into(), false)).unwrap();
    let p = s.project();
    assert_eq!(p.tracks.len(), 2);
    assert_eq!(p.sources.len(), 1, "the vocal twice is one sound");
}
