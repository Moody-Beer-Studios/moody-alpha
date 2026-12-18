//! Comments in the window (O-1, step 3): pins on items and headers, and the conversation
//! that opens at a pin. None of it is an undo step.

use super::*;
use moody_model::{ConversationId, Target};
use moody_ui::{GlobalLane, PinOn};
use serde_json::json;

/// A new conversation on the item of the first track, sent: its id.
fn comment_on_first_item(rig: &mut Rig, text: &str) -> ConversationId {
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::C, ALT);
    rig.text(text);
    rig.key(Key::Enter, NONE);
    rig.app.session().view().conversation.expect("it stays open once sent")
}

fn open(rig: &Rig) -> Option<moody_ui::ConversationLayout> {
    rig.app.conversation_layout()
}

#[test]
fn alt_c_with_one_item_selected_a_line_and_enter_leave_one_open_conversation_on_it_and_no_undo_step() {
    let mut rig = Rig::new("comment-alt-c");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    let item = rig.items(0)[0].id;
    let undo = rig.undo_title();
    rig.key(Key::C, ALT);
    let new = open(&rig).expect("the field opens at once");
    assert_eq!(new.conversation, None, "nothing exists until it is sent");
    assert!(rig.app.session().comments().conversations().is_empty());
    rig.text("Breath at the end");
    rig.key(Key::Enter, NONE);

    let all = rig.app.session().comments().conversations();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].on, Target::Items { items: vec![item] });
    assert!(all[0].is_open());
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(all[0].id), "it stays open, for an answer");
    assert_eq!(rig.undo_title(), undo, "a comment is not an undo step");
    assert_eq!(rig.app.message(), "Comment on comment-alt-c-one");
    // Its pin is in the item's lower right corner.
    let pins = rig.app.comment_pins();
    let body = rig.item_rect(0, 0);
    assert!(pins.len() == 1 && body.contains_rect(pins[0].rect) && pins[0].rect.center().x > body.center().x, "{pins:?}");
    let layout = open(&rig).unwrap();
    assert!(rig.texts_in(layout.rect).iter().any(|t| t == "Breath at the end"));
    // The field is empty again; what was sent is a line of the file.
    rig.text("And the click");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.session().comments().conversations()[0].messages.len(), 2);
}

#[test]
fn a_click_on_its_pin_with_the_split_tool_opens_it_and_splits_nothing() {
    let mut rig = Rig::new("comment-pin-split");
    let id = comment_on_first_item(&mut rig, "Too loud");
    let close = open(&rig).unwrap().close;
    rig.click(close.center(), NONE);
    assert!(open(&rig).is_none(), "the cross closes it");
    rig.key(Key::Num3, NONE);
    let items = rig.items(0).len();
    let pin = rig.app.comment_pins()[0].rect.center();
    rig.click(pin, NONE);
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(id));
    assert_eq!(rig.items(0).len(), items, "the Split tool split nothing");
    assert_eq!(rig.selected(), 1, "it selects nothing: the item selected before stays the selection");
}

#[test]
fn resolve_takes_the_pin_away_and_the_conversation_stays() {
    let mut rig = Rig::new("comment-resolve");
    let id = comment_on_first_item(&mut rig, "Fix the fade");
    let resolve = open(&rig).and_then(|l| l.resolve).expect("an existing one has Resolve");
    rig.click(resolve.center(), NONE);
    assert!(open(&rig).is_none(), "it closes");
    assert!(rig.app.comment_pins().is_empty(), "and its pin goes");
    let c = rig.app.session().comments().conversation(id).expect("it stays");
    assert!(!c.is_open());
}

#[test]
fn escape_before_the_first_message_leaves_nothing_and_a_press_beside_keeps_what_was_typed() {
    let mut rig = Rig::new("comment-escape");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::C, ALT);
    rig.text("Never mind");
    rig.key(Key::Escape, NONE);
    assert!(open(&rig).is_none());
    assert!(rig.app.session().comments().conversations().is_empty());
    assert_eq!(rig.selected(), 1, "Escape closed the field and left the selection");

    let id = comment_on_first_item(&mut rig, "First");
    rig.text("half a rep");
    // A press beside it closes it, and goes on to what it lands on: the playhead.
    let ruler = pos2(rig.at(0.2, 0, 0.0).x, rig.app.layout().ruler.center().y);
    assert!(!open(&rig).unwrap().rect.contains(ruler));
    rig.click(ruler, NONE);
    assert!(open(&rig).is_none());
    assert!((rig.app.session().view().cursor - 0.2).abs() < 0.05, "the press went on to the ruler");
    rig.click(rig.app.comment_pins()[0].rect.center(), NONE);
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(id));
    rig.text("ly");
    rig.key(Key::Enter, NONE);
    let texts: Vec<String> =
        rig.app.session().comments().conversation(id).unwrap().messages.iter().map(|m| m.text.clone()).collect();
    assert_eq!(texts, ["First", "half a reply"]);
}

