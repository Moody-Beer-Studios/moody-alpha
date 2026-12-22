use moody_core::{Error, Phase, Placement, Punch, Recorded, Session, add_recordings, placement};
use moody_model::*;
use serde_json::{Value, json};

struct Fixture {
    s: Session,
    /// On the first track: 1 s to 5 s of the timeline, showing the source from 2 s.
    item: ItemId,
    first: TrackId,
    second: TrackId,
}

/// Two tracks and one item from a 10 s source.
fn fixture() -> Fixture {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source = Source {
        id: SourceId::new(),
        path: "audio/take.wav".into(),
        hash: "h".into(),
        rate: 48_000,
        channels: 1,
        frames: 480_000,
    };
    let (first, second) = (Track::new("Guitar"), Track::new("Bass"));
    let (first_id, second_id, lane) = (first.id, second.id, first.lanes[0].id);
    let mut item = Item::new(source.id, 1.0, 4.0, 2.0);
    item.fade_in.len = 0.5;
    item.fade_out.len = 0.5;
    let item_id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: first })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: second })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    Fixture { s, item: item_id, first: first_id, second: second_id }
}

fn select(s: &mut Session, items: &[ItemId]) {
    s.view_mut().selection.items = items.iter().copied().collect();
}

fn items(s: &Session) -> Vec<Item> {
    s.project().all_tracks().into_iter().flat_map(|t| t.items().cloned()).collect()
}

fn item(s: &Session, id: ItemId) -> Item {
    s.project().item(id).unwrap().item.clone()
}

#[test]
fn action_ids_are_unique_and_well_formed() {
    let s = Session::new(Project::new());
    let mut ids: Vec<&str> = s.actions().iter().map(|a| a.id).collect();
    for a in s.actions() {
        assert!(a.id.split_once('.').is_some_and(|(group, name)| !group.is_empty() && !name.is_empty()), "{}", a.id);
        assert!(!a.title.is_empty() && !a.contexts.is_empty(), "{}", a.id);
    }
    ids.sort();
    let count = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

#[test]
fn split_is_one_undo_step_and_undo_restores_everything() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    let before = f.s.project().clone();
    let revision = f.s.revision();
    f.s.run("cursor.set", json!({ "seconds": 2.5 })).unwrap();
    assert_eq!(f.s.revision(), revision, "moving the cursor is not a document change");
    assert_eq!(f.s.undo_title(), Some("Set up"));

    f.s.run("item.split_at_cursor", Value::Null).unwrap();
    let after = f.s.project().clone();
    let halves = items(&f.s);
    assert_eq!(halves.len(), 2);
    assert_eq!((halves[0].start, halves[0].len, halves[0].offset().unwrap()), (1.0, 1.5, 2.0));
    assert_eq!((halves[1].start, halves[1].len, halves[1].offset().unwrap()), (2.5, 2.5, 3.5));
    assert_eq!(f.s.view().selection.items, [halves[1].id].into(), "only the later half stays selected");
    assert_eq!(f.s.undo_title(), Some("Split items at cursor"));

    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(f.s.project(), &before);
    assert_eq!(f.s.view().selection.items, [f.item].into());
    assert_eq!(f.s.view().cursor, 2.5, "undo leaves the cursor alone");
    assert_eq!(f.s.redo_title(), Some("Split items at cursor"));

    f.s.run("edit.redo", Value::Null).unwrap();
    assert_eq!(f.s.project(), &after);
    assert_eq!(f.s.view().selection.items, [halves[1].id].into());
    assert_eq!(f.s.revision(), revision + 3);
}

#[test]
fn split_without_a_selection_cuts_what_is_under_the_cursor() {
    let mut f = fixture();
    assert!(!f.s.enabled("item.split_at_cursor"), "the cursor is at 0, before the item");
    assert_eq!(f.s.run("item.split_at_cursor", Value::Null), Err(Error::Disabled("item.split_at_cursor")));
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("item.split_at_cursor", Value::Null).unwrap();
    assert_eq!(items(&f.s).len(), 2);
    assert!(f.s.view().selection.items.is_empty());
}

#[test]
fn a_new_edit_clears_redo() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_gain", json!({ "db": -6.0 })).unwrap();
    f.s.run("edit.undo", Value::Null).unwrap();
    assert!(f.s.enabled("edit.redo"));
    f.s.run("item.toggle_mute", Value::Null).unwrap();
    assert!(!f.s.enabled("edit.redo"));
    assert_eq!(f.s.run("edit.redo", Value::Null), Err(Error::Disabled("edit.redo")));
}

#[test]
fn an_action_that_changes_nothing_makes_no_undo_step() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_gain", json!({ "db": 0.0 })).unwrap();
    f.s.run("item.move_by", Value::Null).unwrap();
    f.s.run("item.move_by", json!({ "tracks": -1 })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Set up"));
}

#[test]
fn arguments_are_checked_and_defaults_filled() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    let args_error = |r: Result<(), Error>| matches!(r, Err(Error::Args { .. }));
    assert!(args_error(f.s.run("item.set_gain", Value::Null)), "db is required");
    assert!(args_error(f.s.run("item.set_gain", json!({ "db": "loud" }))));
    assert!(args_error(f.s.run("item.set_gain", json!({ "db": 1.0, "extra": 2 }))));
    assert!(args_error(f.s.run("item.set_gain", json!([1.0]))));
    assert_eq!(f.s.run("item.explode", Value::Null), Err(Error::UnknownAction("item.explode".into())));
    // "tracks" defaults to 0.
    f.s.run("item.move_by", json!({ "seconds": 2.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).start, 3.0);
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, f.first);
}

#[test]
fn move_stops_at_zero_and_at_the_last_track() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.move_by", json!({ "seconds": -30.0, "tracks": 5 })).unwrap();
    assert_eq!(item(&f.s, f.item).start, 0.0);
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, f.second);
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(item(&f.s, f.item).start, 1.0);
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, f.first);
}

#[test]
fn a_block_of_items_keeps_its_shape_when_it_hits_zero() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.duplicate", Value::Null).unwrap();
    let copy = *f.s.view().selection.items.first().unwrap();
    assert_ne!(copy, f.item);
    assert_eq!(item(&f.s, copy).start, 5.0, "the copy starts where the original ends");
    select(&mut f.s, &[f.item, copy]);
    f.s.run("item.move_by", json!({ "seconds": -3.0 })).unwrap();
    assert_eq!((item(&f.s, f.item).start, item(&f.s, copy).start), (0.0, 4.0));
}

#[test]
fn trim_and_slip_stay_inside_the_source() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    // The source has 2 s before the item's start but the timeline only has 1 s.
    f.s.run("item.trim_by", json!({ "start": -9.0, "end": 9.0 })).unwrap();
    let wide = item(&f.s, f.item);
    assert_eq!((wide.start, wide.offset().unwrap(), wide.end()), (0.0, 1.0, 9.0));

    f.s.run("cursor.set", json!({ "seconds": 4.0 })).unwrap();
    f.s.run("item.trim_end_to_cursor", Value::Null).unwrap();
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("item.trim_start_to_cursor", Value::Null).unwrap();
    let narrow = item(&f.s, f.item);
    assert_eq!((narrow.start, narrow.offset().unwrap(), narrow.len), (3.0, 4.0, 1.0));
    assert!(narrow.fade_in.len + narrow.fade_out.len <= narrow.len, "fades were shortened to fit");

    f.s.run("item.slip_by", json!({ "seconds": 1.5 })).unwrap();
    assert_eq!(item(&f.s, f.item).offset().unwrap(), 2.5);
    f.s.run("item.slip_by", json!({ "seconds": -100.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).offset().unwrap(), 9.0, "the last second of the source");
    assert_eq!(item(&f.s, f.item).start, 3.0);
}

#[test]
fn fades_cannot_overlap() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_fade_in", json!({ "seconds": 10.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.len, 3.5);
    f.s.run("item.set_fade_out", json!({ "seconds": 10.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_out.len, 0.5);
}

#[test]
fn a_failed_edit_rolls_back() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    let before = f.s.project().clone();
    let (revision, id) = (f.s.revision(), f.item);
    let result = f.s.edit("Half done", |t| {
        t.view.cursor = 99.0;
        t.view.selection.items.clear();
        t.apply(Op::RemoveItem(id))?;
        t.apply(Op::RemoveItem(id))
    });
    assert!(matches!(result, Err(Error::Model(_))));
    assert_eq!(f.s.project(), &before);
    assert_eq!(f.s.view().cursor, 0.0);
    assert_eq!(f.s.view().selection.items, [f.item].into());
    assert_eq!((f.s.revision(), f.s.undo_title()), (revision, Some("Set up")));
}

#[test]
fn tracks_are_added_below_the_selection_and_deleted_with_their_items() {
    let mut f = fixture();
    let before = f.s.project().clone();
    f.s.view_mut().selection.tracks = [f.first].into();
    select(&mut f.s, &[f.item]);
    f.s.run("track.add", Value::Null).unwrap();
    let names: Vec<String> = f.s.project().all_tracks().iter().map(|t| t.props.name.clone()).collect();
    assert_eq!(names, ["Guitar", "Track 3", "Bass"]);
    let added = *f.s.view().selection.tracks.first().unwrap();
    assert_eq!(f.s.view().selection.tracks.len(), 1);
    f.s.run("track.rename", json!({ "name": " Vocals " })).unwrap();
    assert_eq!(f.s.project().track(added).unwrap().props.name, "Vocals");
    assert!(matches!(f.s.run("track.rename", json!({ "name": "  " })), Err(Error::Refused(_))));

    f.s.view_mut().selection.tracks = [f.first, added].into();
    f.s.run("track.delete", Value::Null).unwrap();
    assert_eq!(f.s.project().all_tracks().len(), 1);
    assert!(items(&f.s).is_empty());
    assert!(f.s.view().selection.items.is_empty() && f.s.view().selection.tracks.is_empty(), "nothing dangling stays selected");

    for _ in 0..3 {
        f.s.run("edit.undo", Value::Null).unwrap();
    }
    assert_eq!(f.s.project(), &before);
}

#[test]
fn track_switches_toggle_together() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.first].into();
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    f.s.view_mut().selection.tracks = [f.first, f.second].into();
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(f.s.project().all_tracks().iter().all(|t| t.props.armed), "a mixed selection turns all on");
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(f.s.project().all_tracks().iter().all(|t| !t.props.armed));
    assert!(f.s.project().all_tracks().iter().all(|t| !t.props.mute && !t.props.solo));
}

