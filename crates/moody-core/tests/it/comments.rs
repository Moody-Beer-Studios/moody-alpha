//! Comments (O-1, O-2): the file's lines merge whatever order they come in, a conversation
//! follows what it is on through splits, glues, deletes and moves of time, undo included,
//! and none of it is an undo step.

use moody_core::{Author, Session, Store};
use moody_model::*;
use serde_json::json;

/// 120 bpm in 4/4: a beat is 0.5 s, 960 ticks; a bar 2 s.
const BEAT: i64 = PPQ;

struct Song {
    s: Session,
    lane: LaneId,
    /// On the one track: 0–4 s, and 6–8 s.
    item: ItemId,
    other: ItemId,
}

fn song() -> Song {
    let mut s = Session::new(Project::new());
    s.set_author(Author { id: AuthorId::new(), name: "Ann".into() });
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 48_000 * 60 };
    let track = Track::new("Gtr");
    let lane = track.lanes[0].id;
    let (item, other) = (Item::new(source.id, 0.0, 4.0, 0.0), Item::new(source.id, 6.0, 2.0, 6.0));
    let (id, other_id) = (item.id, other.id);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })?;
        t.apply(Op::InsertItem { lane, item: other })?;
        let mut props = t.project().props.clone();
        props.sections = vec![Section::new("Verse", 4.0, 4.0), Section::new("Chorus", 8.0, 4.0)];
        t.apply(Op::SetProject { props })
    })
    .unwrap();
    Song { s, lane, item: id, other: other_id }
}

fn on(s: &Session, id: ConversationId) -> Target {
    s.comments().conversation(id).unwrap().on.clone()
}

fn select(s: &mut Session, items: &[ItemId]) {
    s.view_mut().selection.items = items.iter().copied().collect();
}

fn lines(events: &[Event]) -> String {
    events.iter().map(|e| Comments::line(e) + "\n").collect()
}

#[test]
fn two_files_lines_merge_to_the_same_conversations_in_either_order() {
    let mut a = song();
    let mut b = Session::new(a.s.project().clone());
    b.set_author(Author { id: AuthorId::new(), name: "Bo".into() });
    let first = a.s.start_conversation(Target::Items { items: vec![a.item] }, "Too loud here").unwrap();
    // Bo has Ann's first line through the synced folder, and answers it; Ann meanwhile
    // starts another conversation and resolves the first.
    let ann = a.s.take_comment_lines();
    b.set_comments(Comments::read(&lines(&ann)));
    b.reply(first, "Turned it down").unwrap();
    let second = a.s.start_conversation(Target::Bar { at: 8 * BEAT }, "Drums in a bar early?").unwrap();
    a.s.resolve(first).unwrap();
    let (ann, bo) = ([ann, a.s.take_comment_lines()].concat(), b.take_comment_lines());

    let one = Comments::read(&(lines(&ann) + &lines(&bo)));
    let other = Comments::read(&(lines(&bo) + &lines(&ann)));
    // A line read twice, as two copies of the file might give, counts once.
    let twice = Comments::read(&(lines(&ann) + &lines(&bo) + &lines(&ann)));
    assert_eq!(one.conversations(), other.conversations());
    assert_eq!(one.conversations(), twice.conversations());
    assert_eq!(one.conversations().len(), 2);
    assert_eq!(one.conversations()[1].id, second);
    let c = one.conversation(first).unwrap();
    let texts: Vec<&str> = c.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["Too loud here", "Turned it down"]);
    // Ann's resolve came after Bo's reply, by the clock.
    assert!(!c.is_open());
    assert_eq!((one.name(c.messages[0].by), one.name(c.messages[1].by)), (Some("Ann"), Some("Bo")));
}

#[test]
fn a_reply_after_a_resolve_opens_the_conversation_again() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Song, "Mix notes").unwrap();
    a.s.resolve(c).unwrap();
    assert!(!a.s.comments().conversation(c).unwrap().is_open());
    a.s.reply(c, "One more thing").unwrap();
    assert!(a.s.comments().conversation(c).unwrap().is_open());
    a.s.resolve(c).unwrap();
    a.s.reopen(c).unwrap();
    assert!(a.s.comments().conversation(c).unwrap().is_open());
}