#[test]
fn a_comment_on_a_track_has_its_pin_after_the_name_and_the_name_gives_way() {
    let mut rig = Rig::new("comment-track");
    let track = rig.track_ids()[1];
    let name = rig.head(1).name;
    rig.app.session_mut().run("comment.add", json!({ "text": "Retune", "on": "track", "id": track.to_string() })).unwrap();
    rig.key(Key::Escape, NONE);
    let head = rig.head(1);
    let room = head.comments.expect("the header has room for the pin");
    assert!(head.name.right() < name.right() && head.name.right() <= room.left());
    let pins = rig.app.comment_pins();
    assert!(pins.len() == 1 && pins[0].on == PinOn::Header && head.rect.contains_rect(pins[0].rect));
    rig.click(pins[0].rect.center(), NONE);
    assert!(open(&rig).is_some_and(|l| l.conversation.is_some()));
    assert!(!rig.selected_track_ids().contains(&track), "it selects no track");
}

#[test]
fn the_lines_go_into_the_project_folder_once_it_has_one() {
    let mut rig = Rig::new("comment-file");
    comment_on_first_item(&mut rig, "Keep this");
    rig.key(Key::Escape, NONE);
    rig.key(Key::S, CMD);
    let store = rig.app.store().expect("saved, it has a folder").clone();
    rig.frame(vec![], NONE);
    let read = store.read_comments().unwrap();
    assert_eq!(read.conversations().len(), 1);
    assert_eq!(read.conversations()[0].messages[0].text, "Keep this");
    assert!(read.name(read.conversations()[0].by).is_some_and(|n| !n.is_empty()), "the author has a name");
}

#[test]
fn the_name_in_the_settings_is_the_one_a_comment_carries() {
    let test = "comment-name";
    let files = vec![wav(&format!("{test}-one.wav"))];
    let mut rig = Rig::open_with_files(test, files, None, Some("comment_name = \"Ann\"\n"));
    let id = comment_on_first_item(&mut rig, "Mine");
    let comments = rig.app.session().comments();
    let by = comments.conversation(id).unwrap().messages[0].by;
    assert_eq!(comments.name(by), Some("Ann"));
    assert!(rig.texts_in(open(&rig).unwrap().messages).contains(&"Ann".to_string()));
}

/// The conversations of the project, in the order they were started.
fn all(rig: &Rig) -> Vec<moody_model::Conversation> {
    rig.app.session().comments().conversations().to_vec()
}

#[test]
fn a_comment_on_a_bar_brings_the_comments_lane_with_its_pole_pin_and_first_words() {
    let mut rig = Rig::new("comment-lane-bar");
    assert!(!rig.app.shown_lanes().has(GlobalLane::Comments), "hidden until a comment is on time");
    rig.stand_at(2.0);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.selected(), 0, "nothing selected: the comment is on the bar at the playhead");
    rig.key(Key::C, ALT);
    assert!(rig.app.shown_lanes().has(GlobalLane::Comments), "it opens with the field");
    rig.text("Drums in a bar early");
    rig.key(Key::Enter, NONE);
    rig.key(Key::Escape, NONE);
    let c = &all(&rig)[0];
    assert!(matches!(c.on, Target::Bar { .. }));
    let lane = rig.app.layout().comments;
    let pins = rig.app.comment_pins();
    assert!(pins.len() == 1 && pins[0].on == PinOn::Lane && lane.contains_rect(pins[0].rect), "{pins:?} {lane:?}");
    assert!((pins[0].rect.left() - rig.in_comments(2.0).x).abs() < 2.0, "the pin is at its bar");
    let words = rig.texts_in(lane).join(" ");
    assert!(words.contains("Drums in a bar"), "{words}");
    // A click on its pin opens it, and leaves the playhead where it is.
    rig.click(rig.in_comments(4.0), NONE);
    let cursor = rig.cursor();
    rig.click(pins[0].rect.center(), NONE);
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(c.id));
    assert_eq!(rig.cursor(), cursor);
}

