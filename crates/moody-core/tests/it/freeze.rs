//! A frozen track (T-7) in the session: what its file holds cannot be edited by accident,
//! the mix on it still can, and unfreezing is one undo step.

use moody_core::{Error, Session};
use moody_model::*;
use serde_json::{Value, json};

/// Two tracks with an item each, "Bass" frozen and selected with its item.
fn session() -> (Session, TrackId, TrackId, ItemId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "h".into(), rate: 48_000, channels: 2, frames: 96_000 };
    let (mut bass, keys) = (Track::new("Bass"), Track::new("Keys"));
    bass.props.fx.push(FxSlot::new(FxKind::Builtin { name: "limiter".into(), params: Default::default() }));
    let (b, k) = (bass.id, keys.id);
    let (bl, kl) = (bass.lanes[0].id, keys.lanes[0].id);
    let item = Item::new(source.id, 0.0, 2.0, 0.0);
    let id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source.clone()))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: bass })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: keys })?;
        t.apply(Op::InsertItem { lane: bl, item })?;
        t.apply(Op::InsertItem { lane: kl, item: Item::new(source.id, 0.0, 2.0, 0.0) })
    })
    .unwrap();
    let props = TrackProps { freeze: Some(Freeze::new(SourceId::new(), "k")), ..s.project().track(b).unwrap().props.clone() };
    s.edit("Freeze “Bass”", |t| t.apply(Op::SetTrack { id: b, props })).unwrap();
    s.view_mut().selection.tracks = [b].into();
    s.view_mut().selection.items = [id].into();
    (s, b, k, id)
}

fn refused(s: &mut Session, id: &str, args: Value) -> String {
    let before = s.project().clone();
    let why = match s.run(id, args) {
        Err(Error::Refused(why)) => why,
        other => panic!("{id} was not refused: {other:?}"),
    };
    assert_eq!(*s.project(), before, "{id} left the project as it was");
    why
}

#[test]
fn what_a_frozen_tracks_file_holds_cannot_be_edited_by_accident() {
    let (mut s, bass, _, _) = session();
    s.view_mut().cursor = 1.0;
    for (id, args) in [
        ("item.move_by", json!({ "seconds": 0.5 })),
        ("item.split_at_cursor", json!({})),
        ("item.set_gain", json!({ "db": -3.0 })),
        ("item.toggle_mute", json!({})),
        ("item.delete", json!({})),
        ("fx.add", json!({ "kind": "eq" })),
        ("track.toggle_phase", json!({})),
        ("fx.toggle_chain_bypass", json!({})),
        ("track.set_format", json!({ "format": "mono" })),
        ("track.toggle_arm", json!({})),
    ] {
        let why = refused(&mut s, id, args);
        assert_eq!(why, "“Bass” is frozen: unfreeze it to change it", "{id}");
    }
    let fx = s.project().track(bass).unwrap().props.fx[0].id;
    refused(&mut s, "fx.set_param", json!({ "fx": fx.to_string(), "param": "ceiling", "value": -6.0 }));
    refused(&mut s, "fx.remove", json!({ "fx": fx.to_string() }));
}

#[test]
fn an_edit_that_reaches_a_frozen_track_among_others_is_refused_whole() {
    let (mut s, _, keys, item) = session();
    let other = s.project().track(keys).unwrap().lanes[0].items[0].id;
    s.view_mut().selection.items = [item, other].into();
    let before = s.project().track(keys).unwrap().lanes[0].items[0].clone();
    refused(&mut s, "item.move_by", json!({ "seconds": 0.25 }));
    assert_eq!(s.project().track(keys).unwrap().lanes[0].items[0], before);
    // Items dropped onto a frozen track are refused too.
    s.view_mut().selection.items = [other].into();
    refused(&mut s, "item.move_by", json!({ "tracks": -1.0 }));
}

