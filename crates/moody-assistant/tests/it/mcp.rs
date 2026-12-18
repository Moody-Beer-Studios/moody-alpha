//! `moody mcp`'s protocol and tools, on a song in memory: what a client is told, and that a
//! reply with a proposal lands in the conversation as Moody's.

use moody_assistant::mcp::{self, Server, Song};
use moody_core::Session;
use moody_model::*;
use serde_json::{Value, json};

/// A song held in memory: one track, "Bass", one item from 0 to 4 s at 120 bpm; the lines
/// written are kept.
struct Held {
    session: Session,
    written: Vec<Event>,
}

impl Song for Held {
    fn session(&mut self) -> Result<&mut Session, String> {
        Ok(&mut self.session)
    }
    fn write(&mut self) -> Result<(), String> {
        self.written.extend(self.session.take_comment_lines());
        Ok(())
    }
    fn apply(&mut self, conversation: ConversationId, message: EventId, via: &str) -> Result<String, String> {
        self.session.apply_proposal_via(conversation, message, via).map_err(|e| e.to_string())?;
        self.write()?;
        Ok("Applied.".into())
    }
}

fn held() -> (Held, ItemId) {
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
    s.set_author(moody_core::Author { id: AuthorId::new(), name: "Ann".into() });
    (Held { session: s, written: Vec::new() }, id)
}

/// Sends `lines` through `serve` and reads back what it answered, a value a line.
fn talk(song: &mut Held, lines: &[Value]) -> Vec<Value> {
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let mut out = Vec::new();
    mcp::serve(song, input.as_bytes(), &mut out).unwrap();
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn call(server: &mut Server, song: &mut Held, name: &str, arguments: Value) -> (String, bool) {
    let request =
        json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
    let answer = server.handle(song, &request.to_string()).expect("a request is answered");
    let result = &answer["result"];
    (result["content"][0]["text"].as_str().unwrap().to_string(), result["isError"].as_bool().unwrap())
}

#[test]
fn a_client_is_told_the_version_it_asked_for_and_the_tools_and_a_notification_is_not_answered() {
    let (mut song, _) = held();
    let answers = talk(
        &mut song,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Claude Code", "version": "2" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }),
            json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }),
        ],
    );
    assert_eq!(answers.len(), 4, "{answers:?}");
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "moody");
    assert!(answers[0]["result"]["capabilities"]["tools"].is_object());
    let names: Vec<&str> =
        answers[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["describe", "analyse", "actions", "propose", "conversations", "reply", "apply"]);
    let propose = &answers[1]["result"]["tools"][3];
    assert_eq!(propose["inputSchema"]["required"], json!(["conversation", "action", "says"]));
    assert_eq!((answers[2]["id"].as_i64(), answers[2]["result"].clone()), (Some(3), json!({})));
    assert_eq!(answers[3]["error"]["code"], -32601);
}

#[test]
fn an_unknown_version_gets_the_newest_and_a_broken_line_is_an_error_not_the_end() {
    let (mut song, _) = held();
    let mut server = Server::default();
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } });
    let answer = server.handle(&mut song, &init.to_string()).unwrap();
    assert_eq!(answer["result"]["protocolVersion"], mcp::VERSIONS[0]);
    assert_eq!(server.handle(&mut song, "{ not json").unwrap()["error"]["code"], -32700);
    let (text, failed) = call(&mut server, &mut song, "describe", json!({}));
    assert!(!failed && text.contains("- Bass (audio, 1 item"), "{text}");
}