#[test]
fn a_double_click_in_the_comments_lane_opens_one_on_that_place_or_on_the_range_it_is_in() {
    let mut rig = Rig::new("comment-lane-double");
    rig.palette("Show or hide a global lane", &["comments"]);
    assert!(rig.app.shown_lanes().has(GlobalLane::Comments));
    let cursor = rig.cursor();
    rig.double_click(rig.in_comments(3.0));
    assert!(open(&rig).is_some_and(|l| l.conversation.is_none()), "a new one, before its first message");
    assert_eq!(rig.cursor(), cursor, "the playhead goes back to where the first click found it");
    rig.text("Here");
    rig.key(Key::Enter, NONE);
    rig.key(Key::Escape, NONE);
    let tempo = rig.app.session().project().props.tempo.clone();
    assert_eq!(all(&rig)[0].on, Target::Bar { at: moody_core::ticks_at(&tempo, 3.0) });

    rig.app.session_mut().run("range.set", json!({ "start": 4.0, "end": 6.0 })).unwrap();
    rig.double_click(rig.in_comments(5.0));
    rig.text("This stretch");
    rig.key(Key::Enter, NONE);
    rig.key(Key::Escape, NONE);
    let (start, end) = (moody_core::ticks_at(&tempo, 4.0), moody_core::ticks_at(&tempo, 6.0));
    assert_eq!(all(&rig)[1].on, Target::Stretch { start, end });
    assert_eq!(rig.app.comment_pins().iter().filter(|p| p.on == PinOn::Lane).count(), 2);
    assert!(rig.texts_in(rig.app.layout().comments).join(" ").contains("This stretch"));
}

#[test]
fn add_comment_from_the_comments_lanes_menu_is_on_the_place_clicked() {
    let mut rig = Rig::new("comment-lane-menu");
    rig.palette("Show or hide a global lane", &["comments"]);
    rig.right_click(rig.in_comments(5.0), NONE);
    assert!(rig.menu_ids().contains(&"comment.add"), "{:?}", rig.menu_ids());
    rig.choose("Add comment");
    rig.text("From the menu");
    rig.key(Key::Enter, NONE);
    let tempo = rig.app.session().project().props.tempo.clone();
    let at = match all(&rig)[0].on {
        Target::Bar { at } => moody_core::secs_at(&tempo, at),
        ref other => panic!("{other:?}"),
    };
    assert!((at - 5.0).abs() < 0.3, "{at}");
}

#[test]
fn a_comment_on_a_section_has_its_pin_at_the_sections_end() {
    let mut rig = Rig::new("comment-section");
    rig.app.session_mut().run("section.add", json!({ "at_bar": 2 })).unwrap();
    let id = rig.app.session().project().props.sections[0].id;
    rig.app.session_mut().run("comment.add", json!({ "text": "Too long", "on": "section", "id": id.to_string() })).unwrap();
    rig.key(Key::Escape, NONE);
    let pins = rig.app.comment_pins();
    let block = rig.section_rect(&rig.app.session().project().props.sections[0].name.clone());
    assert!(pins.len() == 1 && pins[0].on == PinOn::Section, "{pins:?}");
    assert!(block.expand(1.0).contains_rect(pins[0].rect) && pins[0].rect.center().x > block.center().x, "{pins:?} {block:?}");
    assert!(pins[0].rect.right() <= block.right() - 6.0, "the last points still resize the section");
    rig.click(pins[0].rect.center(), NONE);
    assert!(open(&rig).is_some_and(|l| l.conversation.is_some()));
    assert!(rig.app.session().view().selection.items.is_empty());
}

#[test]
fn next_comment_brings_a_hidden_comments_lane_back() {
    let mut rig = Rig::new("comment-lane-next");
    rig.app.session_mut().run("comment.add", json!({ "text": "Late", "on": "bar", "seconds": 6.0 })).unwrap();
    rig.key(Key::Escape, NONE);
    assert!(rig.app.shown_lanes().has(GlobalLane::Comments), "opened, its lane came");
    rig.palette("Show or hide a global lane", &["comments"]);
    assert!(!rig.app.shown_lanes().has(GlobalLane::Comments));
    rig.app.session_mut().run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    rig.palette("Next comment", &[]);
    assert!(rig.app.shown_lanes().has(GlobalLane::Comments));
    assert!(open(&rig).is_some_and(|l| l.conversation.is_some()));
}

// The list (step 5): the Comments window, its filters and what was read.

/// Opens the Comments window, inside the main one where the rig gives no windows.
fn show_list(rig: &mut Rig) -> moody_ui::CommentListLayout {
    rig.palette("Show or hide the comments", &[]);
    rig.app.comment_list_layout().expect("the list is shown")
}

/// A conversation started by somebody else, as a synced file brings it.
fn by_someone_else(rig: &mut Rig, args: serde_json::Value) -> ConversationId {
    let me = rig.app.session().author().clone();
    rig.app.session_mut().set_author(moody_core::Author { id: moody_model::AuthorId::new(), name: "Joris".into() });
    rig.app.session_mut().run("comment.add", args).unwrap();
    let id = rig.app.session().view().conversation.unwrap();
    rig.app.session_mut().view_mut().conversation = None;
    rig.app.session_mut().set_author(me);
    rig.frame(vec![], NONE);
    id
}