#[test]
fn a_long_session_undoes_back_to_the_start_and_redoes_to_the_end() {
    let mut f = fixture();
    let start = f.s.project().clone();
    select(&mut f.s, &[f.item]);
    let script: &[(&str, Value)] = &[
        ("cursor.set", json!({ "seconds": 2.0 })),
        ("item.split_at_cursor", Value::Null),
        ("item.adjust_gain", json!({ "db": -3.0 })),
        ("item.duplicate", Value::Null),
        ("item.move_by", json!({ "seconds": 0.25, "tracks": 1 })),
        ("item.rename", json!({ "name": "Verse" })),
        ("track.add", json!({ "name": "Keys" })),
        ("track.toggle_solo", Value::Null),
        ("select.all_items", Value::Null),
        ("item.set_fade_in", json!({ "seconds": 0.1 })),
        ("cursor.move_by", json!({ "seconds": 1.0 })),
        ("item.trim_end_to_cursor", Value::Null),
        ("item.toggle_mute", Value::Null),
        ("track.delete", Value::Null),
        ("item.delete", Value::Null),
    ];
    let mut states = vec![start.clone()];
    for (id, args) in script {
        f.s.run(id, args.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        if f.s.project() != states.last().unwrap() {
            states.push(f.s.project().clone());
        }
    }
    assert!(states.len() > 10, "most of the script changed the document");
    assert!(items(&f.s).is_empty());
    for state in states.iter().rev().skip(1) {
        f.s.run("edit.undo", Value::Null).unwrap();
        assert_eq!(f.s.project(), state);
    }
    assert_eq!(f.s.project(), &start);
    for state in states.iter().skip(1) {
        f.s.run("edit.redo", Value::Null).unwrap();
        assert_eq!(f.s.project(), state);
    }
    // The document survives the file format at every point of its history.
    for state in &states {
        assert_eq!(&Project::from_json(&state.to_json()).unwrap(), state);
    }
}

#[test]
fn a_drag_is_previewed_live_and_ends_as_one_undo_step() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_gain", json!({ "db": -3.0 })).unwrap();
    f.s.run("edit.undo", Value::Null).unwrap();
    let before = f.s.project().clone();

    // Every call describes the whole drag so far, from where it began.
    for seconds in [0.5, 1.0, 2.5] {
        f.s.preview("item.move_by", json!({ "seconds": seconds })).unwrap();
        assert_eq!(item(&f.s, f.item).start, 1.0 + seconds);
    }
    // Back at the start, nothing has changed, and what could be redone still can.
    f.s.preview("item.move_by", json!({ "seconds": 0.0 })).unwrap();
    assert_eq!(f.s.project(), &before);
    f.s.commit_preview();
    assert_eq!((f.s.undo_title(), f.s.redo_title()), (Some("Set up"), Some("Set item gain")));

    f.s.preview("item.move_by", json!({ "seconds": 1.0 })).unwrap();
    f.s.preview("item.move_by", json!({ "seconds": 2.0, "tracks": 1 })).unwrap();
    f.s.commit_preview();
    assert_eq!(item(&f.s, f.item).start, 3.0);
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, f.second);
    assert_eq!(f.s.undo_title(), Some("Move items"));
    assert!(!f.s.enabled("edit.redo"));
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(f.s.project(), &before);
    assert_eq!(f.s.undo_title(), Some("Set up"), "the whole drag was one step");
}

#[test]
fn a_cancelled_drag_leaves_no_trace() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_gain", json!({ "db": -3.0 })).unwrap();
    f.s.run("edit.undo", Value::Null).unwrap();
    let before = f.s.project().clone();
    f.s.preview("item.trim_by", json!({ "start": 1.0 })).unwrap();
    f.s.preview("item.trim_by", json!({ "start": 2.0 })).unwrap();
    assert!(f.s.previewing());
    f.s.cancel_preview();
    assert_eq!(f.s.project(), &before);
    assert_eq!((f.s.undo_title(), f.s.redo_title()), (Some("Set up"), Some("Set item gain")));
    assert!(matches!(f.s.preview("edit.undo", Value::Null), Err(Error::Refused(_))));

    // Any other action ends a drag that was left open, keeping what it did.
    f.s.preview("item.move_by", json!({ "seconds": 1.0 })).unwrap();
    f.s.run("item.toggle_mute", Value::Null).unwrap();
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(item(&f.s, f.item).start, 2.0);
}

#[test]
fn the_cursor_moves_by_bars_and_split_takes_a_time() {
    let mut f = fixture();
    // 120 bpm in 4/4: a bar is 2 s.
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("cursor.move_by_bars", json!({ "bars": -1 })).unwrap();
    assert_eq!(f.s.view().cursor, 2.0);
    f.s.run("cursor.move_by_bars", json!({ "bars": -1 })).unwrap();
    assert_eq!(f.s.view().cursor, 0.0);
    f.s.run("cursor.move_by_bars", json!({ "bars": -4 })).unwrap();
    assert_eq!(f.s.view().cursor, 0.0);
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("cursor.move_by_bars", json!({ "bars": 4 })).unwrap();
    assert_eq!(f.s.view().cursor, 10.0);

    // While playing the cursor is always a little past the bar line it was sent to.
    f.s.run("cursor.set", json!({ "seconds": 6.2 })).unwrap();
    f.s.run("cursor.move_by_bars", json!({ "bars": -1, "grace": 0.5 })).unwrap();
    assert_eq!(f.s.view().cursor, 4.0);
    f.s.run("cursor.set", json!({ "seconds": 6.7 })).unwrap();
    f.s.run("cursor.move_by_bars", json!({ "bars": -1, "grace": 0.5 })).unwrap();
    assert_eq!(f.s.view().cursor, 6.0);
    // The grace is never more than half a bar.
    f.s.run("cursor.set", json!({ "seconds": 7.5 })).unwrap();
    f.s.run("cursor.move_by_bars", json!({ "bars": -1, "grace": 60.0 })).unwrap();
    assert_eq!(f.s.view().cursor, 6.0);
    f.s.run("cursor.set", json!({ "seconds": 10.0 })).unwrap();

    select(&mut f.s, &[f.item]);
    f.s.run("item.split_at", json!({ "seconds": 4.25 })).unwrap();
    let starts: Vec<f64> = items(&f.s).iter().map(|i| i.start).collect();
    assert_eq!(starts, [1.0, 4.25]);
    assert_eq!(f.s.view().cursor, 10.0);
}

#[test]
fn the_cursor_goes_to_a_bar_or_a_beat_of_one() {
    let mut f = fixture();
    let to = |f: &mut Fixture, bar: &str| f.s.run("cursor.to_bar", json!({ "bar": bar })).map(|()| f.s.view().cursor);
    // 120 bpm in 4/4: a bar is 2 s, a beat half of one.
    assert_eq!(to(&mut f, "17").unwrap(), 32.0);
    assert_eq!(to(&mut f, "1").unwrap(), 0.0);
    assert_eq!(to(&mut f, "3.2").unwrap(), 4.5);
    assert_eq!(to(&mut f, " 3 4 ").unwrap(), 5.5);
    assert_eq!(to(&mut f, "3:1").unwrap(), 4.0);

    // In 6/8 a beat is an eighth.
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 6, "beat_unit": 8, "at_bar": 3 })).unwrap();
    assert_eq!(to(&mut f, "3.4").unwrap(), 4.75);
    assert_eq!(to(&mut f, "4").unwrap(), 5.5);
    for wrong in ["3.7", "0", "2.0", "x", "1.2.3", "", "-1"] {
        assert!(matches!(to(&mut f, wrong), Err(Error::Refused(_))), "{wrong:?}");
    }
    assert_eq!(f.s.view().cursor, 5.5);
}

#[test]
fn recordings_become_items_in_one_undo_step() {
    let mut f = fixture();
    let before = f.s.project().clone();
    let take = |track, file_start: f64| Recorded {
        track,
        source: Source {
            id: SourceId::new(),
            path: "audio/new.wav".into(),
            hash: "n".into(),
            rate: 44_100,
            channels: 1,
            frames: 88_200,
        },
        file_start,
        from: 8.0,
        until: 100.0,
    };
    // The first file starts a little before the moment recording was asked for, the second after.
    let added = add_recordings(&mut f.s, vec![take(f.first, 7.9), take(f.second, 8.25)]).unwrap();
    let (a, b) = (f.s.project().item(added[0]).unwrap().item.clone(), f.s.project().item(added[1]).unwrap().item.clone());
    assert_eq!(a.start, 8.0);
    assert!((a.offset().unwrap() - 0.1).abs() < 1e-12 && (a.len - 1.9).abs() < 1e-12, "{a:?}");
    assert_eq!((b.start, b.offset().unwrap(), b.len), (8.25, 0.0, 2.0));
    assert_eq!(f.s.project().sources.len(), 3);
    assert!(f.s.view().selection.items.contains(&added[0]) && f.s.view().selection.items.contains(&added[1]));
    assert_eq!(f.s.undo_title(), Some("Record"));
    assert!(f.s.undo());
    assert_eq!(f.s.project(), &before);

    // A recording with nothing in it leaves no undo step.
    let mut empty = take(f.first, 8.0);
    empty.source.frames = 0;
    assert!(add_recordings(&mut f.s, vec![empty]).is_err());
    assert_eq!(f.s.project(), &before);
    assert_ne!(f.s.undo_title(), Some("Record"));
}

#[test]
fn tracks_take_an_input() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("track.set_input", json!({ "first": 3, "count": 2 })).unwrap();
    assert_eq!(f.s.project().track(f.second).unwrap().props.input, Some(Input { first: 3, count: 2 }));
    assert_eq!(f.s.project().track(f.first).unwrap().props.input, None);
    assert!(f.s.run("track.set_input", json!({ "first": 0 })).is_err());
}

