//! Where edit groups (D-7) and render in place (D-12), built last, meet each other and the
//! rest of M4: hidden tracks, range operations, automation following items, click tracks,
//! folders, macros, captures, and every action that copies or cuts a rendered item.

use moody_core::{Macro, MacroStep, Macros, Recorded, Rendered, Session, add_captures, add_rendered, in_place_refusal};
use moody_model::*;
use serde_json::{Value, json};

struct Kit {
    s: Session,
    drums: TrackId,
    kick: TrackId,
    snare: TrackId,
    oh: TrackId,
    bass: TrackId,
}

fn source(name: &str) -> Source {
    Source {
        id: SourceId::new(),
        path: format!("audio/{name}.wav"),
        hash: name.into(),
        rate: 48_000,
        channels: 1,
        frames: 960_000,
    }
}

/// Drums (a folder of Kick, Snare and OH), grouped by `⌘G` on the folder, and Bass: each
/// drum with an item from 1 to 9 s of its own 20 s file, Bass with one from 2 s.
fn kit() -> Kit {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let mut drums = Track::new("Drums");
    let (kick, snare, oh, bass) = (Track::new("Kick"), Track::new("Snare"), Track::new("OH"), Track::new("Bass"));
    let ids = (drums.id, kick.id, snare.id, oh.id, bass.id);
    let lanes = [kick.lanes[0].id, snare.lanes[0].id, oh.lanes[0].id, bass.lanes[0].id];
    drums.children = vec![kick, snare, oh];
    let sources = [source("kick"), source("snare"), source("oh"), source("bass")];
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: drums })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: bass })?;
        for (n, (source, lane)) in sources.into_iter().zip(lanes).enumerate() {
            let start = if n == 3 { 2.0 } else { 1.0 };
            let item = Item::new(source.id, start, 8.0, 0.5);
            t.apply(Op::AddSource(source))?;
            t.apply(Op::InsertItem { lane, item })?;
        }
        Ok(())
    })
    .unwrap();
    let (drums, kick, snare, oh, bass) = ids;
    let mut k = Kit { s, drums, kick, snare, oh, bass };
    k.s.view_mut().selection.tracks = [k.drums].into();
    k.s.run("group.toggle", Value::Null).unwrap();
    k
}

fn track(s: &Session, id: TrackId) -> &Track {
    s.project().track(id).unwrap()
}

fn items(s: &Session, id: TrackId) -> Vec<Item> {
    track(s, id).lanes[0].items.clone()
}

fn select(s: &mut Session, id: TrackId, n: usize) -> ItemId {
    let item = items(s, id)[n].id;
    let selection = &mut s.view_mut().selection;
    (selection.items, selection.tracks) = ([item].into(), Default::default());
    item
}

fn rendered(track: TrackId, start: f64, len: f64) -> Rendered {
    let source = Source {
        id: SourceId::new(),
        path: "audio/rendered.wav".into(),
        hash: format!("r{start}{len}"),
        rate: 48_000,
        channels: 2,
        frames: 960_000,
    };
    Rendered { track, source, start, len, name: "Rendered".into() }
}

/// The lanes of a track as places, lengths and what they play: what must line up.
fn shape(s: &Session, id: TrackId) -> Vec<Vec<(f64, f64, bool)>> {
    track(s, id).lanes.iter().map(|l| l.items.iter().map(|i| (i.start, i.len, i.rendered)).collect()).collect()
}

// Edit groups and hidden tracks.

#[test]
fn a_locked_edit_reaches_a_hidden_track_of_the_group_and_says_so() {
    let mut k = kit();
    k.s.view_mut().selection.tracks = [k.snare].into();
    k.s.run("track.hide", Value::Null).unwrap();
    select(&mut k.s, k.kick, 0);
    // Out of sight is out of the selection, but not out of the group: phase comes first.
    assert_eq!(k.s.group_selection().items.len(), 3);
    k.s.run("item.move_by", json!({ "seconds": 0.25 })).unwrap();
    for id in [k.kick, k.snare, k.oh] {
        assert_eq!(items(&k.s, id)[0].start, 1.25, "{}", track(&k.s, id).props.name);
    }
    assert_eq!(k.s.view().note.as_deref(), Some("1 hidden track changed too"));
    // An edit that leaves the hidden track alone says nothing of it. (The window takes
    // each note as it shows it.)
    k.s.view_mut().note = None;
    k.s.run("item.set_gain", json!({ "db": -3.0 })).unwrap();
    assert_eq!(k.s.view().note, None);
    k.s.run("item.split_at", json!({ "seconds": 4.0 })).unwrap();
    assert_eq!(items(&k.s, k.snare).len(), 2);
    assert_eq!(k.s.view().note.as_deref(), Some("1 hidden track changed too"));
}