#[test]
fn a_comment_is_not_an_undo_step() {
    let mut a = song();
    let undo = a.s.undo_title().map(str::to_string);
    let (revision, dirty) = (a.s.revision(), a.s.dirty());
    a.s.start_conversation(Target::Items { items: vec![a.item] }, "Here").unwrap();
    assert_eq!(a.s.undo_title().map(str::to_string), undo);
    assert_eq!((a.s.revision(), a.s.dirty()), (revision, dirty));
    assert!(a.s.take_changes().iter().all(|c| c.title == "Set up"));
}

#[test]
fn a_split_leaves_a_comment_on_both_pieces_and_undo_takes_the_second_away() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Items { items: vec![a.item] }, "Breath at the end").unwrap();
    a.s.take_comment_lines();
    select(&mut a.s, &[a.item]);
    a.s.run("item.split_at", json!({ "seconds": 1.0 })).unwrap();
    let pieces: Vec<ItemId> =
        a.s.project().lane(a.lane).unwrap().1.items.iter().filter(|i| i.start < 4.0).map(|i| i.id).collect();
    assert_eq!(pieces.len(), 2);
    let Target::Items { items } = on(&a.s, c) else { panic!("on items") };
    assert_eq!(items.iter().copied().collect::<std::collections::BTreeSet<_>>(), pieces.iter().copied().collect());
    // Said in the file, so that the next reader finds it on both too.
    let written = a.s.take_comment_lines();
    assert!(matches!(written.as_slice(), [Event { what: What::Move { .. }, .. }]));

    a.s.undo();
    assert_eq!(on(&a.s, c), Target::Items { items: vec![a.item] });
    a.s.redo();
    assert_eq!(on(&a.s, c), Target::Items { items: items.clone() });
    // The other item, not split, keeps none.
    assert!(!items.contains(&a.other));
}

#[test]
fn a_glue_leaves_a_comment_on_its_second_piece_on_the_glued_item() {
    let mut a = song();
    select(&mut a.s, &[a.item]);
    a.s.run("item.split_at", json!({ "seconds": 1.0 })).unwrap();
    let second = a.s.project().lane(a.lane).unwrap().1.items.iter().find(|i| i.start == 1.0).unwrap().id;
    let c = a.s.start_conversation(Target::Items { items: vec![second] }, "This half").unwrap();
    select(&mut a.s, &[a.item, second]);
    a.s.run("item.glue", json!(null)).unwrap();
    assert!(a.s.project().item(second).is_none());
    assert_eq!(on(&a.s, c), Target::Items { items: vec![second, a.item] });
    assert!(on(&a.s, c).exists_in(a.s.project()));
}

#[test]
fn a_deleted_items_comment_stays_and_comes_back_with_undo() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Items { items: vec![a.item] }, "Retake this").unwrap();
    select(&mut a.s, &[a.item]);
    a.s.run("item.delete", json!(null)).unwrap();
    let conversation = a.s.comments().conversation(c).expect("it stays in the list");
    assert!(!conversation.on.exists_in(a.s.project()));
    assert!(conversation.is_open());
    a.s.undo();
    assert!(on(&a.s, c).exists_in(a.s.project()));
    assert_eq!(on(&a.s, c), Target::Items { items: vec![a.item] });
}

#[test]
fn insert_silence_moves_a_comment_on_a_later_bar_and_undo_puts_it_back() {
    let mut a = song();
    let before = a.s.start_conversation(Target::Bar { at: 2 * BEAT }, "Before").unwrap();
    let after = a.s.start_conversation(Target::Bar { at: 16 * BEAT }, "After").unwrap();
    a.s.run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    a.s.run("range.insert_silence", json!(null)).unwrap();
    assert_eq!(on(&a.s, before), Target::Bar { at: 2 * BEAT });
    assert_eq!(on(&a.s, after), Target::Bar { at: 20 * BEAT });
    a.s.undo();
    assert_eq!(on(&a.s, after), Target::Bar { at: 16 * BEAT });
    a.s.redo();
    assert_eq!(on(&a.s, after), Target::Bar { at: 20 * BEAT });
}