#[test]
fn a_track_given_no_input_is_disarmed_and_cannot_be_armed_until_it_has_one_again() {
    let mut f = fixture();
    let props = |s: &Session, id| s.project().track(id).unwrap().props.clone();
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("track.set_input", json!({ "first": 3, "count": 2 })).unwrap();
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    f.s.run("track.toggle_monitor", Value::Null).unwrap();
    assert!(props(&f.s, f.second).armed && props(&f.s, f.second).monitor);

    // No input disarms it and stops its monitor, in one step; the input it had is kept.
    f.s.run("track.set_no_input", Value::Null).unwrap();
    let now = props(&f.s, f.second);
    assert!(now.no_input && !now.armed && !now.monitor);
    assert_eq!(now.input, Some(Input { first: 3, count: 2 }));
    assert_eq!(f.s.undo_title(), Some("Give tracks no input"));

    // Its R, an action that names it and the selection's arming are all refused, in words.
    let undo = f.s.undo_title().map(str::to_string);
    let Err(Error::Refused(why)) = f.s.run("track.toggle_arm", Value::Null) else { panic!("arming it was not refused") };
    assert_eq!(why, "“Bass” has no input: give it one to record on it");
    let named = json!({ "track": f.second.to_string() });
    assert!(matches!(f.s.run("track.toggle_arm", named), Err(Error::Refused(_))));
    f.s.run("track.set_arm", json!({ "on": true, "tracks": f.second.to_string() })).unwrap();
    assert!(!f.s.set_armed(&[(f.second, true)]));
    assert!(!props(&f.s, f.second).armed);
    assert_eq!(f.s.undo_title().map(str::to_string), undo);

    // With others it is passed over, and does not count towards "all on".
    f.s.view_mut().selection.tracks = [f.first, f.second].into();
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(props(&f.s, f.first).armed && !props(&f.s, f.second).armed);
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(!props(&f.s, f.first).armed);

    // It is saved with the project, and a project from before it reads as it did.
    let text = f.s.project().to_json();
    assert!(text.contains("\"no_input\": true"), "{text}");
    assert_eq!(text.matches("no_input").count(), 1, "written only where it is on");
    assert!(moody_model::Project::from_json(&text).unwrap().track(f.second).unwrap().props.no_input);

    // An input gives it its R back: armed again, it records from that input.
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("track.set_input", json!({ "first": 1 })).unwrap();
    assert!(!props(&f.s, f.second).no_input);
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(props(&f.s, f.second).armed);
    // So does a MIDI input.
    f.s.run("track.set_no_input", Value::Null).unwrap();
    f.s.run("track.set_midi_input", json!({ "port": "Keys" })).unwrap();
    assert!(!props(&f.s, f.second).no_input && props(&f.s, f.second).midi_in.is_some());
}

#[test]
fn glue_is_the_reverse_of_split() {
    let mut f = fixture();
    let whole = f.s.project().item(f.item).unwrap().item.clone();
    f.s.view_mut().selection.items = [f.item].into();
    f.s.run("item.split_at", json!({ "seconds": 2.0 })).unwrap();
    f.s.run("item.split_at", json!({ "seconds": 3.5 })).unwrap();
    let pieces: Vec<Item> = f.s.project().track(f.first).unwrap().items().cloned().collect();
    assert_eq!(pieces.len(), 3);

    // All three selected: one item again, exactly as it was, fades and all.
    f.s.view_mut().selection.items = pieces.iter().map(|i| i.id).collect();
    f.s.run("item.glue", Value::Null).unwrap();
    let items: Vec<Item> = f.s.project().track(f.first).unwrap().items().cloned().collect();
    assert_eq!(items, [whole]);
    assert_eq!(f.s.view().selection.items, [f.item].into());
    assert!(f.s.undo());

    // Two of three selected: only the seam between them goes.
    f.s.view_mut().selection.items = [pieces[1].id, pieces[2].id].into();
    f.s.run("item.glue", Value::Null).unwrap();
    let starts: Vec<f64> = f.s.project().track(f.first).unwrap().items().map(|i| i.start).collect();
    assert_eq!(starts, [1.0, 2.0]);
    assert!(f.s.undo());

    // One selected: it joins the pieces on both sides.
    f.s.view_mut().selection.items = [pieces[1].id].into();
    f.s.run("item.glue", Value::Null).unwrap();
    assert_eq!(f.s.project().track(f.first).unwrap().items().count(), 1);
    assert!(f.s.undo());

    // Pieces that no longer sit together, or differ in level, are left alone.
    f.s.view_mut().selection.items = [pieces[2].id].into();
    f.s.run("item.move_by", json!({ "seconds": 0.5 })).unwrap();
    f.s.run("select.all_items", Value::Null).unwrap();
    f.s.view_mut().selection.items = [pieces[1].id, pieces[2].id].into();
    let before = f.s.project().clone();
    assert!(matches!(f.s.run("item.glue", Value::Null), Err(Error::Refused(_))));
    assert_eq!(f.s.project(), &before);
    f.s.view_mut().selection.items = [pieces[0].id].into();
    f.s.run("item.set_gain", json!({ "db": -6.0 })).unwrap();
    f.s.view_mut().selection.items = [pieces[0].id, pieces[1].id].into();
    assert!(matches!(f.s.run("item.glue", Value::Null), Err(Error::Refused(_))));
}

#[test]
fn actions_can_be_found_under_other_names() {
    let session = Session::new(Project::new());
    assert!(session.action("track.add").unwrap().also.contains("new track"));
    assert!(session.action("item.duplicate").unwrap().also.contains("copy"));
    assert!(session.action("click.toggle").unwrap().also.contains("metronome"));
    for id in [
        "track.duplicate",
        "track.duplicate_empty",
        "track.set_colour",
        "track.move",
        "track.move_into",
        "track.move_out",
        "track.move_to",
        "track.toggle_folded",
        "item.duplicate_to",
        "click.set_pattern",
        "click.spread_bar",
        "click.reset_pitches",
    ] {
        assert!(!session.action(id).unwrap().also.is_empty(), "{id}");
    }
}

fn names(s: &Session) -> Vec<String> {
    let project = s.project();
    project.tracks_flat().iter().map(|(t, _)| t.props.name.clone()).collect()
}

fn select_tracks(s: &mut Session, tracks: &[TrackId]) {
    s.view_mut().selection.tracks = tracks.iter().copied().collect();
}

#[test]
fn duplicating_a_track_copies_it_below_with_fresh_ids_in_one_step() {
    let mut f = fixture();
    let child = Track::new("Double");
    let lane = child.lanes[0].id;
    let source = f.s.project().item(f.item).unwrap().item.source().unwrap();
    f.s.edit("Child", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(f.first), index: 0 }, track: child })?;
        t.apply(Op::InsertItem { lane, item: Item::new(source, 0.0, 1.0, 0.0) })
    })
    .unwrap();
    f.s.view_mut().selection.items = [f.item].into();
    select_tracks(&mut f.s, &[f.first]);
    f.s.run("track.set_colour", json!({ "colour": "#336699" })).unwrap();
    let before = f.s.project().clone();

    f.s.run("track.duplicate", Value::Null).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Double", "Guitar", "Double", "Bass"]);
    assert_eq!(f.s.undo_title(), Some("Duplicate tracks"));
    let tracks = f.s.project().all_tracks();
    let copy = tracks[2];
    assert_eq!(f.s.view().selection.tracks, [copy.id].into());
    assert!(f.s.view().selection.items.is_empty());
    assert_eq!(copy.props.colour, f.s.project().track(f.first).unwrap().props.colour);
    assert_eq!(copy.items().count(), 1);
    assert_eq!(copy.children[0].items().count(), 1);
    let mut ids: Vec<String> = tracks.iter().flat_map(|t| t.lanes.iter().map(|l| l.id.to_string())).collect();
    ids.extend(tracks.iter().map(|t| t.id.to_string()));
    ids.extend(tracks.iter().flat_map(|t| t.items().map(|i| i.id.to_string())));
    let count = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), count, "every id of the copy is new");

    f.s.undo();
    assert_eq!(f.s.project(), &before);
}

#[test]
fn duplicating_without_content_keeps_the_settings_and_drops_items_and_arming() {
    let mut f = fixture();
    select_tracks(&mut f.s, &[f.first]);
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    f.s.run("track.set_gain", json!({ "db": -3.0 })).unwrap();
    f.s.run("track.set_input", json!({ "first": 2 })).unwrap();
    f.s.run("track.duplicate_empty", Value::Null).unwrap();
    let tracks = f.s.project().all_tracks();
    let (original, copy) = (tracks[0], tracks[1]);
    assert_eq!(f.s.undo_title(), Some("Duplicate track without content"));
    assert_eq!(copy.items().count(), 0);
    assert_eq!(original.items().count(), 1);
    assert_eq!((copy.props.name.as_str(), copy.props.gain_db, copy.props.input), ("Guitar", -3.0, original.props.input));
    assert!(original.props.armed && !copy.props.armed);
    assert_eq!(f.s.view().selection.tracks, [copy.id].into());
}

#[test]
fn duplicating_a_selected_child_with_its_parent_copies_it_once() {
    let mut f = fixture();
    let child = Track::new("Double");
    let child_id = child.id;
    f.s.edit("Child", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(f.first), index: 0 }, track: child })
    })
    .unwrap();
    select_tracks(&mut f.s, &[f.first, child_id, f.second]);
    f.s.run("track.duplicate_empty", Value::Null).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Double", "Guitar", "Double", "Bass", "Bass"]);
    assert_eq!(f.s.view().selection.tracks.len(), 2);
}

#[test]
fn tracks_are_renamed_and_coloured_together() {
    let mut f = fixture();
    select_tracks(&mut f.s, &[f.first, f.second]);
    f.s.run("track.rename", json!({ "name": "  Pad " })).unwrap();
    assert_eq!(names(&f.s), ["Pad", "Pad"]);
    assert!(matches!(f.s.run("track.rename", json!({ "name": " " })), Err(Error::Refused(_))));

    f.s.run("track.set_colour", json!({ "colour": "#ff8000" })).unwrap();
    assert!(f.s.project().all_tracks().iter().all(|t| t.props.colour == Some(Colour(255, 128, 0))));
    assert_eq!(f.s.undo_title(), Some("Set track colour"));
    for bad in ["red", "#12345", "#gggggg", "ff8000"] {
        assert!(matches!(f.s.run("track.set_colour", json!({ "colour": bad })), Err(Error::Refused(_))), "{bad}");
    }
    f.s.run("track.set_colour", json!({ "colour": "none" })).unwrap();
    assert!(f.s.project().all_tracks().iter().all(|t| t.props.colour.is_none()));
}