#[test]
fn the_mix_on_a_frozen_track_still_works() {
    let (mut s, bass, keys, _) = session();
    s.run("track.set_gain", json!({ "db": -6.0 })).unwrap();
    s.run("track.set_pan", json!({ "pan": 0.5 })).unwrap();
    s.run("track.toggle_mute", json!({})).unwrap();
    s.run("track.toggle_solo", json!({})).unwrap();
    s.run("track.rename", json!({ "name": "Bass DI" })).unwrap();
    s.run("send.add", json!({ "to": keys.to_string() })).unwrap();
    let props = &s.project().track(bass).unwrap().props;
    assert_eq!((props.gain_db, props.pan, props.mute, props.solo), (-6.0, 0.5, true, true));
    assert_eq!(props.sends.len(), 1);
    assert!(props.freeze.is_some());
    // And it can go.
    s.run("track.delete", json!({})).unwrap();
    assert!(s.project().track(bass).is_none());
}

#[test]
fn unfreezing_is_one_undo_step_and_frees_the_track_for_edits() {
    let (mut s, bass, keys, _) = session();
    s.view_mut().selection.tracks = [keys].into();
    assert!(refused(&mut s, "track.unfreeze", json!({})).contains("none of them is frozen"));
    s.view_mut().selection.tracks = [bass].into();
    let frozen = s.project().clone();
    s.run("track.unfreeze", json!({})).unwrap();
    assert!(s.project().track(bass).unwrap().props.freeze.is_none());
    assert_eq!(s.undo_title(), Some("Unfreeze tracks"));
    s.run("item.move_by", json!({ "seconds": 0.5 })).unwrap();
    assert!(s.undo() && s.undo());
    assert_eq!(*s.project(), frozen, "undo freezes it again, with its file");
    // Named by id, as a script would.
    s.view_mut().selection.tracks.clear();
    s.run("track.unfreeze", json!({ "track": bass.to_string() })).unwrap();
    assert!(s.project().track(bass).unwrap().props.freeze.is_none());
}

/// A frozen folder: "Drums" (a limiter) with "Kick" (an eq) and "Snare", which sends to
/// "Room" outside the folder and to "Kick" inside it; "Room" and "Bass" beside it. The
/// folder, Kick, Snare, Room, Bass; Snare's send out and its send inside.
struct Folder {
    s: Session,
    drums: TrackId,
    kick: TrackId,
    snare: TrackId,
    room: TrackId,
    bass: TrackId,
    out: SendId,
    within: SendId,
    /// The project before the folder was frozen.
    live: Project,
}

fn folder() -> Folder {
    let mut s = Session::new(Project::new());
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "h".into(), rate: 48_000, channels: 2, frames: 96_000 };
    let fx = |name: &str| FxSlot::new(FxKind::Builtin { name: name.into(), params: Default::default() });
    let (mut drums, mut kick, mut snare, room, bass) =
        (Track::new("Drums"), Track::new("Kick"), Track::new("Snare"), Track::new("Room"), Track::new("Bass"));
    drums.props.fx.push(fx("limiter"));
    kick.props.fx.push(fx("eq"));
    let (out, within) = (Send::new(room.id, -8.0), Send::new(kick.id, -12.0));
    let ids = (out.id, within.id);
    snare.props.sends = vec![out, within];
    let (d, k, sn, r, b) = (drums.id, kick.id, snare.id, room.id, bass.id);
    let lanes = [kick.lanes[0].id, snare.lanes[0].id, bass.lanes[0].id];
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source.clone()))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track: drums })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track: room })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 2 }, track: bass })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(d), index: 0 }, track: kick })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(d), index: 1 }, track: snare })?;
        for lane in lanes {
            t.apply(Op::InsertItem { lane, item: Item::new(source.id, 0.0, 2.0, 0.0) })?;
        }
        Ok(())
    })
    .unwrap();
    let live = s.project().clone();
    let freeze = Freeze { taps: vec![FreezeTap { track: sn, id: SourceId::new() }], ..Freeze::new(SourceId::new(), "k") };
    let props = TrackProps { freeze: Some(freeze), ..s.project().track(d).unwrap().props.clone() };
    s.edit("Freeze “Drums”", |t| t.apply(Op::SetTrack { id: d, props })).unwrap();
    Folder { s, drums: d, kick: k, snare: sn, room: r, bass: b, out: ids.0, within: ids.1, live }
}