#[test]
fn a_visibility_set_showing_some_of_a_group_leaves_the_rest_locked_to_it() {
    let mut k = kit();
    k.s.view_mut().selection.tracks = [k.kick].into();
    k.s.run("track.show_only", Value::Null).unwrap();
    k.s.run("set.save", json!({ "name": "Kick" })).unwrap();
    select(&mut k.s, k.kick, 0);
    k.s.run("item.trim_by", json!({ "start": 0.5 })).unwrap();
    for id in [k.snare, k.oh] {
        assert_eq!((items(&k.s, id)[0].start, items(&k.s, id)[0].len), (1.5, 7.5));
    }
    assert_eq!(items(&k.s, k.bass)[0].start, 2.0, "Bass, hidden too, is in no group");
    assert_eq!(k.s.view().note.as_deref(), Some("2 hidden tracks changed too"));
    // Undone, all three come back as one.
    k.s.undo();
    for id in [k.kick, k.snare, k.oh] {
        assert_eq!(items(&k.s, id)[0].start, 1.0);
    }
}

#[test]
fn cleaning_up_a_track_of_a_group_cleans_up_its_hidden_tracks_too() {
    let mut k = kit();
    let recorded = [k.kick, k.snare, k.oh].map(|track| Recorded {
        track,
        source: source(&format!("take {track}")),
        file_start: 2.0,
        from: 3.0,
        until: 7.0,
    });
    add_captures(&mut k.s, recorded.to_vec()).unwrap();
    k.s.view_mut().selection.tracks = [k.oh].into();
    k.s.run("track.hide", Value::Null).unwrap();
    k.s.view_mut().selection.tracks = [k.kick].into();
    k.s.run("lanes.clean_up", Value::Null).unwrap();
    for id in [k.kick, k.snare, k.oh] {
        assert_eq!(track(&k.s, id).lanes.len(), 1, "{} is cleaned up", track(&k.s, id).props.name);
    }
    assert_eq!(k.s.view().note.as_deref(), Some("1 hidden track changed too"));
}

// Edit groups and range operations, automation, click tracks, folders, macros.

#[test]
fn deleting_time_across_a_group_is_not_refused_and_cuts_every_track_alike() {
    let mut k = kit();
    // Across the middle of the items, and across the start of Bass's, which is in no group.
    k.s.run("range.set", json!({ "start": 1.5, "end": 3.0 })).unwrap();
    k.s.run("range.delete_time", Value::Null).unwrap();
    let kick = shape(&k.s, k.kick);
    for id in [k.snare, k.oh] {
        assert_eq!(shape(&k.s, id), kick);
    }
    assert_eq!(items(&k.s, k.kick).len(), 2, "cut in two");
    // And an edit of the group afterwards still finds every piece lined up.
    select(&mut k.s, k.snare, 1);
    k.s.run("item.move_by", json!({ "seconds": 0.5 })).unwrap();
    for id in [k.kick, k.oh] {
        assert_eq!(shape(&k.s, id), shape(&k.s, k.snare));
    }
    // A section's time too.
    k.s.run("range.set", json!({ "start": 0.0, "end": 2.0 })).unwrap();
    k.s.run("range.cut", Value::Null).unwrap();
    k.s.run("cursor.set", json!({ "seconds": 5.0 })).unwrap();
    k.s.run("range.paste", Value::Null).unwrap();
    for id in [k.kick, k.oh] {
        assert_eq!(shape(&k.s, id), shape(&k.s, k.snare));
    }
}

#[test]
fn a_grouped_move_carries_the_automation_of_each_track_under_its_own_items() {
    let mut k = kit();
    for id in [k.kick, k.snare] {
        k.s.view_mut().selection.tracks = [id].into();
        k.s.run("automation.add", json!({ "target": "pan" })).unwrap();
        let lane = track(&k.s, id).automation.lanes[0].id.to_string();
        for (t, v) in [(0.0, 0.0), (2.0, 0.0), (2.5, 1.0), (3.0, 0.0), (12.0, 0.0)] {
            k.s.run("automation.add_point", json!({ "lane": lane, "seconds": t, "value": v })).unwrap();
        }
    }
    select(&mut k.s, k.oh, 0);
    k.s.run("item.move_by", json!({ "seconds": 1.0 })).unwrap();
    for id in [k.kick, k.snare] {
        let curve = &track(&k.s, id).automation.lanes[0];
        assert_eq!(curve.value_at(3.5), Some(1.0), "the bump of “{}” came along", track(&k.s, id).props.name);
        assert_eq!(curve.value_at(2.5), Some(0.0));
    }
}