#[test]
fn tracks_move_among_their_siblings_and_stop_at_the_ends() {
    let mut f = fixture();
    let third = Track::new("Keys");
    let root = Parent::Root;
    f.s.edit("Third", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: third })).unwrap();

    // Two selected together move as a block.
    select_tracks(&mut f.s, &[f.first, f.second]);
    f.s.run("track.move", json!({ "by": 1 })).unwrap();
    assert_eq!(names(&f.s), ["Keys", "Guitar", "Bass"]);
    f.s.run("track.move", json!({ "by": 1 })).unwrap();
    assert_eq!(names(&f.s), ["Keys", "Guitar", "Bass"], "already at the bottom");

    let revision = f.s.revision();
    select_tracks(&mut f.s, &[f.first]);
    f.s.run("track.move", json!({ "by": -5 })).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Keys", "Bass"]);
    assert_eq!(f.s.undo_title(), Some("Move tracks"));
    assert_eq!(f.s.project().track(f.first).unwrap().items().count(), 1, "items travel with the track");
    f.s.run("track.move", json!({ "by": -1 })).unwrap();
    assert_eq!(f.s.revision(), revision + 1, "at the top nothing changes");
}

#[test]
fn tracks_move_within_their_parent_only() {
    let mut f = fixture();
    let (a, b) = (Track::new("A"), Track::new("B"));
    let a_id = a.id;
    f.s.edit("Children", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(f.first), index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(f.first), index: 1 }, track: b })
    })
    .unwrap();
    select_tracks(&mut f.s, &[a_id]);
    f.s.run("track.move", json!({ "by": 9 })).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "B", "A", "Bass"]);
    // Each parent's group moves on its own.
    select_tracks(&mut f.s, &[a_id, f.second]);
    f.s.run("track.move", json!({ "by": -1 })).unwrap();
    assert_eq!(names(&f.s), ["Bass", "Guitar", "A", "B"]);
}

#[test]
fn edits_to_selected_tracks_apply_to_all_of_them() {
    let mut f = fixture();
    select_tracks(&mut f.s, &[f.first, f.second]);
    f.s.run("track.toggle_mute", Value::Null).unwrap();
    f.s.run("track.toggle_solo", Value::Null).unwrap();
    f.s.run("track.set_gain", json!({ "db": -4.0 })).unwrap();
    f.s.run("track.set_input", json!({ "first": 3, "count": 2 })).unwrap();
    for t in f.s.project().all_tracks() {
        assert!(t.props.mute && t.props.solo && t.props.gain_db == -4.0, "{}", t.props.name);
        assert_eq!(t.props.input, Some(Input { first: 3, count: 2 }));
    }
    f.s.run("track.delete", Value::Null).unwrap();
    assert!(f.s.project().all_tracks().is_empty());
}

#[test]
fn duplicate_to_copies_items_as_a_block_and_leaves_the_originals() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.duplicate_to", json!({ "seconds": 10.0, "tracks": 1 })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Duplicate items"));
    assert_eq!(item(&f.s, f.item).start, 1.0);
    let tracks = f.s.project().all_tracks();
    assert_eq!(tracks[0].items().count(), 1);
    let copy = tracks[1].items().next().unwrap().clone();
    assert_eq!((copy.start, copy.len, copy.offset().unwrap()), (11.0, 4.0, 2.0));
    assert_ne!(copy.id, f.item);
    assert_eq!(f.s.view().selection.items, [copy.id].into());
    // Held back at zero and at the last track, like a move.
    f.s.run("item.duplicate_to", json!({ "seconds": -50.0, "tracks": 9 })).unwrap();
    let starts: Vec<f64> = f.s.project().all_tracks()[1].items().map(|i| i.start).collect();
    assert_eq!(starts.iter().copied().fold(f64::INFINITY, f64::min), 0.0);
}

#[test]
fn a_duplicate_drag_is_previewed_and_ends_as_one_undo_step() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    let before = f.s.project().clone();
    for seconds in [1.0, 2.0, 3.0] {
        f.s.preview("item.duplicate_to", json!({ "seconds": seconds })).unwrap();
        // The copy lands over the item it was made from, which is cut there and muted.
        let copies = items(&f.s).iter().filter(|i| i.len == 4.0 && !i.mute).count();
        assert_eq!((copies, items(&f.s).len()), (1, 3), "one copy at a time");
    }
    f.s.commit_preview();
    assert_eq!(f.s.undo_title(), Some("Duplicate items"));
    f.s.undo();
    assert_eq!(f.s.project(), &before);
    assert_eq!(f.s.undo_title(), Some("Set up"));
    assert_eq!(f.s.view().selection.items, [f.item].into());
}

fn tempo(s: &Session) -> TempoMap {
    s.project().props.tempo.clone()
}

/// Two more items on the first track, both at the start of bar 3 (4 s at 120 bpm): one
/// musical, one absolute. Returns their ids.
fn on_bar_3(f: &mut Fixture) -> (ItemId, ItemId) {
    let placed = f.s.project().item(f.item).unwrap();
    let (lane, source) = (placed.lane.id, placed.item.source().unwrap());
    let musical = Item::new(source, 4.0, 1.0, 0.5);
    let mut absolute = Item::new(source, 4.0, 1.0, 0.5);
    absolute.timebase = Timebase::Absolute;
    let ids = (musical.id, absolute.id);
    f.s.edit("Add", |t| {
        t.apply(Op::InsertItem { lane, item: musical })?;
        t.apply(Op::InsertItem { lane, item: absolute })
    })
    .unwrap();
    ids
}

#[test]
fn a_tempo_change_keeps_musical_items_on_their_beat_and_absolute_ones_at_their_time() {
    let mut f = fixture();
    let (musical, absolute) = on_bar_3(&mut f);
    let before = f.s.project().clone();

    f.s.run("tempo.set", json!({ "bpm": 90.0, "at_bar": 1 })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Set tempo"));
    let map = tempo(&f.s);
    assert_eq!(map.points(), [TempoPoint::new(0.0, 90.0, false)]);
    // Bar 3 starts at beat 8, which at 90 bpm is 16/3 s.
    let moved = item(&f.s, musical);
    assert!((moved.start - 16.0 / 3.0).abs() < 1e-9);
    assert!((map.bar_at_secs(moved.start) - 2.0).abs() < 1e-9);
    assert_eq!((moved.len, moved.offset().unwrap()), (1.0, 0.5), "the audio is not stretched");
    assert_eq!(item(&f.s, absolute).start, 4.0);
    // The fixture's item started on beat 2.
    assert!((item(&f.s, f.item).start - 4.0 / 3.0).abs() < 1e-9);

    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(f.s.project(), &before, "one step takes back the map and every item it moved");
    f.s.run("edit.redo", Value::Null).unwrap();
    assert!((item(&f.s, musical).start - 16.0 / 3.0).abs() < 1e-9);
}

#[test]
fn a_tempo_change_later_on_moves_only_what_comes_after_it() {
    let mut f = fixture();
    let (musical, absolute) = on_bar_3(&mut f);
    // Standing in bar 2, the change goes at its start: beat 4, 2 s.
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("tempo.set", json!({ "bpm": 60.0 })).unwrap();
    assert_eq!(tempo(&f.s).points()[1], TempoPoint::new(4.0, 60.0, false));
    assert_eq!(item(&f.s, f.item).start, 1.0);
    assert_eq!(item(&f.s, musical).start, 6.0);
    assert_eq!(item(&f.s, absolute).start, 4.0);

    // Ramping up to 60 instead: 120 → 60 over 4 beats takes 4·ln 2 s.
    f.s.run("tempo.set", json!({ "bpm": 120.0, "at_bar": 1, "ramp": true })).unwrap();
    assert!((item(&f.s, musical).start - (4.0 * 2f64.ln() + 4.0)).abs() < 1e-9);

    // Taking the change out puts everything back where it was at 120.
    f.s.run("tempo.remove_point", json!({ "at_bar": 2 })).unwrap();
    assert!((item(&f.s, musical).start - 4.0).abs() < 1e-9);
    assert_eq!(tempo(&f.s).points().len(), 1);
    assert!(matches!(f.s.run("tempo.remove_point", json!({ "at_bar": 1 })), Err(Error::Refused(_))));
    assert!(matches!(f.s.run("tempo.remove_point", json!({ "at_bar": 7 })), Err(Error::Refused(_))));
    assert!(matches!(f.s.run("tempo.set", json!({ "bpm": 1000.0 })), Err(Error::Refused(_))));
    assert!(matches!(f.s.run("tempo.set", json!({ "bpm": 90.0, "at_bar": 1.5 })), Err(Error::Refused(_))));
}

#[test]
fn signatures_change_the_length_of_bars_and_the_cursor_follows() {
    let mut f = fixture();
    let (musical, _) = on_bar_3(&mut f);
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 6, "beat_unit": 8, "at_bar": 2 })).unwrap();
    assert_eq!(tempo(&f.s).signatures().len(), 2);
    // Beats stay where they are; only the bar lines move.
    assert_eq!(item(&f.s, musical).start, 4.0);
    // 4/4, then bars of three quarter notes: 0, 2, 3.5, 5 s.
    f.s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    let mut stops = Vec::new();
    for _ in 0..3 {
        f.s.run("cursor.move_by_bars", json!({ "bars": 1 })).unwrap();
        stops.push(f.s.view().cursor);
    }
    assert_eq!(stops, [2.0, 3.5, 5.0]);
    f.s.run("cursor.move_by_bars", json!({ "bars": -2 })).unwrap();
    assert_eq!(f.s.view().cursor, 2.0);

    assert!(matches!(f.s.run("tempo.set_signature", json!({ "beats_per_bar": 4, "beat_unit": 3 })), Err(Error::Refused(_))));
    assert!(matches!(f.s.run("tempo.remove_signature", json!({ "at_bar": 1 })), Err(Error::Refused(_))));
    f.s.run("tempo.remove_signature", json!({ "at_bar": 2 })).unwrap();
    assert_eq!(tempo(&f.s), TempoMap::default());
}

#[test]
fn a_signature_moves_to_a_free_bar_and_not_onto_another() {
    let mut f = fixture();
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 3, "beat_unit": 4, "at_bar": 2 })).unwrap();
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 5, "beat_unit": 4, "at_bar": 4 })).unwrap();
    f.s.run("tempo.move_signature", json!({ "from_bar": 2, "to_bar": 3 })).unwrap();
    let bars = |s: &Session| tempo(s).signatures().iter().map(|s| (s.bar, s.beats_per_bar)).collect::<Vec<_>>();
    assert_eq!(bars(&f.s), [(0, 4), (2, 3), (3, 5)]);
    assert!(f.s.undo());
    assert_eq!(bars(&f.s), [(0, 4), (1, 3), (3, 5)]);
    for (from, to) in [(2, 4), (1, 3), (3, 3), (2, 0)] {
        let moved = f.s.run("tempo.move_signature", json!({ "from_bar": from, "to_bar": to }));
        assert!(matches!(moved, Err(Error::Refused(_))), "{from} to {to}");
    }
}

