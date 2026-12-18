//! `track.set_format` (E-8): the channel format of the selected or a named track, one undo
//! step, the fx chain untouched, and the formats that are not there refused in words.

use moody_core::{Error, Session};
use moody_model::*;
use serde_json::json;

/// Tracks "A" (with an fx, selected) and "B".
fn session() -> (Session, [TrackId; 2]) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (mut a, b) = (Track::new("A"), Track::new("B"));
    a.props.fx.push(FxSlot::new(FxKind::builtin("eq")));
    let ids = [a.id, b.id];
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: b })
    })
    .unwrap();
    s.view_mut().selection.tracks = [ids[0]].into();
    (s, ids)
}

fn format(s: &Session, id: TrackId) -> ChannelFormat {
    s.project().track(id).unwrap().props.format
}

fn refused(s: &mut Session, args: serde_json::Value) -> String {
    let before = s.project().clone();
    let why = match s.run("track.set_format", args) {
        Err(Error::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(*s.project(), before);
    why
}

#[test]
fn setting_the_format_is_one_undo_step_and_keeps_the_fx_chain() {
    let (mut s, [a, b]) = session();
    let chain = s.project().track(a).unwrap().props.fx.clone();
    assert_eq!(format(&s, a), ChannelFormat::Stereo, "a new track is stereo");
    s.run("track.set_format", json!({ "format": "mono" })).unwrap();
    assert_eq!(format(&s, a), ChannelFormat::Mono);
    assert_eq!(format(&s, b), ChannelFormat::Stereo, "only the selected track");
    assert_eq!(s.project().track(a).unwrap().props.fx, chain);
    assert!(s.undo());
    assert_eq!(format(&s, a), ChannelFormat::Stereo);
    assert!(s.redo());
    assert_eq!(format(&s, a), ChannelFormat::Mono);
    // By name, and as a number of channels.
    s.run("track.set_format", json!({ "format": "1", "track": b.to_string() })).unwrap();
    assert_eq!(format(&s, b), ChannelFormat::Mono);
    s.run("track.set_format", json!({ "format": "Stereo", "track": b.to_string() })).unwrap();
    assert_eq!(format(&s, b), ChannelFormat::Stereo);
    // The same again changes nothing and is no step.
    let undo = s.undo_title().map(str::to_owned);
    s.run("track.set_format", json!({ "format": "stereo", "track": b.to_string() })).unwrap();
    assert_eq!(s.undo_title().map(str::to_owned), undo);
}

#[test]
fn wider_formats_the_master_and_nonsense_are_refused_in_words() {
    let (mut s, _) = session();
    assert!(refused(&mut s, json!({ "format": "5.1" })).contains("wider than stereo"));
    assert!(refused(&mut s, json!({ "format": "4" })).contains("wider than stereo"));
    assert_eq!(refused(&mut s, json!({ "format": "loud" })), "a track is \"mono\" or \"stereo\", not \"loud\"");
    assert_eq!(refused(&mut s, json!({ "format": "mono", "track": "master" })), "the master is stereo");
    s.view_mut().selection.tracks.clear();
    assert_eq!(refused(&mut s, json!({ "format": "mono" })), "select a track, or name one");
}
