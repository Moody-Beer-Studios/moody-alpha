use moody_core::{Error, Macro, MacroStep, Macros, Session};
use moody_model::*;
use serde_json::{Value, json};

/// A track with one 4 s item at 1 s, selected.
fn session() -> (Session, ItemId) {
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
    let track = Track::new("Guitar");
    let lane = track.lanes[0].id;
    let item = Item::new(source.id, 1.0, 4.0, 0.0);
    let id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.view_mut().selection.items = [id].into();
    let _ = s.take_changes();
    (s, id)
}

fn step(action: &str, args: Value) -> MacroStep {
    MacroStep { action: action.into(), args }
}

fn macros(list: &[(&str, &str, Vec<MacroStep>)]) -> Macros {
    Macros::new(
        list.iter().map(|(id, title, steps)| Macro { id: (*id).into(), title: (*title).into(), steps: steps.clone() }).collect(),
    )
}

fn items(s: &Session) -> Vec<Item> {
    s.project().all_tracks().into_iter().flat_map(|t| t.items().cloned()).collect()
}

#[test]
fn a_macro_runs_its_steps_in_order_as_one_undo_step() {
    let (mut s, id) = session();
    let m = macros(&[(
        "macro.fades",
        "Short fades",
        vec![step("item.set_fade_in", json!({ "seconds": 0.25 })), step("item.set_fade_out", json!({ "seconds": 0.5 }))],
    )]);
    let before = items(&s);
    s.run_macro(&m, "macro.fades").unwrap();
    let item = s.project().item(id).unwrap().item.clone();
    assert_eq!((item.fade_in.len, item.fade_out.len), (0.25, 0.5));
    assert_eq!(s.undo_title(), Some("Short fades"));
    // The crash journal gets it as one change too.
    let changes = s.take_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].title, "Short fades");

    assert!(s.undo());
    assert_eq!(items(&s), before, "one undo takes back every step");
    assert_eq!(s.undo_title(), Some("Set up"));
    assert!(s.redo());
    let item = s.project().item(id).unwrap().item.clone();
    assert_eq!((item.fade_in.len, item.fade_out.len), (0.25, 0.5));
}

#[test]
fn each_step_sees_what_the_steps_before_it_did() {
    let (mut s, _) = session();
    let m = macros(&[(
        "macro.split_quiet",
        "Split and add a track",
        vec![
            step("cursor.set", json!({ "seconds": 3.0 })),
            step("item.split_at_cursor", Value::Null),
            step("select.none", Value::Null),
            step("track.add", json!({ "name": "After" })),
        ],
    )]);
    s.run_macro(&m, "macro.split_quiet").unwrap();
    assert_eq!(items(&s).len(), 2);
    assert_eq!(s.project().all_tracks().len(), 2);
    assert_eq!(s.undo_title(), Some("Split and add a track"));
    assert!(s.undo());
    assert_eq!(items(&s).len(), 1);
    assert_eq!(s.project().all_tracks().len(), 1);
}

#[test]
fn a_step_that_fails_takes_back_the_whole_macro_and_says_which() {
    let (mut s, id) = session();
    let m = macros(&[(
        "macro.broken",
        "Broken",
        vec![
            step("item.set_gain", json!({ "db": -6.0 })),
            step("track.add", Value::Null),
            step("select.none", Value::Null),
            // Nothing is selected any more.
            step("item.delete", Value::Null),
        ],
    )]);
    let (project, view, revision) = (s.project().clone(), s.view().clone(), s.revision());
    let e = s.run_macro(&m, "macro.broken").unwrap_err();
    assert_eq!(e.to_string(), "Broken: step 4 (Delete items): item.delete has nothing to work on");
    assert_eq!(s.project(), &project);
    assert_eq!(s.view(), &view);
    assert_eq!(s.revision(), revision);
    assert_eq!(s.undo_title(), Some("Set up"));
    assert!(s.take_changes().is_empty(), "nothing reaches the journal");
    assert_eq!(s.project().item(id).unwrap().item.gain_db, 0.0);

    // An action that refuses its arguments while running is the same.
    let m = macros(&[(
        "macro.colour",
        "Colour",
        vec![step("track.add", Value::Null), step("track.set_colour", json!({ "colour": "plum" }))],
    )]);
    let e = s.run_macro(&m, "macro.colour").unwrap_err();
    assert_eq!(e.to_string(), "Colour: step 2 (Set track colour): not a colour: \"plum\"");
    assert_eq!(s.project(), &project);
}

#[test]
fn a_failed_macro_leaves_redo_as_it_was() {
    let (mut s, _) = session();
    s.run("track.add", Value::Null).unwrap();
    assert!(s.undo());
    let m = macros(&[("macro.nothing", "Nothing", vec![step("select.none", Value::Null), step("item.delete", Value::Null)])]);
    assert!(s.run_macro(&m, "macro.nothing").is_err());
    assert_eq!(s.redo_title(), Some("Add track"));
    // One that changes only the view makes no step and leaves redo too.
    let m = macros(&[("macro.cursor", "Cursor", vec![step("cursor.set", json!({ "seconds": 2.0 }))])]);
    s.run_macro(&m, "macro.cursor").unwrap();
    assert_eq!(s.view().cursor, 2.0);
    assert_eq!(s.redo_title(), Some("Add track"));
    assert_eq!(s.undo_title(), Some("Set up"));
}

