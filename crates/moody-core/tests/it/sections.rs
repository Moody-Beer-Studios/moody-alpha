use moody_core::{Error, Session};
use moody_model::*;
use serde_json::{Value, json};

fn sections(s: &Session) -> Vec<Section> {
    s.project().props.sections.clone()
}

fn section(s: &Session, id: SectionId) -> Section {
    sections(s).into_iter().find(|m| m.id == id).unwrap()
}

/// 120 bpm in 4/4, so a bar is 2 s. Regions "Intro" 0 to 8 s and "Verse" 8 to 16 s.
fn two_sections() -> (Session, SectionId, SectionId) {
    let mut s = Session::new(Project::new());
    s.run("section.add", json!({ "name": "Intro", "bars": 4 })).unwrap();
    s.run("section.add", json!({ "name": "Verse", "at_bar": 5, "bars": 4 })).unwrap();
    let list = sections(&s);
    (s, list[0].id, list[1].id)
}

#[test]
fn a_section_runs_from_the_cursors_bar_to_the_next_section_or_eight_bars() {
    let mut s = Session::new(Project::new());
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    s.run("section.add", json!({ "name": "Verse" })).unwrap();
    assert_eq!(s.undo_title(), Some("Add section"));
    let list = sections(&s);
    assert_eq!((list[0].name.as_str(), list[0].start, list[0].len), ("Verse", 2.0, 16.0));

    // Another one from the start, with no name: it stops where the first begins.
    s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    s.run("section.add", json!({})).unwrap();
    let list = sections(&s);
    assert_eq!((list[0].name.as_str(), list[0].start, list[0].len), ("Section 2", 0.0, 2.0));
    assert_eq!(list[1].name, "Verse", "kept in order of start");

    // Inside one that exists it is nested: it runs to where that one ends. A length asked
    // for is the length it gets, over whatever is there.
    s.run("section.add", json!({ "name": "Solo", "at_bar": 3 })).unwrap();
    let solo = sections(&s).into_iter().find(|m| m.name == "Solo").unwrap();
    assert_eq!((solo.start, solo.len), (4.0, 14.0));
    s.run("section.add", json!({ "name": "Part A", "at_bar": 1, "bars": 20 })).unwrap();
    let part = sections(&s).into_iter().find(|m| m.name == "Part A").unwrap();
    assert_eq!((part.start, part.len), (0.0, 40.0));
    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    s.run("section.add", json!({ "name": "Coda", "at_bar": 20, "bars": 2, "colour": "#102030" })).unwrap();
    let coda = sections(&s).pop().unwrap();
    assert_eq!((coda.colour, coda.len), (Some(Colour(0x10, 0x20, 0x30)), 4.0));
    assert!(matches!(s.run("section.add", json!({ "at_bar": 30, "bars": 1.5 })), Err(Error::Refused(_))));

    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(sections(&s).len(), 1);
}

