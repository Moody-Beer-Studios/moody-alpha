//! The tools, on a song made in the test: what each says, and what a proposal may be.

use moody_assistant::tools::{Ran, run};
use moody_assistant::{Call, describe};
use moody_core::Session;
use moody_model::*;
use serde_json::json;

/// 120 bpm in 4/4: a bar is 2 s. One track, "Bass", with one audio item from 0 to 4 s.
fn song() -> (Session, ItemId) {
    let mut s = Session::new(Project::new());
    let source =
        Source { id: SourceId::new(), path: "bass.wav".into(), hash: "b".into(), rate: 48_000, channels: 1, frames: 48_000 * 8 };
    let track = Track::new("Bass");
    let lane = track.lanes[0].id;
    let item = Item::new(source.id, 0.0, 4.0, 0.0);
    let id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    (s, id)
}

fn call(name: &str, input: serde_json::Value) -> Call {
    Call { id: "c".into(), name: name.into(), input }
}

fn said(ran: Ran) -> String {
    match ran {
        Ran::Said(text) => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn describe_says_the_songs_tempo_signature_and_tracks() {
    let (s, _) = song();
    let text = said(run(&s, &Target::Song, &call("describe", json!({}))));
    assert!(text.contains("Tempo: 120.0 BPM throughout.") && text.contains("Signature: 4/4 from bar 1."), "{text}");
    assert!(text.contains("- Bass (audio, 1 item, fader +0.0 dB)"), "{text}");
}

#[test]
fn analyse_finds_an_item_by_its_id_or_its_tracks_name_and_says_when_it_has_no_analysis_yet() {
    let (s, id) = song();
    let by_id = said(run(&s, &Target::Song, &call("analyse", json!({ "item": id.to_string() }))));
    assert!(by_id.contains("on track \"Bass\": audio, bar 1 beat 1.00 to bar 3 beat 1.00 (4.00 s)"), "{by_id}");
    assert!(by_id.contains("Its analysis is not done yet."), "{by_id}");
    assert_eq!(said(run(&s, &Target::Song, &call("analyse", json!({ "item": "bass" })))), by_id);
    let on = Target::Items { items: vec![id] };
    assert!(said(run(&s, &on, &call("analyse", json!({})))).starts_with("The conversation is on these items"));
    assert!(matches!(run(&s, &on, &call("analyse", json!({ "track": "Drums" }))), Ran::Failed(_)));
}

#[test]
fn actions_lists_what_can_be_proposed_with_their_arguments_and_not_the_comments() {
    let (s, _) = song();
    let text = said(run(&s, &Target::Song, &call("actions", json!({ "find": "item gain" }))));
    assert!(
        text.contains("- item.set_gain \"Set item gain\", arguments:\n    db (number, required): Level in decibels"),
        "{text}"
    );
    let items = said(run(&s, &Target::Song, &call("actions", json!({ "group": "item" }))));
    assert!(items.contains("- item.set_gain \"Set item gain\"") && !items.contains("track."), "{items}");
    let gain = said(run(&s, &Target::Song, &call("actions", json!({ "group": "item", "find": "gain" }))));
    assert!(gain.contains("item.set_gain") && gain.contains("arguments:") && !gain.contains("track."), "{gain}");
    assert!(said(run(&s, &Target::Song, &call("actions", json!({ "group": "nothing" })))).starts_with("There is no group"));
}

#[test]
fn actions_with_nothing_asked_lists_the_groups_with_a_count_and_a_title_or_two_each() {
    let (s, _) = song();
    let groups = said(run(&s, &Target::Song, &call("actions", json!({}))));
    assert!(groups.lines().any(|l| l.starts_with("- item (") && l.ends_with(", …")), "{groups}");
    assert!(!groups.contains("item.set_gain") && !groups.contains("- comment"), "no ids, and the comments are not proposed");
    assert!(groups.len() < 3_000, "the groups are a small answer: {} bytes", groups.len());
}

#[test]
fn a_proposal_is_checked_against_its_action_and_is_on_the_conversations_items_unless_it_names_others() {
    let (s, id) = song();
    let on = Target::Items { items: vec![id] };
    let propose = |input| run(&s, &on, &call("propose", input));
    match propose(json!({ "action": "item.set_gain", "args": { "db": -3 }, "says": "Lower it" })) {
        Ran::Proposed(p, back) => {
            assert_eq!((p.action.as_str(), p.items.as_slice(), p.says.as_str()), ("item.set_gain", &[id][..], "Lower it"));
            assert!(back.starts_with("Proposed: Lower it."));
        }
        other => panic!("{other:?}"),
    }
    let Ran::Failed(why) = propose(json!({ "action": "item.set_gain", "args": { "db": "loud" }, "says": "x" })) else { panic!() };
    assert!(why.contains("\"db\" must be a number"), "{why}");
    assert!(matches!(propose(json!({ "action": "item.fly", "says": "x" })), Ran::Failed(_)));
    assert!(matches!(propose(json!({ "action": "comment.resolve", "says": "x" })), Ran::Failed(_)));
    assert!(matches!(
        propose(json!({ "action": "item.set_gain", "args": { "db": 1 }, "items": ["Drums"], "says": "x" })),
        Ran::Failed(_)
    ));
}

#[test]
fn a_place_is_said_in_bars_and_beats_and_a_pitch_by_its_name() {
    let tempo = TempoMap::constant(120.0, 4, 4).unwrap();
    assert_eq!(describe::bar_beat(&tempo, 2.75), "bar 2 beat 2.50");
    assert_eq!(
        (describe::pitch_name(60), describe::pitch_name(57), describe::pitch_name(61)),
        ("C4".into(), "A3".into(), "C#4".into())
    );
}