#[test]
fn deleting_all_of_a_stretchs_time_leaves_it_a_bar() {
    let mut a = song();
    // 5 to 7 s, inside the range 4 to 8 s.
    let inside = a.s.start_conversation(Target::Stretch { start: 10 * BEAT, end: 14 * BEAT }, "Inside").unwrap();
    // 2 to 6 s, across its start.
    let across = a.s.start_conversation(Target::Stretch { start: 4 * BEAT, end: 12 * BEAT }, "Across").unwrap();
    a.s.run("range.set", json!({ "start": 4.0, "end": 8.0 })).unwrap();
    a.s.run("range.delete_time", json!(null)).unwrap();
    assert_eq!(on(&a.s, inside), Target::Bar { at: 8 * BEAT });
    assert_eq!(on(&a.s, across), Target::Stretch { start: 4 * BEAT, end: 8 * BEAT });
    a.s.undo();
    assert_eq!(on(&a.s, inside), Target::Stretch { start: 10 * BEAT, end: 14 * BEAT });
}

#[test]
fn a_comment_on_a_bar_of_a_section_goes_with_the_section_when_it_moves() {
    let mut a = song();
    // In the Verse (4–8 s), a bar into it; and in the Chorus (8–12 s).
    let verse = a.s.start_conversation(Target::Bar { at: 12 * BEAT }, "Verse, bar 2").unwrap();
    let chorus = a.s.start_conversation(Target::Bar { at: 16 * BEAT }, "Chorus, bar 1").unwrap();
    let id = a.s.project().props.sections.iter().find(|s| s.name == "Verse").unwrap().id;
    a.s.run("section.move_later", json!({ "id": id.to_string() })).unwrap();
    // The Chorus now 4–8 s, the Verse 8–12 s.
    assert_eq!(on(&a.s, verse), Target::Bar { at: 20 * BEAT });
    assert_eq!(on(&a.s, chorus), Target::Bar { at: 8 * BEAT });
}

#[test]
fn a_change_of_tempo_keeps_a_comment_on_its_beat() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Bar { at: 16 * BEAT }, "Here").unwrap();
    a.s.run("tempo.set", json!({ "bpm": 90.0, "at_bar": 1.0 })).unwrap();
    assert_eq!(on(&a.s, c), Target::Bar { at: 16 * BEAT });
    assert!(a.s.take_comment_lines().iter().all(|e| !matches!(e.what, What::Move { .. })));
}

#[test]
fn a_macro_that_fails_puts_the_comments_back() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Bar { at: 16 * BEAT }, "Here").unwrap();
    a.s.run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    let plan = vec![
        moody_core::Planned { step: "1".into(), action: "range.insert_silence".into(), args: json!(null) },
        moody_core::Planned { step: "2".into(), action: "no.such_action".into(), args: json!(null) },
    ];
    assert!(a.s.run_plan("Two steps", &plan).is_err());
    assert_eq!(on(&a.s, c), Target::Bar { at: 16 * BEAT });
}

#[test]
fn only_the_author_changes_a_message_and_only_the_starter_deletes_a_conversation() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Song, "Frist").unwrap();
    let first = a.s.comments().conversation(c).unwrap().messages[0].id;
    a.s.edit_message(c, first, "First").unwrap();
    let ann = a.s.author().clone();
    a.s.set_author(Author { id: AuthorId::new(), name: "Bo".into() });
    assert!(a.s.edit_message(c, first, "Mine now").is_err());
    assert!(a.s.delete_conversation(c).is_err());
    let reply = a.s.reply(c, "Agreed").unwrap();
    a.s.delete_message(c, reply).unwrap();
    let m = &a.s.comments().conversation(c).unwrap().messages;
    assert_eq!((m.len(), m[0].text.as_str(), m[0].edited), (1, "First", true));
    a.s.set_author(ann);
    a.s.delete_conversation(c).unwrap();
    assert!(a.s.comments().conversations().is_empty());
}

