//! The history as the History window shows it: every step, where the project stands among
//! them and where it was saved, and going to any of them.

use moody_core::Session;
use moody_model::*;
use serde_json::json;

/// A session with a track named `Bass` and four pan moves on it: five steps.
fn panned() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    let track = Track::new("Bass");
    let id = track.id;
    s.edit("Add track", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
    s.view_mut().selection.tracks.insert(id);
    for pan in [0.1, 0.2, 0.3, 0.4] {
        s.run("track.set_pan", json!({ "pan": pan })).unwrap();
    }
    (s, id)
}

fn pan(s: &Session, id: TrackId) -> f64 {
    s.project().track(id).unwrap().props.pan
}

#[test]
fn the_lines_are_every_step_oldest_first_with_the_redo_side_after_where_the_project_stands() {
    let (mut s, id) = panned();
    s.undo();
    s.undo();
    assert_eq!(s.history_len(), (5, 3));
    let titles: Vec<String> = (0..5).map(|n| s.history_line(n).unwrap().title).collect();
    let pan_title = titles[1].clone();
    assert_eq!(titles[0], "Add track");
    assert!(titles[1..].iter().all(|t| *t == pan_title), "{titles:?}");
    // The next redo is the line right after the present.
    assert!(s.history_line(5).is_none());
    let line = s.history_line(3).unwrap();
    assert_eq!(line.tracks, vec![id]);
    assert!(line.made > 0);
}

#[test]
fn going_to_a_step_undoes_or_redoes_every_step_between() {
    let (mut s, id) = panned();
    assert!(s.go_to_step(2));
    assert_eq!(s.history_len(), (5, 2));
    assert_eq!(pan(&s, id), 0.1);
    assert!(s.go_to_step(4));
    assert_eq!(pan(&s, id), 0.3);
    // Redo and undo agree with where it went.
    assert!(s.redo());
    assert_eq!(pan(&s, id), 0.4);
    assert!(s.go_to_step(0));
    assert!(s.project().track(id).is_none());
    assert!(!s.go_to_step(0));
}

#[test]
fn a_new_step_made_back_in_time_forgets_the_steps_after_it() {
    let (mut s, id) = panned();
    s.go_to_step(2);
    s.run("track.set_pan", json!({ "pan": -0.5 })).unwrap();
    assert_eq!(s.history_len(), (3, 3));
    assert_eq!(pan(&s, id), -0.5);
}

#[test]
fn where_the_project_was_saved_follows_its_step_and_goes_with_it() {
    let (mut s, id) = panned();
    assert_eq!(s.history_saved().map(|(n, _)| n), Some(0));
    s.go_to_step(3);
    s.mark_saved();
    assert_eq!(s.history_saved().map(|(n, _)| n), Some(3));
    s.go_to_step(5);
    assert_eq!(s.history_saved().map(|(n, _)| n), Some(3));
    s.go_to_step(1);
    assert_eq!(s.history_saved().map(|(n, _)| n), Some(3));
    // The saved state was on the redo side, which a new step forgets.
    s.run("track.set_pan", json!({ "pan": -0.5 })).unwrap();
    assert_eq!(s.history_saved(), None);
    assert_eq!(pan(&s, id), -0.5);
}

fn name(s: &Session, id: TrackId) -> String {
    s.project().track(id).unwrap().props.name.clone()
}

#[test]
fn a_step_says_what_it_changed_in_words() {
    let (s, _) = panned();
    assert_eq!(s.history_changes(2), ["Pan of Bass, R10 → R20"]);
    assert_eq!(s.history_changes(0), ["Added the track Bass"]);
}

#[test]
fn an_early_pan_taken_back_alone_leaves_a_later_rename() {
    let (mut s, id) = panned();
    s.run("track.rename", json!({ "name": "Low end" })).unwrap();
    // The last pan, then the rename: the pan goes alone.
    assert_eq!(s.alone_with(4), Ok(vec![]));
    s.undo_alone(4, false).unwrap();
    assert_eq!(pan(&s, id), 0.3);
    assert_eq!(name(&s, id), "Low end");
    assert!(s.history_line(4).unwrap().gone.is_some());
    assert_eq!(s.history_line(6).unwrap().title, format!("Undo alone: {}", s.history_line(4).unwrap().title));
    // ⌘Z brings it back.
    assert!(s.undo());
    assert_eq!(pan(&s, id), 0.4);
    assert!(s.history_line(4).unwrap().gone.is_none());
}