#[test]
fn markers_and_sections_are_found_under_the_cursor() {
    let (mut s, intro, verse) = two_sections();
    s.run("cursor.set", json!({ "seconds": 5.0 })).unwrap();
    s.run("marker.add", json!({})).unwrap();
    let marker = sections(&s).into_iter().find(|m| m.is_marker()).unwrap();
    assert_eq!((marker.name.as_str(), marker.start), ("Marker 1", 5.0));

    // The marker is on the cursor, so it is the one that is renamed; the region is not.
    s.run("section.rename", json!({ "name": "Hook" })).unwrap();
    assert_eq!(section(&s, marker.id).name, "Hook");
    s.run("cursor.set", json!({ "seconds": 6.0 })).unwrap();
    s.run("section.rename", json!({ "name": "Opening" })).unwrap();
    assert_eq!(section(&s, intro).name, "Opening");
    s.run("section.set_colour", json!({ "id": verse.to_string(), "colour": "#ff0000" })).unwrap();
    assert_eq!(section(&s, verse).colour, Some(Colour(255, 0, 0)));
    s.run("section.set_colour", json!({ "id": verse.to_string(), "colour": "none" })).unwrap();
    assert_eq!(section(&s, verse).colour, None);

    assert!(matches!(s.run("section.rename", json!({ "name": " " })), Err(Error::Refused(_))));
    assert!(matches!(s.run("section.rename", json!({ "id": "nonsense", "name": "x" })), Err(Error::Refused(_))));
    s.run("cursor.set", json!({ "seconds": 40.0 })).unwrap();
    assert!(matches!(s.run("section.remove", Value::Null), Err(Error::Refused(_))), "nothing is under the cursor");
    s.run("section.remove", json!({ "id": verse.to_string() })).unwrap();
    s.run("cursor.set", json!({ "seconds": 6.0 })).unwrap();
    s.run("section.remove", Value::Null).unwrap();
    assert_eq!(sections(&s).iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Hook"]);
}

#[test]
fn a_section_is_moved_and_resized_over_its_neighbours_and_touches_no_audio() {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "h".into(), rate: 48_000, channels: 1, frames: 480_000 };
    let track = Track::new("Guitar");
    let item = Item::new(source.id, 1.0, 4.0, 0.0);
    let lane = track.lanes[0].id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.run("section.add", json!({ "name": "Intro", "bars": 4 })).unwrap();
    s.run("section.add", json!({ "name": "Verse", "at_bar": 7, "bars": 2 })).unwrap();
    let (intro, verse) = (sections(&s)[0].id, sections(&s)[1].id);
    let tracks_before = s.project().tracks.clone();

    // Intro is 0 to 8 s, Verse 12 to 16 s.
    s.run("section.move", json!({ "id": intro.to_string(), "start": 3.0 })).unwrap();
    assert_eq!((section(&s, intro).start, section(&s, intro).len), (3.0, 8.0));
    assert_eq!(s.undo_title(), Some("Move section"));
    s.run("section.move", json!({ "id": intro.to_string(), "start": 10.0 })).unwrap();
    assert_eq!((section(&s, intro).start, section(&s, intro).len), (10.0, 8.0), "over Verse: regions may overlap");
    s.run("section.move", json!({ "id": intro.to_string(), "start": 30.0 })).unwrap();
    assert_eq!(section(&s, intro).start, 30.0, "and past it");
    s.run("section.move", json!({ "id": intro.to_string(), "start": -5.0 })).unwrap();
    assert_eq!(section(&s, intro).start, 0.0, "only the start of the song stops it");

    s.run("section.resize", json!({ "id": verse.to_string(), "start": 5.0, "len": 20.0 })).unwrap();
    assert_eq!((section(&s, verse).start, section(&s, verse).len), (5.0, 20.0), "over Intro on the left");
    s.run("section.resize", json!({ "id": intro.to_string(), "start": 0.0, "len": 50.0 })).unwrap();
    assert_eq!(section(&s, intro).len, 50.0, "and Intro over all of Verse");
    s.run("section.resize", json!({ "id": verse.to_string(), "start": -4.0, "len": 10.0 })).unwrap();
    assert_eq!((section(&s, verse).start, section(&s, verse).len), (0.0, 6.0), "the end is kept, the start is not before 0");
    s.run("section.resize", json!({ "id": intro.to_string(), "start": 7.0, "len": -3.0 })).unwrap();
    assert!(section(&s, intro).len > 0.0, "a region never turns into a marker");

    s.run("marker.add", json!({})).unwrap();
    let marker = sections(&s).into_iter().find(|m| m.is_marker()).unwrap().id.to_string();
    s.run("section.move", json!({ "id": marker, "start": 13.0 })).unwrap();
    let resize = json!({ "id": marker, "start": 1.0, "len": 1.0 });
    assert!(matches!(s.run("section.resize", resize), Err(Error::Refused(_))));
    assert_eq!(s.project().tracks, tracks_before);
}

#[test]
fn regions_may_overlap_and_the_one_under_the_cursor_is_the_innermost() {
    let (mut s, intro, verse) = two_sections();
    // Intro is 0 to 8 s, Verse 8 to 16 s. Verse from 6 s lies over the end of Intro.
    let mut props = s.project().props.clone();
    props.sections[1].start = 6.0;
    props.sections.push(Section::new("Part A", 0.0, 20.0));
    props.sections.push(Section::new("Solo", 10.0, 2.0));
    s.edit("Overlap", |t| t.apply(Op::SetProject { props })).unwrap();
    assert_eq!(sections(&s).len(), 4);

    // With several under the cursor, an action without an id is for the one that starts
    // last, and of those the shortest.
    let under = |s: &mut Session, at: f64| {
        s.run("cursor.set", json!({ "seconds": at })).unwrap();
        s.run("section.set_colour", json!({ "colour": "#010203" })).unwrap();
        let found = sections(s).into_iter().find(|m| m.colour.is_some()).unwrap();
        s.run("edit.undo", Value::Null).unwrap();
        found.name
    };
    assert_eq!(under(&mut s, 1.0), "Intro", "it starts with Part A and is the shorter");
    assert_eq!(under(&mut s, 7.0), "Verse");
    assert_eq!(under(&mut s, 11.0), "Solo");
    assert_eq!(under(&mut s, 13.0), "Verse");
    assert_eq!(under(&mut s, 18.0), "Part A");
    assert_eq!((section(&s, intro).len, section(&s, verse).start), (8.0, 6.0));

    // Out of order is put in order, and a marker may sit inside a region.
    let mut props = s.project().props.clone();
    props.sections.reverse();
    props.sections.push(Section::new("In", 3.0, 0.0));
    s.edit("Reorder", |t| t.apply(Op::SetProject { props })).unwrap();
    let starts: Vec<f64> = sections(&s).iter().map(|m| m.start).collect();
    assert_eq!(starts, [0.0, 0.0, 3.0, 6.0, 10.0]);

    // A time that is no time is still refused.
    let mut props = s.project().props.clone();
    props.sections[0].len = -1.0;
    assert!(s.edit("Negative", |t| t.apply(Op::SetProject { props })).is_err());
}