#[test]
fn conversations_lists_those_waiting_for_moody_first_and_reply_answers_with_the_proposal() {
    let (mut song, item) = held();
    let mut server = Server::default();
    let init =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "Claude Code" } } });
    server.handle(&mut song, &init.to_string());
    let s = &mut song.session;
    let quiet = s.start_conversation(Target::Song, "Nice take").unwrap();
    let asked = s.start_conversation(Target::Items { items: vec![item] }, "@Moody is the bass too loud?").unwrap();
    let (text, _) = call(&mut server, &mut song, "conversations", json!({}));
    let (a, b) = (text.find(&asked.to_string()).unwrap(), text.find(&quiet.to_string()).unwrap());
    assert!(a < b, "the one waiting comes first: {text}");
    assert!(text.contains("(waiting for Moody's answer), on the item \"Bass\""), "{text}");
    assert!(text.contains("Ann: @Moody is the bass too loud?"), "{text}");

    // Analysed by the conversation.
    let short = &asked.to_string(); // as `conversations` gives it
    let (text, failed) = call(&mut server, &mut song, "analyse", json!({ "conversation": short }));
    assert!(!failed && text.starts_with("The conversation is on these items"), "{text}");
    let (text, failed) = call(&mut server, &mut song, "propose", json!({ "action": "item.set_gain", "says": "Lower it" }));
    assert!(failed && text.contains("names the conversation"), "{text}");
    let (text, failed) = call(
        &mut server,
        &mut song,
        "propose",
        json!({ "conversation": short, "action": "item.set_gain", "args": { "db": -3.0 }, "says": "Lower it by 3 dB" }),
    );
    assert!(!failed && text.starts_with("Proposed: Lower it by 3 dB"), "{text}");
    let (text, failed) =
        call(&mut server, &mut song, "reply", json!({ "conversation": short, "text": "A little: try 3 dB less." }));
    assert!(!failed && text.contains("Lower it by 3 dB"), "{text}");

    let answer = song.session.comments().conversation(asked).unwrap().messages[1].clone();
    assert_eq!(
        (answer.by, answer.via.as_deref(), answer.text.as_str()),
        (ASSISTANT, Some("Claude Code"), "A little: try 3 dB less.")
    );
    let proposal = answer.proposal.expect("the proposal goes with it");
    assert_eq!((proposal.action.as_str(), proposal.items.as_slice()), ("item.set_gain", &[item][..]));
    assert!(!song.written.is_empty(), "the line is written");
    assert_eq!(song.session.project().item(item).unwrap().item.gain_db, 0.0, "the song is not changed");
    // Answered, it no longer waits; the next reply carries no proposal.
    let (text, _) = call(&mut server, &mut song, "conversations", json!({}));
    assert!(!text.contains("waiting"), "{text}");
    assert!(
        text.contains("Moody (via Claude Code): A little: try 3 dB less.")
            && text.contains(&format!("proposed (message {}): Lower it by 3 dB (not applied yet)", answer.id))
    );
    call(&mut server, &mut song, "reply", json!({ "conversation": short, "text": "Or leave it." }));
    assert_eq!(song.session.comments().conversation(asked).unwrap().messages[2].proposal, None);
}

#[test]
fn apply_applies_the_newest_proposal_of_a_conversation_as_moodys_through_the_client() {
    let (mut song, item) = held();
    let mut server = Server::default();
    let init =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "Claude Code" } } });
    server.handle(&mut song, &init.to_string());
    let c = song.session.start_conversation(Target::Items { items: vec![item] }, "@Moody lower it please").unwrap();
    let c = c.to_string();
    let (text, failed) = call(&mut server, &mut song, "apply", json!({ "conversation": c }));
    assert!(failed && text.contains("no proposal"), "{text}");
    call(
        &mut server,
        &mut song,
        "propose",
        json!({ "conversation": c, "action": "item.set_gain", "args": { "db": -4.0 }, "says": "Lower it" }),
    );
    call(&mut server, &mut song, "reply", json!({ "conversation": c, "text": "Lowered by 4 dB." }));
    let steps = song.session.undo_len();
    let (text, failed) = call(&mut server, &mut song, "apply", json!({ "conversation": c }));
    assert!(!failed, "{text}");
    assert_eq!((song.session.project().item(item).unwrap().item.gain_db, song.session.undo_len()), (-4.0, steps + 1));
    let answer = song.session.comments().conversations()[0].messages[1].clone();
    assert_eq!((answer.applied.map(|(by, _)| by), answer.applied_via.as_deref()), (Some(ASSISTANT), Some("Claude Code")));
    let (text, failed) = call(&mut server, &mut song, "apply", json!({ "conversation": c, "message": answer.id.to_string() }));
    assert!(failed && text.contains("applied already"), "once: {text}");
    let (text, _) = call(&mut server, &mut song, "conversations", json!({}));
    assert!(text.contains(&format!("proposed (message {}): Lower it (applied)", answer.id)), "{text}");
}