#[test]
fn the_list_lies_in_the_order_of_the_song_and_a_click_on_a_row_goes_there() {
    let mut rig = Rig::new("comment-list-order");
    let (track, item) = (rig.track_ids()[0], rig.items(1)[0].clone());
    let run = |rig: &mut Rig, args: serde_json::Value| {
        rig.app.session_mut().run("comment.add", args).unwrap();
        rig.app.session().view().conversation.unwrap()
    };
    let late = run(&mut rig, json!({ "text": "Late", "on": "bar", "seconds": 6.0 }));
    let on_item = run(&mut rig, json!({ "text": "The breath", "on": "items", "id": item.id.to_string() }));
    let on_track = run(&mut rig, json!({ "text": "Retune", "on": "track", "id": track.to_string() }));
    let song = run(&mut rig, json!({ "text": "Fade or cold?", "on": "song" }));
    rig.key(Key::Escape, NONE);
    let list = show_list(&mut rig);
    let rows: Vec<ConversationId> = list.rows.iter().map(|(id, _)| *id).collect();
    assert_eq!(rows, [song, on_track, on_item, late], "the song's, the tracks', then by time");
    let texts = rig.texts_in(list.rows[0].1);
    assert!(texts.contains(&"The song".to_string()) && texts.contains(&"as a whole".to_string()), "{texts:?}");
    assert!(rig.texts_in(list.filters[0].1).contains(&"Open 4".to_string()));

    // A row goes to its item: the playhead to its start, the item selected, it opens.
    rig.playhead_to(0.0);
    let row = list.rows[2].1;
    rig.click(row.center(), NONE);
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(on_item));
    assert_eq!(rig.selected_items(), [item.id].into());
    assert!((rig.cursor() - item.start).abs() < 1e-6, "{}", rig.cursor());
    assert!(rig.app.comment_list_layout().is_some(), "the list stays open");
}

#[test]
fn the_filter_shows_the_resolved_ones_and_their_pins_pale() {
    let mut rig = Rig::new("comment-list-filter");
    let id = comment_on_first_item(&mut rig, "Fixed?");
    rig.click(open(&rig).unwrap().resolve.unwrap().center(), NONE);
    assert!(rig.app.comment_pins().is_empty());
    let list = show_list(&mut rig);
    assert!(list.rows.is_empty(), "Open lists none");
    assert!(rig.texts_in(list.list).iter().any(|t| t.starts_with("No comments")));
    let resolved = list.filters.iter().find(|(f, _)| *f == moody_ui::CommentFilter::Resolved).unwrap().1;
    rig.click(resolved.center(), NONE);
    let list = rig.app.comment_list_layout().unwrap();
    assert_eq!(list.rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [id]);
    assert!(rig.texts_in(list.rows[0].1).contains(&"resolved".to_string()));
    assert_eq!(rig.app.comment_pins().len(), 1, "the timeline pins it too, pale");
}

#[test]
fn pins_hides_every_pin_and_the_lane_and_a_comment_opened_brings_them_back() {
    let mut rig = Rig::new("comment-list-pins");
    rig.app.session_mut().run("comment.add", json!({ "text": "Late", "on": "bar", "seconds": 6.0 })).unwrap();
    rig.key(Key::Escape, NONE);
    assert!(rig.app.shown_lanes().has(GlobalLane::Comments));
    let list = show_list(&mut rig);
    rig.click(list.pins.center(), NONE);
    assert!(!rig.app.comments_shown());
    assert!(rig.app.comment_pins().is_empty() && !rig.app.shown_lanes().has(GlobalLane::Comments));
    assert_eq!(rig.app.message(), "Hid the comments: their pins and their lane");
    rig.app.session_mut().run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    rig.palette("Next comment", &[]);
    assert!(rig.app.comments_shown() && rig.app.shown_lanes().has(GlobalLane::Comments));
    assert_eq!(rig.app.comment_pins().len(), 1);
}

#[test]
fn what_somebody_else_wrote_is_new_until_it_is_opened_and_the_status_line_says_so() {
    let mut rig = Rig::new("comment-list-new");
    let id = by_someone_else(&mut rig, json!({ "text": "Riffage drags", "on": "bar", "seconds": 4.0 }));
    comment_on_first_item(&mut rig, "Mine is never new");
    rig.key(Key::Escape, NONE);
    assert!(rig.status().contains(&"1 new".to_string()), "{:?}", rig.status());
    let piece = rig.app.layout().status_piece("comments").expect("the piece is drawn");
    rig.click(piece.center(), NONE);
    let list = rig.app.comment_list_layout().expect("a click on it opens the list");
    let row = list.rows.iter().find(|(c, _)| *c == id).unwrap().1;
    assert!(rig.texts_in(row).contains(&"new".to_string()));
    rig.click(row.center(), NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.layout().status_piece("comments").is_none(), "read once opened");
    let row = rig.app.comment_list_layout().unwrap().rows.iter().find(|(c, _)| *c == id).unwrap().1;
    assert!(!rig.texts_in(row).contains(&"new".to_string()));

    // What was read is kept with the view.
    rig.key(Key::S, CMD);
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    let reopened = Rig::open("comment-list-new-reopened", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.session().comments().conversations().len(), 2);
    assert!(reopened.app.layout().status_piece("comments").is_none(), "still read");
}