#[test]
fn items_can_be_made_absolute_and_musical_again() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    assert_eq!(item(&f.s, f.item).timebase, Timebase::Musical);
    f.s.run("item.set_timebase", json!({ "timebase": "absolute" })).unwrap();
    assert_eq!(item(&f.s, f.item).timebase, Timebase::Absolute);
    f.s.run("tempo.set", json!({ "bpm": 60.0, "at_bar": 1 })).unwrap();
    assert_eq!(item(&f.s, f.item).start, 1.0);
    f.s.run("item.set_timebase", json!({ "timebase": "musical" })).unwrap();
    assert!(matches!(f.s.run("item.set_timebase", json!({ "timebase": "both" })), Err(Error::Refused(_))));
    assert_eq!(item(&f.s, f.item).timebase, Timebase::Musical);
}

fn click_track(s: &Session) -> Option<&Track> {
    s.project().tracks_flat().into_iter().map(|(t, _)| t).find(|t| t.is_click())
}

#[test]
fn click_toggle_adds_a_click_track_at_the_top_and_then_mutes_it() {
    let mut f = fixture();
    assert!(click_track(&f.s).is_none(), "a track without items is no click track");
    f.s.run("click.toggle", Value::Null).unwrap();
    assert_eq!(f.s.undo_title(), Some("Click on or off"));
    let track = click_track(&f.s).unwrap().clone();
    assert_eq!(f.s.project().tracks[0].id, track.id);
    assert_eq!(track.props.name, "Click");
    let region = track.items().next().unwrap();
    // 64 bars at 120 bpm in 4/4 is 128 s, past the song's end at 5 s.
    assert_eq!((region.start, region.len), (0.0, 128.0));
    assert_eq!(region.click_pattern(), Some(&ClickPattern::default()));

    f.s.run("click.toggle", Value::Null).unwrap();
    assert!(click_track(&f.s).unwrap().props.mute);
    f.s.run("click.toggle", Value::Null).unwrap();
    assert!(!click_track(&f.s).unwrap().props.mute);
    assert_eq!(f.s.project().tracks.len(), 3, "it is still the one click track");

    // A song longer than 64 bars gets a click to its end, rounded up to the bar.
    let mut long = fixture();
    select(&mut long.s, &[long.item]);
    long.s.run("item.move_by", json!({ "seconds": 200.0 })).unwrap();
    long.s.run("click.toggle", Value::Null).unwrap();
    assert_eq!(click_track(&long.s).unwrap().items().next().unwrap().len, 206.0);
}

#[test]
fn a_tracks_monitor_is_switched_only_while_it_is_armed_and_goes_off_when_it_is_disarmed() {
    let mut f = fixture();
    let on = |s: &Session, id| (s.project().track(id).unwrap().props.armed, s.project().track(id).unwrap().props.monitor);
    let (first, second) = (f.first.to_string(), f.second.to_string());
    f.s.view_mut().selection.tracks = [f.first].into();

    // Not armed, it has no input to hear.
    let before = f.s.project().clone();
    let Err(Error::Refused(why)) = f.s.run("track.toggle_monitor", Value::Null) else { panic!("not refused") };
    assert_eq!(why, "“Guitar” is not armed: arm it to monitor its input");
    assert!(matches!(f.s.run("track.set_monitor", json!({ "on": true, "tracks": second })), Err(Error::Refused(_))));
    assert_eq!(*f.s.project(), before);
    assert!(!f.s.project().to_json().contains("\"monitor\""), "off, it is not written");

    // Armed: one undo step each way, the selected tracks or a named one.
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    f.s.run("track.toggle_monitor", Value::Null).unwrap();
    assert_eq!(f.s.undo_title(), Some("Monitor tracks' input or stop"));
    assert_eq!((on(&f.s, f.first), on(&f.s, f.second)), ((true, true), (false, false)));
    assert!(f.s.undo());
    assert_eq!(on(&f.s, f.first), (true, false));
    assert!(f.s.redo());
    let text = f.s.project().to_json();
    assert!(text.contains(r#""monitor": true"#));
    let back = Project::from_json(&text).unwrap();
    assert_eq!((&back, back.to_json()), (f.s.project(), text));
    f.s.run("track.toggle_monitor", json!({ "track": first })).unwrap();
    assert_eq!(on(&f.s, f.first), (true, false));

    // A swipe sets the armed ones among those it names and passes over the rest.
    let both = format!("{first} {second}");
    f.s.run("track.set_monitor", json!({ "on": true, "tracks": both })).unwrap();
    assert_eq!((on(&f.s, f.first), on(&f.s, f.second)), ((true, true), (false, false)));

    // Disarmed by hand, the monitor goes off in the same step; undo brings both back.
    f.s.run("track.toggle_arm", json!({ "track": first })).unwrap();
    assert_eq!(on(&f.s, f.first), (false, false));
    assert!(f.s.undo());
    assert_eq!(on(&f.s, f.first), (true, true));
    f.s.run("track.set_arm", json!({ "on": false, "tracks": both })).unwrap();
    assert_eq!(on(&f.s, f.first), (false, false));
    f.s.run("track.set_arm", json!({ "on": true, "tracks": first })).unwrap();
    assert_eq!(on(&f.s, f.first), (true, false), "armed again, it does not play its input unasked");

    // Arming that follows the selection is no edit: it leaves the switch for when the
    // track is selected again.
    f.s.run("track.toggle_monitor", json!({ "track": first })).unwrap();
    assert!(f.s.set_armed(&[(f.first, false)]));
    assert_eq!(on(&f.s, f.first), (false, true));

    // A click track has no input.
    f.s.run("click.toggle", Value::Null).unwrap();
    let click = click_track(&f.s).unwrap().id;
    let Err(Error::Refused(why)) = f.s.run("track.toggle_monitor", json!({ "track": click.to_string() })) else {
        panic!("monitoring the click was not refused")
    };
    assert_eq!(why, "“Click” is a click track: it has no input to monitor");
}

#[test]
fn a_click_track_is_never_armed_and_takes_no_input() {
    let mut f = fixture();
    f.s.run("click.toggle", Value::Null).unwrap();
    let click = click_track(&f.s).unwrap().id;
    let undo = f.s.undo_title().map(str::to_string);

    // Alone it is refused in words, and nothing changes.
    f.s.view_mut().selection.tracks = [click].into();
    let Err(Error::Refused(why)) = f.s.run("track.toggle_arm", Value::Null) else { panic!("arming the click was not refused") };
    assert_eq!(why, "“Click” is a click track: it has nothing to record");
    assert!(matches!(f.s.run("track.set_input", json!({ "first": 2 })), Err(Error::Refused(_))));
    assert_eq!(f.s.undo_title().map(str::to_string), undo);

    // With others it is passed over, and does not count towards "all on".
    f.s.view_mut().selection.tracks = [click, f.first, f.second].into();
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    f.s.run("track.set_input", json!({ "first": 2 })).unwrap();
    let click_props = click_track(&f.s).unwrap().props.clone();
    assert!(!click_props.armed && click_props.input.is_none());
    let others: Vec<_> = f.s.project().all_tracks().into_iter().filter(|t| !t.is_click()).map(|t| t.props.clone()).collect();
    assert!(others.iter().all(|p| p.armed && p.input.is_some_and(|i| i.first == 2)));
    f.s.run("track.toggle_arm", Value::Null).unwrap();
    assert!(f.s.project().all_tracks().iter().all(|t| !t.props.armed), "a second press disarms them");
}

#[test]
fn click_regions_are_added_at_the_cursor_bar_and_get_patterns() {
    let mut f = fixture();
    assert!(!f.s.enabled("click.add_region"), "it needs a track");
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("cursor.set", json!({ "seconds": 2.7 })).unwrap();
    f.s.run("click.add_region", Value::Null).unwrap();
    let placed = f.s.project().tracks[1].items().next().unwrap().clone();
    assert_eq!((placed.start, placed.len), (2.0, 16.0), "eight bars from bar 2");
    assert_eq!(f.s.view().selection.items, [placed.id].into());
    f.s.run("click.add_region", json!({ "bars": 2 })).unwrap();
    assert!(matches!(f.s.run("click.add_region", json!({ "bars": 0.5 })), Err(Error::Refused(_))));

    f.s.run("click.set_pattern", json!({ "subdivision": 2, "sound": "rim", "accents": "1, 0.2,0.5" })).unwrap();
    let pattern =
        ClickPattern { subdivision: 2, accents: vec![1.0, 0.2, 0.5], pitches: vec![], sound: ClickSound::Rim, bars: vec![] };
    let second = f.s.view().selection.items.iter().next().copied().unwrap();
    assert_eq!(item(&f.s, second).click_pattern(), Some(&pattern));
    assert_eq!(item(&f.s, placed.id).click_pattern(), Some(&ClickPattern::default()), "only the selection changes");
    for bad in
        [json!({ "subdivision": 0 }), json!({ "sound": "cowbell" }), json!({ "accents": "1, loud" }), json!({ "accents": "2" })]
    {
        assert!(matches!(f.s.run("click.set_pattern", bad.clone()), Err(Error::Refused(_))), "{bad}");
    }
    select(&mut f.s, &[f.item]);
    assert!(matches!(f.s.run("click.set_pattern", Value::Null), Err(Error::Refused(_))), "audio has no pattern");
}

#[test]
fn click_regions_split_trim_slip_duplicate_and_glue() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("click.add_region", json!({ "bars": 2 })).unwrap();
    let id = *f.s.view().selection.items.iter().next().unwrap();
    // Outward past where any source would stop, then a slip that changes nothing.
    f.s.run("item.trim_by", json!({ "start": -5.0, "end": 100.0 })).unwrap();
    assert_eq!((item(&f.s, id).start, item(&f.s, id).end()), (0.0, 104.0));
    let before = item(&f.s, id);
    f.s.run("item.slip_by", json!({ "seconds": 1.0 })).unwrap();
    assert_eq!(item(&f.s, id), before);

    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("item.split_at_cursor", Value::Null).unwrap();
    assert_eq!(f.s.view().selection.items.len(), 1, "only the later piece stays selected");
    let pieces = f.s.project().tracks[1].items().cloned().collect::<Vec<_>>();
    assert_eq!((pieces[1].start, &pieces[1].content), (3.0, &before.content));
    f.s.view_mut().selection.items = pieces.iter().map(|i| i.id).collect();
    f.s.run("item.glue", Value::Null).unwrap();
    assert_eq!(item(&f.s, id), before, "glue undoes the split");

    f.s.run("item.split_at_cursor", Value::Null).unwrap();
    f.s.run("click.set_pattern", json!({ "subdivision": 3 })).unwrap();
    select(&mut f.s, &[id]);
    f.s.run("click.set_pattern", Value::Null).unwrap();
    let all: Vec<ItemId> = f.s.project().tracks[1].items().map(|i| i.id).collect();
    select(&mut f.s, &all);
    assert!(matches!(f.s.run("item.glue", Value::Null), Err(Error::Refused(_))), "different patterns do not glue");

    select(&mut f.s, &[id]);
    f.s.run("item.duplicate", Value::Null).unwrap();
    let copy = item(&f.s, *f.s.view().selection.items.iter().next().unwrap());
    assert_eq!((copy.start, &copy.content), (3.0, &item(&f.s, id).content));
}

#[test]
fn a_bar_of_a_click_region_gets_its_own_pattern_as_one_undo_step_and_gives_it_back() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.second].into();
    // Four bars of 4/4 at 120 bpm from 0 s: two seconds a bar.
    f.s.run("click.add_region", json!({ "bars": 4 })).unwrap();
    let id = *f.s.view().selection.items.iter().next().unwrap();
    f.s.run("click.set_bar", json!({ "at_bar": 2, "levels": "1, 0, 0.3, 0" })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Set the click of a bar"));
    let tempo = f.s.project().props.tempo.clone();
    let pattern = item(&f.s, id).click_pattern().unwrap().clone();
    let bar = |from: f64| pattern.clicks(&tempo, from, from + 2.0).iter().map(|c| c.level).collect::<Vec<_>>();
    assert_eq!(bar(0.0), [1.0, 0.6, 0.6, 0.6], "the first bar plays the region's pattern");
    assert_eq!(bar(2.0), [1.0, 0.0, 0.3, 0.0], "the second its own, with silent beats");

    // Eighths in the third bar, from the cursor: the default levels of eighths.
    f.s.run("cursor.set", json!({ "seconds": 4.5 })).unwrap();
    f.s.run("click.set_bar", json!({ "subdivision": 2 })).unwrap();
    let pattern = item(&f.s, id).click_pattern().unwrap().clone();
    let third = pattern.clicks(&tempo, 4.0, 6.0);
    assert_eq!(third.len(), 8);
    assert_eq!(third[1].secs, 4.25);
    assert_eq!(pattern.bars.iter().map(|b| b.bar).collect::<Vec<_>>(), [1, 2], "kept by the song's bar, from 0");

    // The region's own pattern changes; the bars of their own stay.
    f.s.run("click.set_pattern", json!({ "sound": "rim" })).unwrap();
    assert_eq!(item(&f.s, id).click_pattern().unwrap().bars.len(), 2);

    for bad in [
        json!({ "at_bar": 2, "levels": "1, 1, 1, 1, 1" }),
        json!({ "at_bar": 2, "levels": "2" }),
        json!({ "at_bar": 2, "subdivision": 17 }),
        json!({ "at_bar": 9 }),
        json!({ "at_bar": 1.5 }),
    ] {
        assert!(matches!(f.s.run("click.set_bar", bad.clone()), Err(Error::Refused(_))), "{bad}");
    }
    f.s.run("click.reset_bar", json!({ "at_bar": 2 })).unwrap();
    assert_eq!(item(&f.s, id).click_pattern().unwrap().bars.iter().map(|b| b.bar).collect::<Vec<_>>(), [2]);
    f.s.undo();
    assert_eq!(item(&f.s, id).click_pattern().unwrap().bars.len(), 2, "undone");
}