#[test]
fn nothing_heard_of_a_track_inside_a_frozen_folder_can_be_edited_and_the_refusal_names_the_folder() {
    let Folder { mut s, kick, snare, within, room, .. } = folder();
    let item = s.project().track(kick).unwrap().lanes[0].items[0].id;
    s.view_mut().selection.tracks = [kick].into();
    s.view_mut().selection.items = [item].into();
    s.view_mut().cursor = 1.0;
    let fx = s.project().track(kick).unwrap().props.fx[0].id;
    for (id, args) in [
        ("item.move_by", json!({ "seconds": 0.5 })),
        ("item.split_at_cursor", json!({})),
        ("item.delete", json!({})),
        ("fx.add", json!({ "kind": "eq" })),
        ("fx.remove", json!({ "fx": fx.to_string() })),
        ("fx.toggle_chain_bypass", json!({})),
        ("track.toggle_phase", json!({})),
        ("track.set_gain", json!({ "db": -6.0 })),
        ("track.set_pan", json!({ "pan": 0.5 })),
        ("track.toggle_mute", json!({})),
        // A solo inside cannot be honoured: the tracks beside it are in the same file.
        ("track.toggle_solo", json!({})),
        ("track.toggle_arm", json!({})),
        ("send.add", json!({ "to": room.to_string() })),
        ("track.delete", json!({})),
        ("track.move_out", json!({})),
        ("automation.add", json!({ "target": "gain" })),
    ] {
        let why = refused(&mut s, id, args);
        assert_eq!(why, "“Kick” is frozen with “Drums”: unfreeze it there", "{id}");
    }
    // Of Snare: a send between two tracks inside is in the file, whole.
    s.view_mut().selection.tracks = [snare].into();
    for id in ["send.toggle_mute", "send.toggle_pre", "send.remove"] {
        let why = refused(&mut s, id, json!({ "send": within.to_string() }));
        assert_eq!(why, "“Snare” is frozen with “Drums”: unfreeze it there", "{id}");
    }
    refused(&mut s, "send.set_level", json!({ "send": within.to_string(), "db": 0.0 }));
}

#[test]
fn the_folders_own_mix_and_the_level_and_mute_of_a_send_that_leaves_it_stay_free() {
    let Folder { mut s, drums, snare, out, room, bass, .. } = folder();
    s.view_mut().selection.tracks = [drums].into();
    s.run("track.set_gain", json!({ "db": -6.0 })).unwrap();
    s.run("track.set_pan", json!({ "pan": 0.5 })).unwrap();
    s.run("track.toggle_mute", json!({})).unwrap();
    s.run("track.toggle_solo", json!({})).unwrap();
    s.run("send.add", json!({ "to": room.to_string() })).unwrap();
    s.run("track.rename", json!({ "name": "Kit" })).unwrap();
    let props = &s.project().track(drums).unwrap().props;
    assert_eq!((props.gain_db, props.pan, props.mute, props.solo, props.sends.len()), (-6.0, 0.5, true, true, 1));
    assert!(props.freeze.is_some());
    // Its own chain is in its file, as a frozen track's.
    assert_eq!(refused(&mut s, "fx.add", json!({ "kind": "eq" })), "“Kit” is frozen: unfreeze it to change it");
    assert_eq!(refused(&mut s, "track.toggle_phase", json!({})), "“Kit” is frozen: unfreeze it to change it");
    // The send out of it: its level, its mute and its lane.
    s.run("send.set_level", json!({ "send": out.to_string(), "db": -2.0 })).unwrap();
    s.run("send.toggle_mute", json!({ "send": out.to_string() })).unwrap();
    s.view_mut().selection.tracks = [snare].into();
    s.run("automation.add", json!({ "target": format!("send:{out}") })).unwrap();
    let lane = s.project().track(snare).unwrap().automation.lanes[0].id.to_string();
    s.run("automation.add_point", json!({ "lane": lane, "seconds": 1.0, "value": -3.0 })).unwrap();
    assert_eq!(refused(&mut s, "automation.add", json!({ "target": "pan" })), "“Snare” is frozen with “Kit”: unfreeze it there");
    let send = s.project().track(snare).unwrap().props.sends[0].clone();
    assert_eq!((send.gain_db, send.mute), (-2.0, true));
    // Where it is taken and where it goes are in the files; and it cannot go.
    for id in ["send.toggle_pre", "send.remove"] {
        let why = refused(&mut s, id, json!({ "send": out.to_string() }));
        assert_eq!(why, "“Snare” is frozen with “Kit”: unfreeze it there", "{id}");
    }
    // A name and a colour are not heard.
    s.run("track.rename", json!({ "name": "Snare top" })).unwrap();
    // Nothing comes into the folder: no track, and no send from outside, which nothing
    // inside would hear.
    s.view_mut().selection.tracks = [bass].into();
    assert_eq!(
        refused(&mut s, "send.add", json!({ "to": snare.to_string() })),
        "“Snare top” is frozen with “Kit”: unfreeze it there"
    );
    assert_eq!(
        refused(&mut s, "track.move_into", json!({ "parent": drums.to_string() })),
        "“Kit” is frozen: unfreeze it to change it"
    );
    // The folder itself can go, with all in it.
    s.view_mut().selection.tracks = [drums].into();
    s.run("track.delete", json!({})).unwrap();
    assert!(s.project().track(snare).is_none());
}