#[test]
fn a_pan_changed_again_later_asks_for_both_and_takes_them_back_as_one_step() {
    let (mut s, id) = panned();
    s.run("track.rename", json!({ "name": "Low end" })).unwrap();
    // The second pan was panned again twice after.
    assert_eq!(s.alone_with(2), Ok(vec![3, 4]));
    assert!(s.undo_alone(2, false).is_err());
    assert_eq!(pan(&s, id), 0.4, "refused, nothing changed");
    s.undo_alone(2, true).unwrap();
    assert_eq!(pan(&s, id), 0.1);
    assert_eq!(name(&s, id), "Low end");
    assert_eq!(s.undo_title(), Some(format!("Undo alone: {} and 2 later", s.history_line(2).unwrap().title).as_str()));
    assert!(s.undo());
    assert_eq!(pan(&s, id), 0.4);
}

#[test]
fn taking_back_an_added_track_alone_takes_what_was_done_to_it_after() {
    let (mut s, id) = panned();
    assert_eq!(s.alone_with(0), Ok(vec![1, 2, 3, 4]));
    s.undo_alone(0, true).unwrap();
    assert!(s.project().track(id).is_none());
    assert!(s.undo());
    assert_eq!(pan(&s, id), 0.4);
}

#[test]
fn a_step_on_the_redo_side_cannot_go_alone() {
    let (mut s, _) = panned();
    s.undo();
    assert!(s.alone_with(4).is_err());
}

#[test]
fn a_plugins_settings_taken_back_alone_come_back_as_they_were_and_leave_a_later_pan() {
    let (mut s, id) = panned();
    let slot = FxSlot {
        id: FxId::new(),
        kind: FxKind::Plugin { format: PluginFormat::Clap, id: "test.amp".into(), name: "Amp".into(), state: Some("one".into()) },
        bypass: false,
        file: None,
        board: None,
        pads: Vec::new(),
    };
    let fx = slot.id;
    let mut props = s.project().track(id).unwrap().props.clone();
    props.fx.push(slot);
    s.edit("Add fx", |t| t.apply(Op::SetTrack { id, props })).unwrap();
    assert!(s.record_settings(fx, "Amp: Drive", Some("one".into()), Some("two".into())));
    s.run("track.set_pan", json!({ "pan": -0.5 })).unwrap();
    let n = s.history_len().0 - 2;
    assert_eq!(s.history_changes(n), ["The settings of Amp on Bass"]);
    s.undo_alone(n, false).unwrap();
    let state = |s: &Session| match &s.project().track(id).unwrap().props.fx[0].kind {
        FxKind::Plugin { state, .. } => state.clone(),
        FxKind::Builtin { .. } => None,
    };
    assert_eq!(state(&s).as_deref(), Some("one"));
    assert_eq!(pan(&s, id), -0.5);
    assert_eq!(s.take_loads(), vec![(fx, Some("one".to_string()))]);
    assert!(s.undo());
    assert_eq!(state(&s).as_deref(), Some("two"));
}

#[test]
fn over_its_limit_the_history_lets_the_oldest_steps_go_and_keeps_the_newest() {
    let (mut s, id) = panned();
    let limit = s.history_bytes() * 3 / 5;
    s.set_history_limit(limit);
    assert!(s.history_len().0 < 5, "{:?}", s.history_len());
    assert!(s.history_bytes() <= limit);
    assert_eq!(s.history_let_go(), 5 - s.history_len().0);
    // The track was added in a step let go: undoing everything leaves it.
    s.go_to_step(0);
    assert!(s.project().track(id).is_some());
    s.go_to_step(s.history_len().0);
    assert_eq!(pan(&s, id), 0.4);
    // However small the limit, the newest step stays for undo.
    s.set_history_limit(0);
    assert_eq!(s.history_len(), (1, 1));
    assert!(s.undo());
    assert_eq!(pan(&s, id), 0.3);
}

#[test]
fn the_project_as_saved_after_a_step_let_go_is_the_start_and_before_it_is_no_line() {
    let (mut s, _) = panned();
    s.go_to_step(1);
    s.mark_saved();
    s.go_to_step(5);
    // A byte under what it takes lets one step go.
    s.set_history_limit(s.history_bytes() - 1);
    assert_eq!((s.history_len().0, s.history_let_go()), (4, 1));
    assert_eq!(s.history_saved().map(|(n, _)| n), Some(0));
    s.set_history_limit(s.history_bytes() - 1);
    assert_eq!(s.history_len().0, 3);
    assert_eq!(s.history_saved(), None);
}

#[test]
fn a_macro_and_a_step_taken_back_alone_are_whole_when_the_limit_is_tight() {
    let (mut s, id) = panned();
    s.set_history_limit(0);
    let plan = [
        moody_core::Planned { step: "1".into(), action: "track.set_pan".into(), args: json!({ "pan": 0.5 }) },
        moody_core::Planned { step: "2".into(), action: "track.set_pan".into(), args: json!({ "pan": 0.6 }) },
    ];
    s.run_plan("Two pans", &plan).unwrap();
    assert_eq!(s.history_len(), (1, 1));
    assert!(s.undo());
    assert_eq!(pan(&s, id), 0.4);
}