#[test]
fn in_a_window_of_its_own_a_click_on_a_row_opens_the_conversation_in_the_main_window() {
    let mut rig = Rig::new("comment-list-window");
    rig.own_windows();
    let id = comment_on_first_item(&mut rig, "Over there");
    rig.key(Key::Escape, NONE);
    rig.palette("Show or hide the comments", &[]);
    assert!(rig.windows().contains(&"Comments".to_string()), "{:?}", rig.windows());
    rig.enter("Comments");
    let list = rig.app.comment_list_layout().expect("drawn in its window");
    let texts = rig.texts_in(list.rows[0].1);
    assert!(texts.iter().any(|t| t.ends_with("  Over there")), "who wrote it, then the words: {texts:?}");
    rig.click(list.rows[0].1.center(), NONE);
    rig.leave();
    rig.frame(vec![], NONE);
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(id), "the press there does not close it here");
    // The field has the keys while it is open: Escape closes it, then ⌘5 is the window's.
    rig.key(Key::Escape, NONE);
    rig.key(Key::Num5, CMD);
    assert!(!rig.windows().contains(&"Comments".to_string()), "⌘5 hides it again");
}

// A message's menu, and the top bar's switch (step 6).

/// The rect of the `n`th message of the open conversation.
fn message(rig: &Rig, n: usize) -> eframe::egui::Rect {
    rig.app.conversation_messages()[n].1
}

#[test]
fn edit_message_puts_its_words_in_the_field_and_enter_keeps_the_change() {
    let mut rig = Rig::new("comment-edit");
    let id = comment_on_first_item(&mut rig, "Breath at the end");
    rig.right_click(message(&rig, 0).center(), NONE);
    let lines: Vec<String> = (rig.app.context_menu().unwrap().into_iter())
        .filter_map(|item| match item {
            moody_ui::MenuItem::Action { title, .. } => Some(title),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["Edit message", "Delete message", "Delete conversation"]);
    rig.choose("Edit message");
    assert_eq!(open(&rig).and_then(|l| l.conversation), Some(id), "choosing in the menu leaves it open");
    assert!(rig.texts_in(open(&rig).unwrap().field).iter().any(|t| t == "Breath at the end"), "its words are in the field");
    rig.key(Key::End, NONE);
    rig.text("s");
    rig.key(Key::Enter, NONE);
    let c = rig.app.session().comments().conversation(id).unwrap().clone();
    assert_eq!((c.messages.len(), c.messages[0].text.as_str(), c.messages[0].edited), (1, "Breath at the ends", true));
    assert!(rig.texts_in(open(&rig).unwrap().messages).iter().any(|t| t.contains("edited")));

    // Escape while changing it leaves it as it was, and the conversation open.
    rig.right_click(message(&rig, 0).center(), NONE);
    rig.choose("Edit message");
    rig.text("!!");
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.session().comments().conversation(id).unwrap().messages[0].text, "Breath at the ends");
    assert!(open(&rig).is_some(), "Escape only stopped the change");
}

#[test]
fn delete_message_and_delete_conversation_are_for_whoever_wrote_them() {
    let mut rig = Rig::new("comment-delete");
    let theirs = by_someone_else(&mut rig, json!({ "text": "Riffage drags", "on": "bar", "seconds": 4.0 }));
    rig.app.session_mut().run("comment.reply", json!({ "conversation": theirs.to_string(), "text": "Agreed" })).unwrap();
    rig.frame(vec![], NONE);
    // Theirs has no menu; my reply has Edit and Delete but not the whole conversation.
    rig.right_click(message(&rig, 0).center(), NONE);
    assert!(rig.app.context_menu().is_none(), "somebody else's message in somebody else's conversation");
    rig.right_click(message(&rig, 1).center(), NONE);
    let ids = rig.menu_ids();
    assert_eq!(ids, ["comment.edit", "comment.delete"]);
    rig.choose("Delete message");
    assert_eq!(rig.app.session().comments().conversation(theirs).unwrap().messages.len(), 1);

    let mine = comment_on_first_item(&mut rig, "Mine");
    rig.right_click(message(&rig, 0).center(), NONE);
    rig.choose("Delete conversation");
    assert!(rig.app.session().comments().conversation(mine).is_none());
    assert!(open(&rig).is_none(), "the deleted one closes");
    assert!(rig.app.session().comments().conversation(theirs).is_some());
}