#[test]
fn the_file_is_appended_to_and_read_back_skipping_a_broken_line() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("the_file_is_appended_to_and_read_back").join("Song");
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::create(&dir).unwrap();
    let mut a = song();
    let c = a.s.start_conversation(Target::Song, "One").unwrap();
    store.append_comments(&a.s.take_comment_lines()).unwrap();
    a.s.reply(c, "Two").unwrap();
    store.append_comments(&a.s.take_comment_lines()).unwrap();
    // Half a line, as a sync caught mid-write might leave.
    let mut text = std::fs::read_to_string(store.comments_file()).unwrap();
    text.push_str("{\"id\":\"01");
    std::fs::write(store.comments_file(), text).unwrap();
    let read = store.read_comments().unwrap();
    assert_eq!(read.conversations(), a.s.comments().conversations());
    assert_eq!(read.skipped(), 1);
}

#[test]
fn add_comment_is_on_the_selected_items_else_the_range_else_the_bar_at_the_playhead() {
    let mut a = song();
    // Selected the later item first: the pin goes on the earlier one.
    select(&mut a.s, &[a.other, a.item]);
    a.s.run("comment.add", json!({ "text": "Both of these" })).unwrap();
    let open = a.s.view().conversation.expect("it opens");
    assert_eq!(on(&a.s, open), Target::Items { items: vec![a.item, a.other] });

    select(&mut a.s, &[]);
    a.s.run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    a.s.run("comment.add", json!({ "text": "This stretch" })).unwrap();
    assert_eq!(on(&a.s, a.s.view().conversation.unwrap()), Target::Stretch { start: 8 * BEAT, end: 12 * BEAT });

    a.s.view_mut().range = None;
    a.s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    a.s.run("comment.add", json!({ "text": "Here" })).unwrap();
    assert_eq!(on(&a.s, a.s.view().conversation.unwrap()), Target::Bar { at: 6 * BEAT });

    let verse = a.s.project().props.sections[0].id;
    a.s.run("comment.add", json!({ "text": "The verse", "on": "section", "id": verse.to_string() })).unwrap();
    assert_eq!(on(&a.s, a.s.view().conversation.unwrap()), Target::Section { section: verse });
    a.s.run("comment.add", json!({ "text": "Overall", "on": "song" })).unwrap();
    assert_eq!(a.s.comments().conversations().len(), 5);
    // None of it is an undo step.
    assert_eq!(a.s.undo_title(), Some("Set up"));
    assert!(a.s.run("comment.add", json!({ "text": "  " })).is_err());
}

#[test]
fn resolve_with_none_named_takes_the_open_conversation_and_closes_it() {
    let mut a = song();
    a.s.run("comment.add", json!({ "text": "Fix the click", "on": "song" })).unwrap();
    let c = a.s.view().conversation.unwrap();
    a.s.run("comment.reply", json!({ "text": "Done" })).unwrap();
    a.s.run("comment.resolve", json!(null)).unwrap();
    assert_eq!(a.s.view().conversation, None);
    assert!(!a.s.comments().conversation(c).unwrap().is_open());
    assert!(a.s.run("comment.resolve", json!(null)).is_err());
    a.s.run("comment.reopen", json!({ "conversation": c.to_string() })).unwrap();
    assert!(a.s.comments().conversation(c).unwrap().is_open());
}