#[test]
fn a_macro_calls_another_and_circles_are_refused() {
    let (mut s, id) = session();
    let m = macros(&[
        ("macro.fade_in", "Fade in", vec![step("item.set_fade_in", json!({ "seconds": 0.1 }))]),
        ("macro.both", "Both", vec![step("macro.fade_in", Value::Null), step("item.set_fade_out", json!({ "seconds": 0.2 }))]),
        ("macro.a", "A", vec![step("track.add", Value::Null), step("macro.b", Value::Null)]),
        ("macro.b", "B", vec![step("macro.a", Value::Null)]),
        ("macro.me", "Me", vec![step("macro.me", Value::Null)]),
    ]);
    let plan = m.expand(&s, "macro.both").unwrap();
    assert_eq!(
        plan.iter().map(|p| (p.action.as_str(), p.step.as_str())).collect::<Vec<_>>(),
        [("item.set_fade_in", "1.1"), ("item.set_fade_out", "2")]
    );
    s.run_macro(&m, "macro.both").unwrap();
    let item = s.project().item(id).unwrap().item.clone();
    assert_eq!((item.fade_in.len, item.fade_out.len), (0.1, 0.2));
    assert_eq!(s.undo_title(), Some("Both"));

    let tracks = s.project().all_tracks().len();
    let e = s.run_macro(&m, "macro.a").unwrap_err().to_string();
    assert_eq!(e, "A: step 2.1: macros call each other in a circle: macro.a → macro.b → macro.a");
    assert_eq!(s.project().all_tracks().len(), tracks, "nothing ran");
    assert!(m.expand(&s, "macro.me").unwrap_err().to_string().contains("macro.me → macro.me"));
    assert!(!m.enabled(&s, "macro.a"));
}

#[test]
fn steps_are_checked_before_anything_runs() {
    let (s, _) = session();
    let m = macros(&[
        ("macro.unknown", "Unknown", vec![step("item.reverse", Value::Null)]),
        ("macro.args", "Args", vec![step("item.set_gain", json!({ "decibels": 3 }))]),
        ("macro.undo", "Undo", vec![step("track.add", Value::Null), step("edit.undo", Value::Null)]),
        ("macro.missing", "Missing", vec![step("macro.nowhere", Value::Null)]),
        ("macro.given", "Given", vec![step("macro.unknown", json!({ "x": 1 }))]),
    ]);
    let why = |id: &str| m.expand(&s, id).unwrap_err().to_string();
    assert_eq!(why("macro.unknown"), "step 1: there is no action \"item.reverse\"");
    assert_eq!(why("macro.args"), "step 1: item.set_gain: unknown argument \"decibels\"");
    assert_eq!(why("macro.undo"), "step 2: edit.undo works on the history, not the project, and cannot be part of a macro");
    assert_eq!(why("macro.missing"), "step 1: there is no macro \"macro.nowhere\"");
    assert_eq!(why("macro.given"), "step 1: macro.unknown is a macro and takes no arguments");
    assert!(matches!(m.expand(&s, "macro.none"), Err(Error::UnknownAction(_))));
}

#[test]
fn a_macro_is_enabled_when_its_first_action_is() {
    let (mut s, _) = session();
    let m = macros(&[("macro.del", "Delete", vec![step("item.delete", Value::Null)])]);
    assert!(m.enabled(&s, "macro.del"));
    s.view_mut().selection.items.clear();
    assert!(!m.enabled(&s, "macro.del"));
}

#[test]
fn every_m4_edit_can_be_a_step() {
    let s = session().0;
    let ids = [
        "range.cut",
        "range.copy",
        "range.paste",
        "range.delete_time",
        "range.insert_silence",
        "range.duplicate",
        "section.move_to",
        "section.move_earlier",
        "section.move_later",
        "section.duplicate",
        "section.delete_time",
        "item.toggle_reverse",
        "item.split_at_transients",
        "item.set_transient_sensitivity",
        "transients.toggle",
        "cursor.next_transient",
        "cursor.previous_transient",
        "track.hide",
        "track.show",
        "track.show_only",
        "track.show_all",
        "set.save",
        "set.recall",
        "automation.add",
        "automation.set_mode",
        "automation.add_point",
        "automation.clear_range",
        "automation.toggle",
    ];
    for id in ids {
        let def = s.action(id).unwrap_or_else(|| panic!("{id} is not an action"));
        assert!(matches!(def.run, moody_core::Run::Edit(_)), "{id} cannot be a step");
    }
}

#[test]
fn copy_and_paste_time_in_a_macro_is_one_step_and_a_failure_takes_the_copy_back() {
    let (mut s, _) = session();
    let m = macros(&[
        (
            "macro.again",
            "Play it again",
            vec![
                step("range.set", json!({ "start": 1.0, "end": 3.0 })),
                step("range.copy", Value::Null),
                step("cursor.set", json!({ "seconds": 5.0 })),
                step("range.paste", Value::Null),
            ],
        ),
        (
            "macro.broken",
            "Broken",
            vec![
                step("range.set", json!({ "start": 2.0, "end": 4.0 })),
                step("range.cut", Value::Null),
                step("select.none", Value::Null),
                step("item.delete", Value::Null),
            ],
        ),
    ]);
    s.run_macro(&m, "macro.again").unwrap();
    assert_eq!(s.undo_title(), Some("Play it again"));
    let copied = s.clipboard().cloned().expect("the copy is kept");
    assert_eq!(copied.len, 2.0);
    let after = s.project().clone();
    let e = s.run_macro(&m, "macro.broken").unwrap_err();
    assert!(e.to_string().starts_with("Broken: step 4"), "{e}");
    assert_eq!(s.project(), &after);
    assert_eq!(s.clipboard(), Some(&copied), "what was copied before is kept, not the cut's");
    assert!(s.undo());
    assert_eq!(items(&s).len(), 1, "one undo takes the paste back");
}