#[test]
fn the_top_bars_comments_button_shows_and_hides_them_and_has_a_dot_for_what_is_new() {
    let mut rig = Rig::new("comment-top-bar");
    let item = rig.items(0)[0].id.to_string();
    by_someone_else(&mut rig, json!({ "text": "Too loud", "on": "items", "id": item }));
    let button = rig.app.layout().bar.comments.expect("the bar has room for it");
    let pins = rig.app.comment_pins().len();
    assert_eq!(pins, 1);
    rig.click(button.center(), NONE);
    assert!(!rig.app.comments_shown() && rig.app.comment_pins().is_empty());
    assert!(rig.app.layout().status_piece("comments").is_none(), "hidden, the status line says nothing");
    rig.look_at("top-bar-hidden", button.expand(6.0));
    rig.click(button.center(), NONE);
    assert!(rig.app.comments_shown() && rig.app.comment_pins().len() == 1);
    assert!(rig.app.comment_list_layout().is_none(), "it does not open the list");
}

/// Writes a reply as somebody else, under `name` and the id they have.
fn reply_as(rig: &mut Rig, who: &moody_core::Author, conversation: ConversationId, text: &str) {
    let me = rig.app.session().author().clone();
    rig.app.session_mut().set_author(who.clone());
    rig.app.session_mut().reply(conversation, text).unwrap();
    rig.app.session_mut().set_author(me);
    rig.frame(vec![], NONE);
}

fn field_text(rig: &Rig) -> Vec<String> {
    rig.texts_in(open(rig).unwrap().field)
}

#[test]
fn at_lists_who_has_written_and_enter_takes_the_chosen_name_kept_as_their_id() {
    let mut rig = Rig::new("comment-at");
    let id = by_someone_else(&mut rig, json!({ "text": "The fill: one bar or two?", "on": "song" }));
    let mila = moody_core::Author { id: moody_model::AuthorId::new(), name: "Mila".into() };
    reply_as(&mut rig, &mila, id, "Two");
    let joris = rig.app.session().comments().conversation(id).unwrap().by;
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    assert!(open(&rig).unwrap().names.is_none(), "no list before an @");

    rig.text("Agreed @");
    let layout = open(&rig).unwrap();
    let names = layout.names.expect("@ lists who can be named");
    let rows: Vec<_> = layout.name_rows.iter().map(|r| r.0).collect();
    assert_eq!(rows, [moody_model::ASSISTANT, joris, mila.id], "the assistant first, then by name, the one writing left out");
    let said = rig.texts_in(names);
    assert!(said.iter().any(|t| t == "@Joris") && said.iter().any(|t| t == "sees it as new"), "{said:?}");
    assert!(said.iter().any(|t| t == "@Moody") && said.iter().any(|t| t == "no connection: Settings › Assistant"), "{said:?}");
    // Typing narrows it; Escape puts it away and leaves the conversation open, typing brings it back.
    rig.text("j");
    assert_eq!(open(&rig).unwrap().name_rows.len(), 1);
    rig.key(Key::Escape, NONE);
    assert!(open(&rig).is_some_and(|l| l.names.is_none() && l.conversation == Some(id)));
    rig.key(Key::Backspace, NONE);
    assert_eq!(open(&rig).unwrap().name_rows.len(), 3);
    // The arrows choose and Enter takes: the name goes in, and Enter then sends.
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    assert_eq!(field_text(&rig), ["Agreed @Mila "]);
    assert!(open(&rig).unwrap().names.is_none(), "a space after the name puts the list away");
    rig.text("and @Jo");
    rig.key(Key::Tab, NONE);
    rig.text("too");
    rig.key(Key::Enter, NONE);

    let c = rig.app.session().comments().conversation(id).unwrap().clone();
    let sent = &c.messages.last().unwrap().text;
    assert_eq!(moody_model::named(sent), [mila.id, joris], "{sent}");
    assert_eq!(rig.app.message(), "Replied on The song, naming Mila and Joris");
    let drawn = rig.texts_in(open(&rig).unwrap().messages);
    assert!(drawn.iter().any(|t| t == "Agreed @Mila and @Joris too"), "{drawn:?}");

    // Changing it puts the names back as they read, and keeps them as ids.
    let n = rig.app.conversation_messages().len() - 1;
    rig.right_click(message(&rig, n).center(), NONE);
    rig.choose("Edit message");
    assert_eq!(field_text(&rig), ["Agreed @Mila and @Joris too"]);
    rig.key(Key::Enter, NONE);
    assert!(!rig.app.session().comments().conversation(id).unwrap().messages.last().unwrap().edited, "nothing changed");
}