#[test]
fn the_clicks_of_a_bar_are_pitched_one_by_one_and_a_bar_is_spread_over_the_region() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("click.add_region", json!({ "bars": 4 })).unwrap();
    let id = *f.s.view().selection.items.iter().next().unwrap();
    let pitches = |s: &Session, bar: u32| item(s, id).click_pattern().unwrap().bar_pitches(bar, 4);
    f.s.run("click.set_bar", json!({ "at_bar": 2, "pitches": "12, -, -5" })).unwrap();
    assert_eq!(pitches(&f.s, 1), [Some(12), None, Some(-5), None]);
    assert_eq!(pitches(&f.s, 0), [None; 4]);
    // Its levels change: the pitches stay. Split in two: the beats keep theirs.
    f.s.run("click.set_bar", json!({ "at_bar": 2, "levels": "1, 1, 1, 1" })).unwrap();
    assert_eq!(pitches(&f.s, 1), [Some(12), None, Some(-5), None]);
    f.s.run("click.set_bar", json!({ "at_bar": 2, "subdivision": 2 })).unwrap();
    assert_eq!(pitches(&f.s, 1), [Some(12), None, None, None, Some(-5), None, None, None]);

    // Spread over the region, but for a bar of its own.
    f.s.run("click.set_bar", json!({ "at_bar": 4, "levels": "1, 0, 0, 0" })).unwrap();
    f.s.run("click.spread_bar", json!({ "at_bar": 2 })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Every bar like this one"));
    let pattern = item(&f.s, id).click_pattern().unwrap().clone();
    assert_eq!((pattern.subdivision, pattern.bars.len()), (2, 1));
    assert_eq!(pitches(&f.s, 0)[4], Some(-5));
    assert_eq!(pitches(&f.s, 3), [None; 4]);
    // A bar edited by its levels keeps the pitches it played, and gives them away alone.
    f.s.run("click.set_bar", json!({ "at_bar": 1, "levels": "0.6" })).unwrap();
    assert_eq!(pitches(&f.s, 0)[0], Some(12));
    f.s.run("click.reset_pitches", json!({ "at_bar": 1 })).unwrap();
    assert_eq!(pitches(&f.s, 0), [None; 8]);
    assert_eq!(item(&f.s, id).click_pattern().unwrap().bar_levels(0, 4).1[0], 0.6);
    // The region's sound changes: its pitches stay.
    f.s.run("click.set_pattern", json!({ "subdivision": 2, "sound": "rim" })).unwrap();
    assert_eq!(pitches(&f.s, 1)[0], Some(12));

    for bad in ["13", "1.5", "x", "0,0,0,0,0,0,0,0,0"] {
        assert!(matches!(f.s.run("click.set_bar", json!({ "at_bar": 1, "pitches": bad })), Err(Error::Refused(_))), "{bad}");
    }
}

#[test]
fn a_bar_follows_a_signature_change_and_split_pieces_with_edited_bars_still_glue() {
    let mut f = fixture();
    f.s.view_mut().selection.tracks = [f.second].into();
    f.s.run("click.add_region", json!({ "bars": 4 })).unwrap();
    let id = *f.s.view().selection.items.iter().next().unwrap();
    f.s.run("click.set_bar", json!({ "at_bar": 3, "levels": "1, 0, 0, 0.3" })).unwrap();
    // The bar becomes 3/4, then 5/4: it plays what it has room for, then the default.
    let levels = |s: &Session| {
        let tempo = &s.project().props.tempo;
        let pattern = item(s, id).click_pattern().unwrap().clone();
        let start = tempo.bar_start_secs(2);
        let end = tempo.bar_start_secs(3);
        pattern.clicks(tempo, start, end).iter().map(|c| c.level).collect::<Vec<_>>()
    };
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 3, "beat_unit": 4, "at_bar": 3 })).unwrap();
    assert_eq!(levels(&f.s), [1.0, 0.0, 0.0]);
    f.s.run("tempo.set_signature", json!({ "beats_per_bar": 5, "beat_unit": 4, "at_bar": 3 })).unwrap();
    assert_eq!(levels(&f.s), [1.0, 0.0, 0.0, 0.3, 0.6]);

    // Split in the second bar, then a bar of each piece changed where it is heard.
    f.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    f.s.run("item.split_at_cursor", Value::Null).unwrap();
    let pieces: Vec<ItemId> = f.s.project().tracks[1].items().map(|i| i.id).collect();
    select(&mut f.s, &[pieces[0]]);
    f.s.run("click.set_bar", json!({ "at_bar": 1, "levels": "1, 1, 1, 1" })).unwrap();
    select(&mut f.s, &[pieces[1]]);
    f.s.run("click.reset_bar", json!({ "at_bar": 3 })).unwrap();
    select(&mut f.s, &pieces);
    f.s.run("item.glue", Value::Null).unwrap();
    let glued = item(&f.s, pieces[0]);
    let bars: Vec<u32> = glued.click_pattern().unwrap().bars.iter().map(|b| b.bar).collect();
    assert_eq!(bars, [0], "each piece's bars where it played them");
}

#[test]
fn a_take_ends_at_the_punch_out_and_the_rest_of_the_file_stays_behind_the_edge() {
    let mut f = fixture();
    // The file runs from 6 s (pre-roll) to 10 s (post-roll); the take is punched 8 s to 9 s.
    let source = Source {
        id: SourceId::new(),
        path: "audio/new.wav".into(),
        hash: "n".into(),
        rate: 48_000,
        channels: 1,
        frames: 48_000 * 4,
    };
    let take = Recorded { track: f.first, source, file_start: 6.0, from: 8.0, until: 9.0 };
    let added = add_recordings(&mut f.s, vec![take]).unwrap();
    let it = item(&f.s, added[0]);
    assert_eq!((it.start, it.len, it.offset().unwrap()), (8.0, 1.0, 2.0));
    // Dragging the edges out reveals the pre-roll and the post-roll.
    assert_eq!(it.offset().unwrap() + it.len + 1.0, 4.0);
}

#[test]
fn placement_cuts_a_file_at_the_punch_points_and_drops_it_when_nothing_is_inside() {
    let at = |file_start, secs, from, until| placement(file_start, secs, from, until);
    // Pre-roll of 2 s, punch in at 5 s, stopped at 8 s, half a second of post-roll.
    assert_eq!(at(3.0, 5.5, 5.0, 8.0), Some(Placement { start: 5.0, len: 3.0, offset: 2.0 }));
    // Punch at the very start of the song: nothing before it, the file begins at the item.
    assert_eq!(at(0.0, 4.0, 0.0, 3.5), Some(Placement { start: 0.0, len: 3.5, offset: 0.0 }));
    // A file that began late (it cannot start before the transport) starts the item late.
    assert_eq!(at(5.25, 2.0, 5.0, 100.0), Some(Placement { start: 5.25, len: 2.0, offset: 0.0 }));
    // Stopped during the pre-roll: no item.
    assert_eq!(at(3.0, 1.0, 5.0, 4.0), None);
    // Stopped a hair after punching in: too short to be an item.
    assert_eq!(at(3.0, 3.0, 5.0, 5.0005), None);
}