#[test]
fn freezing_and_unfreezing_a_folder_are_one_undo_step_each_and_leave_a_frozen_track_inside_as_it_was() {
    let Folder { mut s, drums, kick, live, .. } = folder();
    let frozen = s.project().clone();
    assert!(s.undo());
    assert_eq!(*s.project(), live, "undo unfreezes it");
    assert!(s.redo());
    assert_eq!(*s.project(), frozen, "redo freezes it again, with its files");
    s.view_mut().selection.tracks = [drums].into();
    s.run("track.unfreeze", json!({})).unwrap();
    assert_eq!(*s.project(), live);
    assert_eq!(s.undo_title(), Some("Unfreeze tracks"));
    // Unfrozen, what is inside can be edited again; frozen again by undo, it cannot.
    s.view_mut().selection.tracks = [kick].into();
    s.run("track.set_gain", json!({ "db": -6.0 })).unwrap();
    assert!(s.undo() && s.undo());
    assert_eq!(*s.project(), frozen);
    s.view_mut().selection.tracks = [kick].into();
    refused(&mut s, "track.set_gain", json!({ "db": -6.0 }));
    // A track inside frozen on its own before the folder: unfreezing the folder leaves it
    // so, and while the folder is frozen it is not unfrozen from under it.
    let Folder { mut s, drums, kick, .. } = folder();
    s.view_mut().selection.tracks = [drums].into();
    s.run("track.unfreeze", json!({})).unwrap();
    let own = Freeze::new(SourceId::new(), "own");
    let props = TrackProps { freeze: Some(own.clone()), ..s.project().track(kick).unwrap().props.clone() };
    s.edit("Freeze “Kick”", |t| t.apply(Op::SetTrack { id: kick, props })).unwrap();
    let props = TrackProps { freeze: Some(Freeze::new(SourceId::new(), "k")), ..s.project().track(drums).unwrap().props.clone() };
    s.edit("Freeze “Drums”", |t| t.apply(Op::SetTrack { id: drums, props })).unwrap();
    let why = refused(&mut s, "track.unfreeze", json!({ "track": kick.to_string() }));
    assert_eq!(why, "“Kick” is frozen with “Drums”: unfreeze it there");
    s.run("track.unfreeze", json!({ "track": drums.to_string() })).unwrap();
    assert_eq!(s.project().track(kick).unwrap().props.freeze, Some(own));
}

#[test]
fn a_frozen_folder_is_saved_with_its_taps_and_a_document_from_before_reads_and_writes_unchanged() {
    let Folder { s, drums, snare, .. } = folder();
    let text = serde_json::to_string(s.project()).unwrap();
    let read: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(read, *s.project());
    let freeze = read.track(drums).unwrap().props.freeze.clone().unwrap();
    assert_eq!(freeze.taps.len(), 1);
    assert_eq!(freeze.taps[0].track, snare);
    // A frozen track as documents had it: an id and a key, and nothing more when written.
    let (id, old) = (SourceId::new(), |id: SourceId| format!(r#"{{"id":"{id}","key":"00ff"}}"#));
    let freeze: Freeze = serde_json::from_str(&old(id)).unwrap();
    assert_eq!(freeze, Freeze::new(id, "00ff"));
    assert_eq!(serde_json::to_string(&freeze).unwrap(), old(id));
}