#[test]
fn a_click_on_a_name_in_the_at_list_puts_it_in_the_field() {
    let mut rig = Rig::new("comment-at-click");
    let id = by_someone_else(&mut rig, json!({ "text": "Too much delay", "on": "song" }));
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    rig.text("@");
    let row = open(&rig).unwrap().name_rows[1].1;
    rig.click(row.center(), NONE);
    assert_eq!(field_text(&rig), ["@Joris "]);
    assert!(open(&rig).is_some_and(|l| l.names.is_none()), "it stays open, the list put away");
}

#[test]
fn a_message_that_names_you_is_new_and_says_so_in_its_row_until_it_is_opened() {
    let mut rig = Rig::new("comment-named");
    let id = by_someone_else(&mut rig, json!({ "text": "Who plays the fill?", "on": "song" }));
    let joris = rig.app.session().comments().conversation(id).unwrap().by;
    let joris = moody_core::Author { id: joris, name: "Joris".into() };
    // Read once, so that only what comes after is new.
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.new_comments(), 0);

    // He changes his first message to name me: a change, not a new message, and still new.
    let me = rig.app.session().author().clone();
    let first = rig.app.session().comments().conversation(id).unwrap().messages[0].id;
    rig.app.session_mut().set_author(joris.clone());
    let text = format!("Who plays the fill? {}?", moody_model::name_mark(me.id));
    rig.app.session_mut().edit_message(id, first, &text).unwrap();
    rig.app.session_mut().set_author(me.clone());
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.new_comments(), 1);
    let list = show_list(&mut rig);
    let row = list.rows.iter().find(|r| r.0 == id).unwrap().1;
    let said = rig.texts_in(row);
    assert!(said.iter().any(|t| t == "new · names you"), "{said:?}");
    assert!(said.iter().any(|t| t.ends_with(&format!("  Who plays the fill? @{}?", me.name))), "{said:?}");
    rig.look_at("row", row.expand(4.0));

    rig.click(row.center(), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.new_comments(), 0, "opened, it is read");
    rig.look_at("conversation", open(&rig).unwrap().rect.expand(4.0));
}

#[test]
fn lines_another_program_adds_to_the_file_are_taken_in_while_the_window_is_open() {
    let mut rig = Rig::new("comment-outside");
    let id = comment_on_first_item(&mut rig, "@Moody what about the end?");
    let failed = |rig: &Rig| rig.texts().iter().any(|(_, t)| t.contains("Settings › Assistant makes one"));
    assert!(failed(&rig), "with no connection of its own, the window says so");
    rig.key(Key::Escape, NONE);
    rig.key(Key::S, CMD);
    let store = rig.app.store().expect("saved, it has a folder").clone();
    rig.wait(1.0);
    // As `moody mcp` answers: another session on the same files.
    let mut outside = moody_core::Session::new(rig.app.session().project().clone());
    outside.set_comments(store.read_comments().unwrap());
    outside.answer(id, "Let it ring out.", "Claude Code", None).unwrap();
    store.append_comments(&outside.take_comment_lines()).unwrap();
    rig.wait(1.0);
    let messages = &rig.app.session().comments().conversation(id).unwrap().messages;
    assert_eq!(messages.len(), 2, "the answer is in");
    assert_eq!((messages[1].text.as_str(), messages[1].via.as_deref()), ("Let it ring out.", Some("Claude Code")));
    assert!(rig.redraw_wait() <= std::time::Duration::from_secs(1), "the window looks again within a second");
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    assert!(!failed(&rig), "answered from outside, the failure is old news");
    // Read again, nothing is doubled.
    rig.wait(1.0);
    assert_eq!(rig.app.session().comments().conversation(id).unwrap().messages.len(), 2);
}

#[test]
fn words_longer_than_the_field_scroll_so_the_caret_stays_in_sight() {
    let mut rig = Rig::new("comment-long");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::C, ALT);
    let long = "The breath before the second chorus is too loud, and the click at the end of the fill wants a fade";
    rig.text(long);
    let field = open(&rig).unwrap().field;
    let drawn = |rig: &Rig| rig.texts().into_iter().find(|(_, t)| t == long).map(|(r, _)| r).expect("the words are drawn");
    // The words start 8 points into the field, and are cut a little short of either end.
    let (start_x, cut_x) = (field.left() + 8.0, field.right() - 6.0);
    // At the end: the words run out of sight on the left, and their end, where the caret
    // is, lies inside the field.
    let end = drawn(&rig);
    assert!(end.left() < start_x - 1.0 && end.right() < cut_x - 1.0, "{end:?} in {field:?}");
    rig.look_at("end", field.expand(4.0));
    // Home brings the start back, the end out of sight on the right.
    rig.key(Key::Home, NONE);
    let start = drawn(&rig);
    assert!(start.left() > start_x - 1.0 && start.right() > cut_x - 1.0, "{start:?} in {field:?}");
    // The view moves only once the caret leaves it: a step right keeps the start where it is.
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(drawn(&rig), start);
    rig.look_at("home", field.expand(4.0));
}