#[test]
fn the_cursor_jumps_between_sections_and_markers() {
    let (mut s, _, _) = two_sections();
    s.run("cursor.set", json!({ "seconds": 5.0 })).unwrap();
    s.run("marker.add", json!({})).unwrap();
    s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    let mut stops = Vec::new();
    while s.enabled("cursor.next_section") {
        s.run("cursor.next_section", Value::Null).unwrap();
        stops.push(s.view().cursor);
    }
    assert_eq!(stops, [5.0, 8.0]);
    assert!(matches!(s.run("cursor.next_section", Value::Null), Err(Error::Disabled(_))));
    s.run("cursor.previous_section", Value::Null).unwrap();
    assert_eq!(s.view().cursor, 5.0);
    s.run("cursor.previous_section", Value::Null).unwrap();
    assert_eq!(s.view().cursor, 0.0);
    assert!(matches!(s.run("cursor.previous_section", Value::Null), Err(Error::Disabled(_))));
}

#[test]
fn a_tempo_change_keeps_sections_on_their_beats() {
    let (mut s, intro, verse) = two_sections();
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    s.run("marker.add", json!({})).unwrap();
    let before = s.project().clone();
    // Intro is beats 0 to 16 and Verse 16 to 32; at 60 bpm a beat is a second.
    s.run("tempo.set", json!({ "bpm": 60.0, "at_bar": 1 })).unwrap();
    assert_eq!(s.undo_title(), Some("Set tempo"));
    let marker = sections(&s).into_iter().find(|m| m.is_marker()).unwrap();
    assert_eq!((section(&s, intro).start, section(&s, intro).len), (0.0, 16.0));
    assert_eq!((section(&s, verse).start, section(&s, verse).len), (16.0, 16.0));
    assert!((marker.start - 6.0).abs() < 1e-9);
    s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(s.project(), &before, "one step takes back the map and the sections");

    // A change at bar 3 (beat 8) leaves what is before it and stretches what spans it.
    s.run("tempo.set", json!({ "bpm": 60.0, "at_bar": 3 })).unwrap();
    assert_eq!((section(&s, intro).start, section(&s, intro).len), (0.0, 12.0));
    assert_eq!((section(&s, verse).start, section(&s, verse).len), (12.0, 16.0));
}

#[test]
fn old_documents_have_no_sections_and_empty_ones_are_not_written() {
    let text = Project::new().to_json();
    assert!(!text.contains("sections"));
    assert!(Project::from_json(&text).unwrap().props.sections.is_empty());
    let (s, _, _) = two_sections();
    let text = s.project().to_json();
    assert!(text.contains("\"sections\""));
    assert_eq!(Project::from_json(&text).unwrap(), *s.project());
}

#[test]
fn section_actions_can_be_found_under_other_names() {
    let s = Session::new(Project::new());
    let ids = [
        "section.add",
        "marker.add",
        "section.rename",
        "section.set_colour",
        "section.remove",
        "section.move",
        "section.resize",
        "cursor.next_section",
        "cursor.previous_section",
    ];
    for id in ids {
        assert!(!s.action(id).unwrap().also.is_empty(), "{id}");
    }
}

#[test]
fn a_section_added_with_a_range_set_covers_exactly_the_range() {
    let (mut s, intro, _) = two_sections();
    s.view_mut().range = Some((17.3, 21.9));
    s.run("section.add", json!({ "name": "Bridge" })).unwrap();
    let bridge = sections(&s).pop().unwrap();
    assert_eq!((bridge.name.as_str(), bridge.start, bridge.len), ("Bridge", 17.3, 21.9 - 17.3));
    assert_eq!(s.undo_title(), Some("Add section"));

    // Over another section and inside one too; the range itself is left alone.
    s.view_mut().range = Some((15.0, 18.0));
    s.run("section.add", json!({ "name": "Across" })).unwrap();
    s.view_mut().range = Some((2.0, 3.0));
    s.run("section.add", json!({ "name": "Inside" })).unwrap();
    let spans: Vec<(String, f64, f64)> = sections(&s).into_iter().map(|m| (m.name, m.start, m.len)).collect();
    assert!(spans.contains(&("Across".into(), 15.0, 3.0)) && spans.contains(&("Inside".into(), 2.0, 1.0)), "{spans:?}");
    assert_eq!(s.view().range, Some((2.0, 3.0)));
    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();

    // A bar or a length given wins over the range.
    s.run("section.add", json!({ "name": "Coda", "at_bar": 20, "bars": 2 })).unwrap();
    let coda = sections(&s).pop().unwrap();
    assert_eq!((coda.start, coda.len), (38.0, 4.0));
    assert_eq!(section(&s, intro).len, 8.0);
}