#[test]
fn a_click_track_in_a_group_refuses_what_it_cannot_follow_naming_it() {
    let mut k = kit();
    let root = Parent::Root;
    let mut click = Track::new("Click");
    click.lanes[0].items.push(Item::click(ClickPattern::default(), 1.0, 8.0));
    let id = click.id;
    k.s.edit("Click", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: click })).unwrap();
    k.s.view_mut().selection.tracks = [k.kick, id].into();
    k.s.run("group.toggle", Value::Null).unwrap();
    assert!(k.s.project().props.groups[0].tracks.contains(&id), "it joined the drums");
    // Its click item lines up with Kick's: a move and a split reach it.
    select(&mut k.s, k.kick, 0);
    k.s.run("item.move_by", json!({ "seconds": 0.5 })).unwrap();
    assert_eq!(track(&k.s, id).lanes[0].items[0].start, 1.5);
    // A slip moves what an audio item plays of its file; clicks have no file to slip.
    let refused = k.s.run("item.slip_by", json!({ "seconds": 0.1 })).unwrap_err().to_string();
    assert!(refused.contains("“Click”"), "{refused}");
    assert_eq!(items(&k.s, k.kick)[0].offset(), Some(0.5), "nothing was slipped");
}

#[test]
fn a_folder_holding_items_of_its_own_is_edited_with_its_group() {
    let mut k = kit();
    let lane = track(&k.s, k.drums).lanes[0].id;
    let loop_ = source("loop");
    let item = Item::new(loop_.id, 1.0, 8.0, 0.5);
    k.s.edit("Loop", |t| {
        t.apply(Op::AddSource(loop_))?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    select(&mut k.s, k.kick, 0);
    k.s.run("item.split_at", json!({ "seconds": 5.0 })).unwrap();
    assert_eq!(items(&k.s, k.drums).len(), 2, "the folder's own item was split with its group");
    // Frozen tracks are refused by name; a folder cannot be frozen, so this is all it needs.
    let mut props = track(&k.s, k.oh).props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    k.s.edit("Freeze", |t| t.apply(Op::SetTrack { id: k.oh, props })).unwrap();
    select(&mut k.s, k.drums, 0);
    let refused = k.s.run("item.toggle_mute", Value::Null).unwrap_err().to_string();
    assert!(refused.contains("“OH” is frozen"), "{refused}");
}

#[test]
fn a_macro_of_locked_steps_is_one_undo_step_and_is_taken_back_whole_when_a_step_fails() {
    let mut k = kit();
    let step = |action: &str, args: Value| MacroStep { action: action.into(), args };
    let macros = Macros::new(vec![
        Macro {
            id: "macro.tighten".into(),
            title: "Tighten".into(),
            steps: vec![step("item.split_at", json!({ "seconds": 4.0 })), step("item.set_fade_in", json!({ "seconds": 0.05 }))],
        },
        Macro {
            id: "macro.too_far".into(),
            title: "Too far".into(),
            steps: vec![step("item.move_by", json!({ "seconds": 0.5 })), step("item.trim_by", json!({ "start": -0.3 }))],
        },
    ]);
    let before = k.s.project().clone();
    select(&mut k.s, k.kick, 0);
    k.s.run_macro(&macros, "macro.tighten").unwrap();
    for id in [k.kick, k.snare, k.oh] {
        let it = items(&k.s, id);
        assert_eq!(it.len(), 2);
        assert_eq!(it[1].fade_in.len, 0.05, "the later piece, selected by the split, got the fade");
    }
    assert_eq!(k.s.undo_title(), Some("Tighten"));
    k.s.undo();
    assert_eq!(k.s.project(), &before, "one step back");
    // The second step trims OH past the start of its file, which starts later: refused,
    // and the move goes too.
    let mut oh = items(&k.s, k.oh)[0].clone();
    oh.content = Content::Audio { source: oh.source().unwrap(), offset: 0.1 };
    k.s.edit("Set up", |t| t.apply(Op::SetItem(oh))).unwrap();
    let before = k.s.project().clone();
    select(&mut k.s, k.kick, 0);
    let refused = k.s.run_macro(&macros, "macro.too_far").unwrap_err().to_string();
    assert!(refused.contains("step 2") && refused.contains("“OH”"), "{refused}");
    assert_eq!(k.s.project(), &before, "nothing is left of the first step");
    assert_eq!(k.s.undo_title(), Some("Set up"));
}

// Render in place and edit groups.

#[test]
fn rendering_a_track_of_a_working_group_in_place_is_refused_and_its_lanes_stay_lined_up() {
    let mut k = kit();
    let why = in_place_refusal(&k.s, k.kick).expect("refused");
    assert!(why.contains("“Kick”") && why.contains("“Drums”") && why.contains("suspend edit groups to render"), "{why}");
    k.s.set_keys([("group.toggle_suspended".to_string(), "⇧⌘G".to_string())].into());
    assert!(in_place_refusal(&k.s, k.kick).unwrap().contains("suspend edit groups (⇧⌘G) to render"));
    assert_eq!(in_place_refusal(&k.s, k.bass), None, "a track in no group renders");
    // Also where the render ends: groups may have been resumed while it ran.
    let before = k.s.project().clone();
    let refused = add_rendered(&mut k.s, "Render", vec![rendered(k.kick, 1.0, 9.0)]).unwrap_err().to_string();
    assert!(refused.contains("“Drums”"), "{refused}");
    assert_eq!(k.s.project(), &before);
    // So a swipe on any of them still reaches all: their lanes are alike.
    let recorded = [k.kick, k.snare, k.oh].map(|track| Recorded {
        track,
        source: source(&format!("take {track}")),
        file_start: 2.0,
        from: 3.0,
        until: 7.0,
    });
    add_captures(&mut k.s, recorded.to_vec()).unwrap();
    let first = track(&k.s, k.snare).lanes[0].id.to_string();
    k.s.run("lanes.activate", json!({ "lane": first, "start": 4.0, "end": 5.0 })).unwrap();
    let place = |s: &Session, id: TrackId| {
        let lanes = track(s, id).lanes.iter();
        lanes.map(|l| l.items.iter().map(|i| (i.start, i.end(), i.mute)).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    assert_eq!(place(&k.s, k.kick), place(&k.s, k.snare));
    assert!(track(&k.s, k.kick).lanes[0].items.iter().any(|i| !i.mute && (i.start, i.end()) == (4.0, 5.0)));
    // Suspended, one track is rendered alone, as any edit then is.
    k.s.run("group.toggle_suspended", Value::Null).unwrap();
    assert_eq!(in_place_refusal(&k.s, k.kick), None);
    add_rendered(&mut k.s, "Render", vec![rendered(k.kick, 1.0, 9.0)]).unwrap();
}

// Render in place and everything that copies, cuts or moves an item.

/// Bass rendered in place: its item from 2 to 10 s is muted under the render, which is on
/// a second lane and is the one heard.
fn rendered_bass() -> (Kit, ItemId) {
    let mut k = kit();
    let added = add_rendered(&mut k.s, "Render", vec![rendered(k.bass, 2.0, 8.0)]).unwrap();
    (k, added[0])
}

fn find(s: &Session, id: ItemId) -> Item {
    s.project().item(id).unwrap().item.clone()
}

fn all_items(s: &Session, id: TrackId) -> Vec<Item> {
    track(s, id).items().cloned().collect()
}

#[test]
fn a_rendered_item_stays_rendered_split_copied_moved_reversed_and_cut_with_time() {
    let (mut k, item) = rendered_bass();
    let select_only = |s: &mut Session, id: ItemId| {
        let sel = &mut s.view_mut().selection;
        (sel.items, sel.tracks) = ([id].into(), Default::default());
    };
    select_only(&mut k.s, item);
    k.s.run("item.split_at", json!({ "seconds": 5.0 })).unwrap();
    assert!(all_items(&k.s, k.bass).iter().filter(|i| i.source() == find(&k.s, item).source()).all(|i| i.rendered));
    assert_eq!(track(&k.s, k.bass).lanes[1].items.len(), 2);
    // Glued back, still one rendered item; glued with what is not rendered, refused.
    k.s.view_mut().selection.items = track(&k.s, k.bass).lanes[1].items.iter().map(|i| i.id).collect();
    k.s.run("item.glue", Value::Null).unwrap();
    assert_eq!(track(&k.s, k.bass).lanes[1].items.len(), 1);
    assert!(find(&k.s, item).rendered);
    for (action, args) in [
        ("item.duplicate", Value::Null),
        ("item.duplicate_to", json!({ "seconds": 20.0 })),
        ("item.toggle_reverse", Value::Null),
        ("item.set_timebase", json!({ "timebase": "musical" })),
    ] {
        select_only(&mut k.s, item);
        k.s.run(action, args).unwrap();
        let rendered = all_items(&k.s, k.bass).iter().filter(|i| i.source() == find(&k.s, item).source()).all(|i| i.rendered);
        assert!(rendered, "{action} keeps the flag");
    }
    let copies = all_items(&k.s, k.bass).iter().filter(|i| i.source() == find(&k.s, item).source()).count();
    assert_eq!(copies, 3);
    // To another lane of its track, and to another track: still played after the fx.
    select_only(&mut k.s, item);
    k.s.run("lane.copy_item", json!({ "item": item.to_string(), "lane": "new" })).unwrap();
    let main = track(&k.s, k.bass).lanes[0].id.to_string();
    k.s.run("lane.move_item", json!({ "item": item.to_string(), "lane": main })).unwrap();
    assert!(track(&k.s, k.bass).lanes[0].items.iter().any(|i| i.id == item && i.rendered));
    k.s.run("group.toggle_suspended", Value::Null).unwrap();
    select_only(&mut k.s, item);
    k.s.run("item.move_by", json!({ "seconds": 0.0, "tracks": -1 })).unwrap();
    let found = k.s.project().item(item).unwrap();
    assert_ne!(found.track.id, k.bass, "it went up a track");
    assert!(found.item.rendered);
}

#[test]
fn time_cut_through_a_rendered_item_keeps_the_flag_on_both_pieces_and_in_what_is_pasted() {
    let (mut k, item) = rendered_bass();
    let rendered_file = find(&k.s, item).source();
    k.s.run("range.set", json!({ "start": 4.0, "end": 5.0 })).unwrap();
    k.s.run("range.cut", Value::Null).unwrap();
    let of_it = |s: &Session| -> Vec<Item> { all_items(s, k.bass).into_iter().filter(|i| i.source() == rendered_file).collect() };
    assert_eq!(of_it(&k.s).len(), 2, "cut in two");
    assert!(of_it(&k.s).iter().all(|i| i.rendered), "both pieces");
    let clip = k.s.clipboard().unwrap();
    let copied = clip.tracks.iter().flat_map(|c| c.lanes.iter().flat_map(|l| &l.items)).filter(|i| i.source() == rendered_file);
    assert!(copied.clone().count() == 1 && copied.clone().all(|i| i.rendered), "and in what was cut");
    k.s.run("cursor.set", json!({ "seconds": 12.0 })).unwrap();
    k.s.run("range.paste", Value::Null).unwrap();
    assert_eq!(of_it(&k.s).len(), 3);
    assert!(of_it(&k.s).iter().all(|i| i.rendered), "what was pasted");
    k.s.run("range.set", json!({ "start": 6.0, "end": 7.0 })).unwrap();
    k.s.run("range.duplicate", Value::Null).unwrap();
    k.s.run("range.insert_silence", Value::Null).unwrap();
    assert!(of_it(&k.s).iter().all(|i| i.rendered), "duplicated and moved on");
}

#[test]
fn a_rendered_item_and_one_that_is_not_are_not_glued() {
    let (mut k, item) = rendered_bass();
    // The original, muted under the render: copied to the render's lane right after it, and
    // made to play there.
    let rendered_lane = track(&k.s, k.bass).lanes[1].id.to_string();
    let original = track(&k.s, k.bass).lanes[0].items[0].clone();
    k.s.run("lane.copy_item", json!({ "item": original.id.to_string(), "lane": rendered_lane, "seconds": 8.0 })).unwrap();
    k.s.run("item.toggle_mute", Value::Null).unwrap();
    k.s.view_mut().selection.items = track(&k.s, k.bass).lanes[1].items.iter().map(|i| i.id).collect();
    assert!(k.s.run("item.glue", Value::Null).is_err(), "a render and what it was made from stay apart");
    assert!(find(&k.s, item).rendered);
}

#[test]
fn a_capture_over_a_rendered_item_lands_on_a_lane_of_its_own_and_the_render_stays() {
    let (mut k, item) = rendered_bass();
    let take = Recorded { track: k.bass, source: source("bass again"), file_start: 3.0, from: 3.0, until: 6.0 };
    let added = add_captures(&mut k.s, vec![take]).unwrap();
    let t = track(&k.s, k.bass);
    assert_eq!(t.lanes.len(), 3, "{:?}", t.lanes.iter().map(|l| &l.name).collect::<Vec<_>>());
    assert!(t.lanes[1].items.iter().any(|i| i.id == item && i.rendered));
    assert!(t.lanes[1].items.iter().all(|i| i.rendered), "the pieces of the render are rendered still");
    let heard: Vec<(f64, f64, bool)> = t.played(None).iter().map(|p| (p.item.start, p.item.end(), p.item.rendered)).collect();
    assert_eq!(heard, [(2.0, 3.0, true), (3.0, 6.0, false), (6.0, 10.0, true)], "the capture is heard over the render");
    assert_eq!(t.played(None)[1].item.id, added[0]);
}