#[test]
fn next_and_previous_comment_step_the_playhead_through_the_open_ones() {
    let mut a = song();
    let at = |a: &mut Song, secs: f64, text: &str| {
        a.s.run("comment.add", json!({ "text": text, "on": "bar", "seconds": secs })).unwrap();
        a.s.view().conversation.unwrap()
    };
    let (two, four, six) = (at(&mut a, 2.0, "two"), at(&mut a, 4.0, "four"), at(&mut a, 6.0, "six"));
    a.s.run("comment.resolve", json!({ "conversation": four.to_string() })).unwrap();
    a.s.run("comment.add", json!({ "text": "song", "on": "song" })).unwrap();
    a.s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    a.s.run("comment.next", json!(null)).unwrap();
    assert_eq!((a.s.view().cursor, a.s.view().conversation), (2.0, Some(two)));
    // The resolved one at 4 s is passed over.
    a.s.run("comment.next", json!(null)).unwrap();
    assert_eq!((a.s.view().cursor, a.s.view().conversation), (6.0, Some(six)));
    assert!(a.s.run("comment.next", json!(null)).is_err());
    a.s.run("comment.previous", json!(null)).unwrap();
    assert_eq!(a.s.view().conversation, Some(two));
    // The item's comment is at its start.
    select(&mut a.s, &[a.other]);
    a.s.run("comment.add", json!({ "text": "on the item" })).unwrap();
    let item = a.s.view().conversation.unwrap();
    a.s.run("cursor.set", json!({ "seconds": 5.0 })).unwrap();
    a.s.run("comment.next", json!(null)).unwrap();
    assert_eq!((a.s.view().cursor, a.s.view().conversation), (6.0, Some(six)));
    a.s.run("comment.next", json!(null)).unwrap();
    assert_eq!(a.s.view().conversation, Some(item));
}

#[test]
fn applying_an_arrangement_leaves_a_comment_on_a_bar_where_it_is() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Bar { at: 20 * BEAT }, "Chorus, bar 2").unwrap();
    a.s.run("arrangement.new", json!(null)).unwrap();
    a.s.run("arrangement.add_entry", json!({ "section": "Chorus" })).unwrap();
    a.s.run("arrangement.apply", json!(null)).unwrap();
    assert_eq!(on(&a.s, c), Target::Bar { at: 20 * BEAT });
}

#[test]
fn add_comment_here_is_on_the_range_when_the_place_is_in_it_and_on_that_bar_when_not() {
    let mut a = song();
    a.s.run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    a.s.run("comment.add", json!({ "text": "In it", "on": "here", "seconds": 5.0 })).unwrap();
    assert_eq!(on(&a.s, a.s.view().conversation.unwrap()), Target::Stretch { start: 8 * BEAT, end: 12 * BEAT });
    a.s.run("comment.add", json!({ "text": "Beside it", "on": "here", "seconds": 7.0 })).unwrap();
    assert_eq!(on(&a.s, a.s.view().conversation.unwrap()), Target::Bar { at: 14 * BEAT });
    // Without words there is nothing to add: the window opens a field for them instead.
    assert!(a.s.run("comment.add", json!({ "on": "song" })).is_err());
}

#[test]
fn a_name_after_an_at_is_kept_as_the_authors_id_and_reads_as_their_latest_name() {
    let mut a = song();
    let ann = a.s.author().clone();
    let c = a.s.start_conversation(Target::Song, "Who plays the fill?").unwrap();
    let bo = Author { id: AuthorId::new(), name: "Bo Mila".into() };
    a.s.set_author(bo.clone());
    a.s.reply(c, "Not me. @ann, you?").unwrap();
    let text = a.s.comments().conversation(c).unwrap().messages[1].text.clone();
    assert_eq!(text, format!("Not me. {}, you?", moody_model::name_mark(ann.id)));
    assert_eq!(moody_model::named(&text), vec![ann.id]);
    // The longest name first; a name running on into a word, and an address, are words.
    a.s.set_author(ann.clone());
    let reply = a.s.reply(c, "@Bo Mila yes, ann@home.nl. @Bob?").unwrap();
    let m = a.s.comments().conversation(c).unwrap().messages.iter().find(|m| m.id == reply).unwrap().text.clone();
    assert_eq!(moody_model::named(&m), vec![bo.id]);
    assert_eq!(a.s.comments().plain(&m), "@Bo Mila yes, ann@home.nl. @Bob?");
    // Ann writes under another name since: the message names her by it.
    a.s.set_author(Author { name: "Anna".into(), ..ann });
    a.s.reply(c, "Done").unwrap();
    assert_eq!(a.s.comments().plain(&text), "Not me. @Anna, you?");
}