#[test]
fn pre_roll_runs_in_bars_before_the_punch_in_point_and_never_before_the_song() {
    // 120 bpm in 4/4: a bar is 2 s.
    let tempo = TempoMap::constant(120.0, 4, 4).unwrap();
    let plan = |cursor, range, bars, playing| Punch::plan(&tempo, cursor, range, bars, playing);
    assert_eq!(plan(10.0, None, 2.0, false), Punch { start: 6.0, from: 10.0, to: None });
    // Mid-bar still counts whole bars back.
    assert_eq!(plan(11.0, None, 2.0, false), Punch { start: 7.0, from: 11.0, to: None });
    assert_eq!(plan(10.0, None, 0.0, false), Punch { start: 10.0, from: 10.0, to: None });
    // Near and at the start of the song the pre-roll is cut short.
    assert_eq!(plan(1.0, None, 2.0, false), Punch { start: 0.0, from: 1.0, to: None });
    assert_eq!(plan(0.0, None, 2.0, false), Punch { start: 0.0, from: 0.0, to: None });
    // With a range, the punch is the range and the pre-roll is ahead of its start.
    assert_eq!(plan(0.0, Some((8.0, 12.0)), 2.0, false), Punch { start: 4.0, from: 8.0, to: Some(12.0) });
    // Already playing: no pre-roll, in at once.
    assert_eq!(plan(10.0, None, 2.0, true), Punch { start: 10.0, from: 10.0, to: None });
    // Playing before the range: wait for its start. Inside it: in now, out at its end.
    // Past it: the range does not apply.
    assert_eq!(plan(5.0, Some((8.0, 12.0)), 2.0, true), Punch { start: 5.0, from: 8.0, to: Some(12.0) });
    assert_eq!(plan(9.0, Some((8.0, 12.0)), 2.0, true), Punch { start: 9.0, from: 9.0, to: Some(12.0) });
    assert_eq!(plan(13.0, Some((8.0, 12.0)), 2.0, true), Punch { start: 13.0, from: 13.0, to: None });

    // Where the transport is tells what the recording is doing, and where a stop ends it.
    let punch = plan(0.0, Some((8.0, 12.0)), 2.0, false);
    assert_eq!([3.9, 4.0, 7.99].map(|p| punch.phase(p)), [Phase::PreRoll; 3]);
    assert_eq!([8.0, 11.9].map(|p| punch.phase(p)), [Phase::Recording; 2]);
    assert_eq!([12.0, 12.4].map(|p| punch.phase(p)), [Phase::PunchedOut; 2]);
    assert_eq!([10.0, 12.4].map(|p| punch.end_at(p)), [10.0, 12.0]);
    assert_eq!(plan(3.0, None, 0.0, true).end_at(7.0), 7.0);
}

#[test]
fn the_range_is_set_cleared_and_taken_from_the_selection_without_touching_the_document() {
    let mut f = fixture();
    let before = f.s.project().clone();
    assert!(f.s.view().range.is_none());
    assert!(!f.s.enabled("range.clear") && !f.s.enabled("cursor.to_range_start"));
    f.s.run("range.set", json!({ "start": 2.0, "end": 6.5 })).unwrap();
    assert_eq!(f.s.view().range, Some((2.0, 6.5)));
    for bad in [json!({ "start": 3.0, "end": 3.0 }), json!({ "start": 4.0, "end": 1.0 }), json!({ "start": -1.0, "end": 1.0 })] {
        assert!(matches!(f.s.run("range.set", bad), Err(Error::Refused(_))));
    }
    assert_eq!(f.s.view().range, Some((2.0, 6.5)), "a refused range leaves the old one");
    f.s.run("cursor.to_range_start", Value::Null).unwrap();
    assert_eq!(f.s.view().cursor, 2.0);
    // Not undoable, and no change to the document.
    assert_eq!((f.s.project(), f.s.undo_title()), (&before, Some("Set up")));
    f.s.run("range.clear", Value::Null).unwrap();
    assert!(f.s.view().range.is_none());

    // The selected items span the range: here one from 1 s to 5 s, then one more at 7 to 9.
    assert!(!f.s.enabled("range.from_selection"));
    let lane = f.s.project().track(f.second).unwrap().lanes[0].id;
    let source = f.s.project().sources[0].id;
    let other = Item::new(source, 7.0, 2.0, 0.0);
    let other_id = other.id;
    f.s.edit("Add", |t| t.apply(Op::InsertItem { lane, item: other })).unwrap();
    select(&mut f.s, &[f.item]);
    f.s.run("range.from_selection", Value::Null).unwrap();
    assert_eq!(f.s.view().range, Some((1.0, 5.0)));
    select(&mut f.s, &[f.item, other_id]);
    f.s.run("range.from_selection", Value::Null).unwrap();
    assert_eq!(f.s.view().range, Some((1.0, 9.0)));
}

/// Guitar, Bass, and a folder "Keys" with children "Pad" and "Lead" at the end.
fn with_folder(f: &mut Fixture) -> (TrackId, TrackId, TrackId) {
    let (keys, pad, lead) = (Track::new("Keys"), Track::new("Pad"), Track::new("Lead"));
    let ids = (keys.id, pad.id, lead.id);
    let root = Parent::Root;
    f.s.edit("Folder", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: keys })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(ids.0), index: 0 }, track: pad })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(ids.0), index: 1 }, track: lead })
    })
    .unwrap();
    ids
}

#[test]
fn tracks_move_into_a_folder_as_its_last_children_in_one_step() {
    let mut f = fixture();
    let (keys, ..) = with_folder(&mut f);
    select_tracks(&mut f.s, &[f.second, f.first]);
    f.s.run("track.move_into", json!({ "parent": keys.to_string() })).unwrap();
    assert_eq!(names(&f.s), ["Keys", "Pad", "Lead", "Guitar", "Bass"]);
    assert_eq!(f.s.undo_title(), Some("Move tracks into a folder"));
    assert_eq!(f.s.project().track(f.first).unwrap().items().count(), 1, "items travel with the track");
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Bass", "Keys", "Pad", "Lead"]);
}

#[test]
fn a_track_cannot_go_into_itself_or_into_what_it_contains() {
    let mut f = fixture();
    let (keys, pad, _) = with_folder(&mut f);
    let before = f.s.project().clone();
    select_tracks(&mut f.s, &[keys]);
    for target in [keys, pad] {
        let result = f.s.run("track.move_into", json!({ "parent": target.to_string() }));
        assert!(matches!(result, Err(Error::Refused(_))));
    }
    assert!(matches!(f.s.run("track.move_into", json!({ "parent": "nonsense" })), Err(Error::Refused(_))));
    assert_eq!(*f.s.project(), before);
}

#[test]
fn tracks_move_out_to_just_after_their_folder() {
    let mut f = fixture();
    let (keys, pad, lead) = with_folder(&mut f);
    select_tracks(&mut f.s, &[pad, lead, f.first]);
    f.s.run("track.move_out", Value::Null).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Bass", "Keys", "Pad", "Lead"]);
    assert!(f.s.project().track(keys).unwrap().children.is_empty());
    assert_eq!(f.s.undo_title(), Some("Move tracks out of their folder"));
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(f.s.project().track(keys).unwrap().children.len(), 2);

    // Out of a folder inside a folder, one level only.
    select_tracks(&mut f.s, &[lead]);
    f.s.run("track.move_into", json!({ "parent": pad.to_string() })).unwrap();
    f.s.run("track.move_out", Value::Null).unwrap();
    assert_eq!(f.s.project().slot_of(lead).unwrap().parent, Parent::Track(keys));
}

#[test]
fn track_move_to_places_tracks_among_the_ones_that_stay() {
    let mut f = fixture();
    let (keys, pad, _) = with_folder(&mut f);
    select_tracks(&mut f.s, &[f.second]);
    f.s.run("track.move_to", json!({ "index": 0 })).unwrap();
    assert_eq!(names(&f.s), ["Bass", "Guitar", "Keys", "Pad", "Lead"]);
    f.s.run("track.move_to", json!({ "parent": keys.to_string(), "index": 1 })).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Keys", "Pad", "Bass", "Lead"]);
    // The index counts without the moved track.
    select_tracks(&mut f.s, &[pad]);
    f.s.run("track.move_to", json!({ "parent": keys.to_string(), "index": 1 })).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Keys", "Bass", "Pad", "Lead"]);
    f.s.run("track.move_to", json!({ "index": 99 })).unwrap();
    assert_eq!(names(&f.s), ["Guitar", "Keys", "Bass", "Lead", "Pad"]);
}

#[test]
fn folding_is_view_state_that_hides_the_children() {
    let mut f = fixture();
    let (keys, pad, _) = with_folder(&mut f);
    let shown = |f: &Fixture| {
        let project = f.s.project();
        f.s.view().visible_tracks(project).iter().map(|(t, d)| format!("{}{}", t.props.name, d)).collect::<Vec<_>>()
    };
    assert_eq!(shown(&f), ["Guitar0", "Bass0", "Keys0", "Pad1", "Lead1"]);
    let (revision, project) = (f.s.revision(), f.s.project().clone());
    f.s.run("track.toggle_folded", json!({ "track": keys.to_string() })).unwrap();
    assert_eq!(shown(&f), ["Guitar0", "Bass0", "Keys0"]);
    assert_eq!((f.s.revision(), f.s.project()), (revision, &project), "the document is untouched");
    f.s.run("track.toggle_folded", json!({ "track": keys.to_string() })).unwrap();
    assert_eq!(shown(&f).len(), 5);

    // Without a track it folds the selected ones; a track without children does not fold.
    select_tracks(&mut f.s, &[keys, pad, f.first]);
    f.s.run("track.toggle_folded", Value::Null).unwrap();
    assert_eq!(f.s.view().folded, [keys].into());
    f.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(f.s.view().folded, [keys].into(), "undo leaves it alone");
}