#[test]
fn the_wheel_scrolls_a_long_conversation_back_to_its_first_message() {
    let mut rig = Rig::new("comment-scroll");
    comment_on_first_item(&mut rig, "The first: where it started");
    for n in 2..=12 {
        rig.text(&format!("Message {n}, one of many in a long conversation"));
        rig.key(Key::Enter, NONE);
    }
    let layout = open(&rig).unwrap();
    let shown = |rig: &Rig| rig.texts_in(open(rig).unwrap().messages);
    assert!(shown(&rig).iter().any(|t| t.starts_with("Message 12")), "the newest is at the foot");
    assert!(!shown(&rig).iter().any(|t| t.starts_with("The first")), "the first is out of sight above");
    let wheel = |rig: &mut Rig, by: f32| {
        rig.move_to(layout.messages.center(), NONE);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, by),
            modifiers: NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        rig.frame(vec![wheel], NONE);
        rig.frame(vec![], NONE);
    };
    let view = |rig: &Rig| (rig.app.layout().scroll_t, rig.app.layout().scroll_y);
    let before = view(&rig);
    // Up, far past the top: it stops at the first message.
    wheel(&mut rig, 5000.0);
    assert_eq!(view(&rig), before, "the lanes under the conversation stay where they are");
    assert!(shown(&rig).iter().any(|t| t == "The first: where it started"), "{:?}", shown(&rig));
    assert!(!shown(&rig).iter().any(|t| t.starts_with("Message 12")));
    rig.look_at("first", open(&rig).unwrap().rect.expand(4.0));
    // Down, far past the foot: no further than the newest.
    wheel(&mut rig, -5000.0);
    assert!(shown(&rig).iter().any(|t| t.starts_with("Message 12")));
    // Back up a little, then sending one goes back to the foot.
    wheel(&mut rig, 120.0);
    assert!(!shown(&rig).iter().any(|t| t.starts_with("Message 12")));
    rig.text("The last");
    rig.key(Key::Enter, NONE);
    assert!(shown(&rig).iter().any(|t| t == "The last"), "{:?}", shown(&rig));
}

#[test]
fn add_comment_is_in_the_items_headers_sections_rulers_and_empty_lanes_menus_on_what_was_clicked() {
    let mut rig = Rig::with_tracks("comment-menus", &["bass", "keys"]);
    rig.app.session_mut().run("section.add", json!({ "at_bar": 2 })).unwrap();
    rig.frame(vec![], NONE);
    let tempo = rig.app.session().project().props.tempo.clone();
    let add = |rig: &mut Rig, at: eframe::egui::Pos2, words: &str| {
        rig.key(Key::Escape, NONE);
        rig.right_click(at, NONE);
        assert!(rig.menu_ids().contains(&"comment.add"), "{:?}", rig.menu_ids());
        rig.choose("Add comment");
        rig.text(words);
        rig.key(Key::Enter, NONE);
        rig.key(Key::Escape, NONE);
        all(rig).into_iter().find(|c| c.messages.first().is_some_and(|m| m.text == words)).expect("it was added").on
    };
    let item = rig.items(1)[0].id;
    assert_eq!(
        {
            let at = rig.item_rect(1, 0).center();
            add(&mut rig, at, "On the item")
        },
        Target::Items { items: vec![item] }
    );
    let track = rig.track_ids()[0];
    assert_eq!(
        {
            let at = rig.head(0).name.center();
            add(&mut rig, at, "On the track")
        },
        Target::Track { track }
    );
    let section = rig.sections().iter().find(|s| !s.is_marker()).unwrap().id;
    let name = rig.sections().iter().find(|s| s.id == section).unwrap().name.clone();
    assert_eq!(
        {
            let at = rig.section_rect(&name).center();
            add(&mut rig, at, "On the section")
        },
        Target::Section { section }
    );
    let bar = |on: Target| match on {
        Target::Bar { at } => moody_core::secs_at(&tempo, at),
        other => panic!("{other:?}"),
    };
    let at = rig.on_ruler(7.0, 0.25);
    let on = add(&mut rig, at, "On the ruler");
    assert!((bar(on) - 7.0).abs() < 2.0);
    let empty = rig.empty_lanes();
    let secs = rig.app.layout().scroll_t + ((empty.x - rig.app.layout().lanes.left()) as f64 / rig.app.layout().pps);
    let on = add(&mut rig, empty, "On empty lanes");
    assert!((bar(on) - secs).abs() < 2.0);
}