#[test]
fn the_assistants_answer_is_a_line_by_it_that_says_which_connection_answered() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Song, "@Moody is the chorus loud enough?").unwrap();
    assert_eq!(named(&a.s.comments().conversation(c).unwrap().messages[0].text), [ASSISTANT], "@Moody is kept as its id");
    assert_eq!(
        a.s.comments().plain(&a.s.comments().conversation(c).unwrap().messages[0].text),
        "@Moody is the chorus loud enough?"
    );
    a.s.answer(c, "About 2 dB under the verse, @Ann.", "Claude", None).unwrap();
    let answer = a.s.comments().conversation(c).unwrap().messages[1].clone();
    assert_eq!((answer.by, answer.via.as_deref()), (ASSISTANT, Some("Claude")));
    assert_eq!(named(&answer.text), [a.s.author().id], "its words name people as anyone's do");
    // Read on another computer, it is the same answer by the same author.
    let line = a.s.comments().events().find(|e| e.by == ASSISTANT).map(Comments::line).unwrap();
    assert!(line.contains("\"via\":\"Claude\"") && line.contains("\"name\":\"Moody\""), "{line}");
    let b = Comments::read(&lines(&a.s.comments().events().cloned().collect::<Vec<_>>()));
    assert_eq!(b.conversation(c).unwrap().messages[1].via.as_deref(), Some("Claude"));
    // A reply of a person's has none.
    a.s.reply(c, "Thanks").unwrap();
    assert_eq!(a.s.comments().conversation(c).unwrap().messages[2].via, None);
}

#[test]
fn a_proposal_is_applied_once_as_one_undo_step_with_its_items_selected() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Items { items: vec![a.item] }, "@Moody too loud?").unwrap();
    let proposal =
        Proposal { action: "item.set_gain".into(), args: json!({ "db": -3.0 }), items: vec![a.item], says: "Lower it".into() };
    let m = a.s.answer(c, "Lower it by 3 dB.", "Claude", Some(proposal)).unwrap();
    select(&mut a.s, &[a.other]);
    let steps = a.s.undo_len();
    a.s.apply_proposal(c, m).unwrap();
    assert_eq!(a.s.undo_len(), steps + 1);
    let gain = |s: &Session, id| s.project().item(id).unwrap().item.gain_db;
    assert_eq!((gain(&a.s, a.item), gain(&a.s, a.other)), (-3.0, 0.0), "on its items, not on what was selected");
    let applied = a.s.comments().conversation(c).unwrap().messages[1].applied;
    assert_eq!(applied.map(|(by, _)| by), Some(a.s.author().id));
    assert!(a.s.apply_proposal(c, m).is_err(), "once");
    a.s.undo();
    assert_eq!(gain(&a.s, a.item), 0.0);
}

#[test]
fn a_proposal_is_worked_out_on_a_fork_and_leaves_the_session_as_it_was() {
    let mut a = song();
    let c = a.s.start_conversation(Target::Items { items: vec![a.item] }, "@Moody too loud?").unwrap();
    let proposal =
        Proposal { action: "item.set_gain".into(), args: json!({ "db": -3.0 }), items: vec![a.item], says: "Lower it".into() };
    let m = a.s.answer(c, "Lower it by 3 dB.", "Claude", Some(proposal)).unwrap();
    select(&mut a.s, &[a.other]);
    let (before, steps, revision) = (a.s.project().clone(), a.s.undo_len(), a.s.revision());
    let _ = a.s.take_changes();
    let proposed = a.s.proposed(c, m).unwrap();
    assert_eq!(proposed.item(a.item).unwrap().item.gain_db, -3.0, "the copy has it");
    assert_eq!(proposed.item(a.other).unwrap().item.gain_db, 0.0);
    assert_eq!(a.s.project(), &before, "the song has not");
    assert_eq!((a.s.undo_len(), a.s.revision()), (steps, revision));
    assert!(a.s.take_changes().is_empty(), "nothing for the engine");
    assert_eq!(a.s.view().selection.items.iter().copied().collect::<Vec<_>>(), [a.other], "the selection is kept");
    // Once applied there is nothing to work out.
    a.s.apply_proposal(c, m).unwrap();
    assert!(a.s.proposed(c, m).is_err());
}