#[test]
fn a_split_leaves_the_later_piece_selected_and_the_items_not_cut_as_they_were() {
    let mut f = fixture();
    let lane = f.s.project().track(f.second).unwrap().lanes[0].id;
    let source = f.s.project().sources[0].id;
    let far = Item::new(source, 8.0, 1.0, 0.0);
    let far_id = far.id;
    f.s.edit("Add", |t| t.apply(Op::InsertItem { lane, item: far })).unwrap();
    select(&mut f.s, &[f.item, far_id]);
    f.s.run("item.split_at", json!({ "seconds": 2.5 })).unwrap();
    let later = items(&f.s).into_iter().find(|i| i.id != f.item && i.id != far_id && i.start == 2.5).unwrap();
    assert_eq!(f.s.view().selection.items, [later.id, far_id].into(), "the earlier piece is let go, the uncut item stays");
    // Cutting the later piece again leaves only its own later piece.
    f.s.run("item.split_at", json!({ "seconds": 3.5 })).unwrap();
    assert_eq!(f.s.view().selection.items.len(), 2);
    assert!(!f.s.view().selection.items.contains(&later.id));
}

#[test]
fn a_fade_that_gets_its_first_length_is_logarithmic_and_one_that_has_one_keeps_its_shape() {
    let mut f = fixture();
    // The fixture's item has fades of 0.5 s in the shape files had before there was a choice.
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_fade_in", json!({ "seconds": 1.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in, Fade { len: 1.0, shape: FadeShape::EqualPower, ..Default::default() });
    f.s.run("item.set_fade_in", json!({ "seconds": 0.0 })).unwrap();
    f.s.run("item.set_fade_in", json!({ "seconds": 0.75 })).unwrap();
    assert_eq!(
        item(&f.s, f.item).fade_in,
        Fade { len: 0.75, shape: FadeShape::Logarithmic, ..Default::default() },
        "a new fade takes the default"
    );
    f.s.run("item.set_fade_out", json!({ "seconds": 1.0, "shape": "linear" })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_out, Fade { len: 1.0, shape: FadeShape::Linear, ..Default::default() });
    f.s.run("item.set_fade_out", json!({ "seconds": 2.0, "shape": "logarithmic" })).unwrap();
    f.s.run("item.set_fade_out", json!({ "seconds": 1.5 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_out, Fade { len: 1.5, shape: FadeShape::Logarithmic, ..Default::default() });
    assert!(f.s.run("item.set_fade_in", json!({ "seconds": 1.0, "shape": "wobbly" })).is_err());
    assert_eq!(f.s.undo_title(), Some("Set fade out"));
    // A new item has no fade and a plain one still means what it did: equal-power.
    assert_eq!(
        Item::new(item(&f.s, f.item).source().unwrap(), 0.0, 1.0, 0.0).fade_in,
        Fade { len: 0.0, shape: FadeShape::EqualPower, ..Default::default() }
    );
}

#[test]
fn an_item_moved_over_another_makes_an_equal_power_crossfade_whatever_its_fades_were() {
    let mut f = fixture();
    let pasted = {
        // A second item on the second track, with a logarithmic fade at each end.
        let source = item(&f.s, f.item).source().unwrap();
        let mut copy = Item::new(source, 5.5, 4.0, 0.0);
        copy.fade_in = Fade { len: 0.5, shape: FadeShape::Logarithmic, ..Default::default() };
        copy.fade_out = Fade { len: 0.5, shape: FadeShape::Logarithmic, ..Default::default() };
        let lane = f.s.project().track(f.first).unwrap().lanes[0].id;
        let id = copy.id;
        f.s.edit("Add", |t| t.apply(Op::InsertItem { lane, item: copy })).unwrap();
        id
    };
    // The first item ends at 5 s; the copy is moved back over its end by 0.02 s.
    select(&mut f.s, &[pasted]);
    f.s.run("item.move_by", json!({ "seconds": -0.52 })).unwrap();
    let (first, second) = (item(&f.s, f.item), item(&f.s, pasted));
    assert!(first.end() > second.start, "they overlap");
    assert_eq!(second.fade_in.shape, FadeShape::EqualPower, "the crossfade is equal-power");
    assert_eq!(second.fade_out.shape, FadeShape::Logarithmic, "the other end of the item is its own");
}

#[test]
fn a_tempo_point_moves_to_another_bar_and_takes_a_new_tempo_in_one_step() {
    let mut f = fixture();
    f.s.run("tempo.set", json!({ "bpm": 90.0, "at_bar": 3, "ramp": true })).unwrap();
    f.s.run("tempo.move_point", json!({ "from_bar": 3, "to_bar": 5, "bpm": 100.0 })).unwrap();
    assert_eq!(f.s.undo_title(), Some("Move tempo change"));
    let points = tempo(&f.s).points().to_vec();
    assert_eq!(points.len(), 2);
    assert_eq!(points[1], TempoPoint::new(16.0, 100.0, true), "it keeps its ramp");
    // The tempo alone, at the same bar.
    f.s.run("tempo.move_point", json!({ "from_bar": 5, "to_bar": 5, "bpm": 80.0 })).unwrap();
    assert_eq!(tempo(&f.s).points()[1].bpm, 80.0);
    // The first point stays at the start but takes a tempo.
    f.s.run("tempo.move_point", json!({ "from_bar": 1, "to_bar": 1, "bpm": 140.0 })).unwrap();
    assert_eq!(tempo(&f.s).points()[0], TempoPoint::new(0.0, 140.0, false));
    assert!(f.s.run("tempo.move_point", json!({ "from_bar": 1, "to_bar": 2, "bpm": 140.0 })).is_err());
    // Not onto another point, not from where there is none, not to a tempo out of range.
    f.s.run("tempo.set", json!({ "bpm": 70.0, "at_bar": 2 })).unwrap();
    let before = tempo(&f.s);
    assert!(f.s.run("tempo.move_point", json!({ "from_bar": 2, "to_bar": 5, "bpm": 70.0 })).is_err());
    assert!(f.s.run("tempo.move_point", json!({ "from_bar": 4, "to_bar": 6, "bpm": 70.0 })).is_err());
    assert!(f.s.run("tempo.move_point", json!({ "from_bar": 2, "to_bar": 6, "bpm": 1000.0 })).is_err());
    assert_eq!(tempo(&f.s), before, "refused moves change nothing");
}

#[test]
fn moving_a_tempo_point_keeps_musical_items_on_their_beats() {
    let mut f = fixture();
    f.s.run("tempo.set", json!({ "bpm": 60.0, "at_bar": 2 })).unwrap();
    let before = item(&f.s, f.item);
    let beat = tempo(&f.s).beat_at(before.start);
    f.s.run("tempo.move_point", json!({ "from_bar": 2, "to_bar": 4, "bpm": 60.0 })).unwrap();
    let after = item(&f.s, f.item);
    assert!((tempo(&f.s).beat_at(after.start) - beat).abs() < 1e-9);
    assert!(f.s.undo() && (item(&f.s, f.item).start - before.start).abs() < 1e-9);
}

#[test]
fn an_item_fade_takes_a_bend_clamped_keeps_it_when_resized_or_reshaped_and_undoes() {
    let mut f = fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.set_fade_in", json!({ "seconds": 1.0, "bend": 0.4 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.bend, 0.4);
    f.s.run("item.set_fade_in", json!({ "seconds": 0.5 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.bend, 0.4, "a length alone keeps the bend");
    f.s.run("item.set_fade_in", json!({ "seconds": 0.5, "shape": "s_curve" })).unwrap();
    let fade = item(&f.s, f.item).fade_in;
    assert_eq!((fade.shape, fade.bend), (FadeShape::SCurve, 0.4), "a shape by name keeps the bend");
    f.s.run("item.set_fade_in", json!({ "seconds": 0.5, "bend": -3.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.bend, -1.0);
    f.s.run("item.set_fade_out", json!({ "seconds": 0.5, "bend": 7.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_out.bend, 1.0);
    assert_eq!(item(&f.s, f.item).fade_in.bend, -1.0, "the other fade is left alone");
    f.s.run("item.set_fade_in", json!({ "seconds": 0.5, "bend": 0.0 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.bend, 0.0, "zero is a bend like any other");
    assert!(f.s.undo());
    assert_eq!(item(&f.s, f.item).fade_in.bend, -1.0);
    // A fade that had no length starts straight.
    f.s.run("item.set_fade_in", json!({ "seconds": 0.0 })).unwrap();
    f.s.run("item.set_fade_in", json!({ "seconds": 0.5 })).unwrap();
    assert_eq!(item(&f.s, f.item).fade_in.bend, 0.0);
}

/// Tracks a (the item), b with c and d inside it, folded, and e: shown are a, b and e.
fn folded_fixture() -> (Fixture, TrackId, [TrackId; 2], TrackId) {
    let mut f = fixture();
    let root = Parent::Root;
    let (c, d, e) = (Track::new("C"), Track::new("D"), Track::new("E"));
    let (c_id, d_id, e_id) = (c.id, d.id, e.id);
    let second = f.second;
    f.s.edit("More tracks", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(second), index: 0 }, track: c })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(second), index: 1 }, track: d })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: e })
    })
    .unwrap();
    f.s.view_mut().folded.insert(second);
    (f, second, [c_id, d_id], e_id)
}

#[test]
fn moving_by_tracks_counts_the_rows_shown_and_not_those_a_folded_folder_hides() {
    let (mut f, folder, hidden, last) = folded_fixture();
    select(&mut f.s, &[f.item]);
    f.s.run("item.move_by", json!({ "tracks": 1 })).unwrap();
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, folder, "one row down is the folder itself");
    f.s.run("item.move_by", json!({ "tracks": 1 })).unwrap();
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, last);
    f.s.run("item.move_by", json!({ "tracks": 5 })).unwrap();
    assert_eq!(f.s.project().item(f.item).unwrap().track.id, last, "held back at the last row");
    f.s.run("item.duplicate_to", json!({ "tracks": -2 })).unwrap();
    assert_eq!(items(&f.s).len(), 2);
    assert!(hidden.iter().all(|id| f.s.project().track(*id).unwrap().items().count() == 0));
}

#[test]
fn an_item_on_a_hidden_track_moves_from_the_row_of_the_folder_that_hides_it() {
    let (mut f, folder, hidden, last) = folded_fixture();
    let lane = f.s.project().track(hidden[1]).unwrap().lanes[0].id;
    let item = f.s.project().item(f.item).unwrap().item.clone();
    f.s.edit("Put one in", |t| t.apply(Op::InsertItem { lane, item: Item { id: ItemId::new(), ..item } })).unwrap();
    let others: Vec<ItemId> = items(&f.s).iter().filter(|i| i.id != f.item).map(|i| i.id).collect();
    select(&mut f.s, &others);
    f.s.run("item.move_by", json!({ "tracks": 1 })).unwrap();
    let moved = f.s.project().track(last).unwrap().items().count();
    assert_eq!((moved, f.s.project().track(folder).unwrap().items().count()), (1, 0));
}
