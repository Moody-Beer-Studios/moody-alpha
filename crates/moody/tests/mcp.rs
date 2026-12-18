//! `moody mcp` as an assistant's client runs it: the built binary on a project in a
//! temporary folder, spoken to a line at a time while the project's files change beside it.

use moody_core::{Session, Store};
use moody_engine::save_wav;
use moody_model::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const RATE: u32 = 48_000;

/// A saved project with one track, "Drums", holding two seconds of clicks on the beat, and
/// a conversation on its item that names @Moody.
fn song(dir: &std::path::Path) -> (Store, ItemId, ConversationId) {
    let store = Store::create(&moody_core::canonical(dir).unwrap().join("Clicks")).unwrap();
    let audio = store.audio_dir();
    std::fs::create_dir_all(&audio).unwrap();
    let path = audio.join("clicks.wav");
    let samples: Vec<f32> = (0..2 * RATE as usize).map(|i| if i % (RATE as usize / 2) < 200 { 0.8 } else { 0.0 }).collect();
    save_wav(&path, RATE, &samples).unwrap();
    let hash = moody_analysis::content_hash(&path).unwrap();
    let source =
        Source { id: SourceId::new(), path: store.source_path(&path), hash, rate: RATE, channels: 1, frames: 2 * RATE as u64 };
    let mut project = Project::new();
    let track = Track::new("Drums");
    let lane = track.lanes[0].id;
    let item = Item::new(source.id, 0.0, 2.0, 0.0);
    let id = item.id;
    Op::AddSource(source).apply(&mut project).unwrap();
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track }.apply(&mut project).unwrap();
    Op::InsertItem { lane, item }.apply(&mut project).unwrap();
    store.save(&project).unwrap();
    let mut s = Session::new(project);
    s.set_author(moody_core::Author { id: AuthorId::new(), name: "Ann".into() });
    let c = s.start_conversation(Target::Items { items: vec![id] }, "@Moody is it in time?").unwrap();
    store.append_comments(&s.take_comment_lines()).unwrap();
    (store, id, c)
}

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: i64,
}

impl Client {
    fn start(project: &std::path::Path, cache: &std::path::Path) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_moody"))
            .args(["mcp", &project.to_string_lossy(), "--cache-dir", &cache.to_string_lossy()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, output) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Client { child, input, output, next: 1 }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
        assert_eq!(answer["id"], id);
        answer
    }

    /// A tool's words, and whether it failed.
    fn call(&mut self, name: &str, arguments: Value) -> (String, bool) {
        let answer = self.ask("tools/call", json!({ "name": name, "arguments": arguments }));
        let result = &answer["result"];
        (result["content"][0]["text"].as_str().unwrap().to_string(), result["isError"].as_bool().unwrap())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_assistant_outside_reads_the_song_and_answers_in_its_conversation_with_a_proposal() {
    let dir = tempfile::tempdir().unwrap();
    let (store, item, c) = song(dir.path());
    let mut client = Client::start(&store.dir().join("Clicks.moody"), &dir.path().join("cache"));
    let init = client.ask("initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "Claude Code" } }));
    assert_eq!(init["result"]["serverInfo"]["name"], "moody");
    client.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let (text, _) = client.call("conversations", json!({}));
    assert!(
        text.contains(&format!("Conversation {c} (waiting for Moody's answer)")) && text.contains("Ann: @Moody is it in time?"),
        "{text}"
    );
    // Its audio analysed as the window would: the hits on the beat.
    let (text, failed) = client.call("analyse", json!({ "conversation": c.to_string() }));
    assert!(!failed && text.contains("hits against the sixteenth grid"), "{text}");
    let (_, failed) = client.call(
        "propose",
        json!({ "conversation": c.to_string(), "action": "item.set_gain", "args": { "db": -2.0 }, "says": "Lower it by 2 dB" }),
    );
    assert!(!failed);
    let (_, failed) = client.call("reply", json!({ "conversation": c.to_string(), "text": "In time; a touch loud." }));
    assert!(!failed);

    // The answer is a line in the file, Moody's via the client, with the proposal; the song is as it was.
    let read = store.read_comments().unwrap();
    let answer = &read.conversation(c).unwrap().messages[1];
    assert_eq!((answer.by, answer.via.as_deref()), (ASSISTANT, Some("Claude Code")));
    assert_eq!(answer.proposal.as_ref().map(|p| (p.action.as_str(), p.items.clone())), Some(("item.set_gain", vec![item])));
    let (_, project) = Store::open(store.dir()).unwrap();
    assert_eq!(project.item(item).unwrap().item.gain_db, 0.0, "not until it is applied");

    // Applied with no window open: the document is saved with it, and the line says who.
    let (text, failed) = client.call("apply", json!({ "conversation": c.to_string() }));
    assert!(!failed && text.starts_with("Applied and saved"), "{text}");
    let (_, project) = Store::open(store.dir()).unwrap();
    assert_eq!(project.item(item).unwrap().item.gain_db, -2.0);
    let read = store.read_comments().unwrap();
    let answer = &read.conversation(c).unwrap().messages[1];
    assert_eq!((answer.applied.map(|(by, _)| by), answer.applied_via.as_deref()), (Some(ASSISTANT), Some("Claude Code")));
    assert!(!store.lock_file().exists(), "the lock is let go");

    // Saved again in the window meanwhile: the song as it is now.
    let mut renamed = project.clone();
    renamed.tracks[0].props.name = "Kit".into();
    std::thread::sleep(std::time::Duration::from_millis(20));
    store.save(&renamed).unwrap();
    let (text, _) = client.call("describe", json!({}));
    assert!(text.contains("- Kit (audio"), "{text}");
}

#[test]
fn with_a_window_open_each_call_goes_to_it_and_it_knows_the_client_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = song(dir.path());
    // A stand-in for the window: listening where the window would, answering every call itself.
    let window = moody_assistant::relay::Listener::open(&store.door_file()).unwrap();
    let mut client = Client::start(&store.dir().join("Clicks.moody"), &dir.path().join("cache"));
    client.ask("initialize", json!({ "clientInfo": { "name": "Claude Code" } }));
    let answering = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            assert!(std::time::Instant::now() < deadline, "no call came");
            if let Some(asked) = window.take().pop() {
                let said = format!("the window ran {} for {}", asked.name, asked.client);
                asked.answer(said, false);
                return window;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    let (text, failed) = client.call("describe", json!({}));
    assert_eq!((text.as_str(), failed), ("the window ran describe for Claude Code", false));
    let window = answering.join().unwrap();
    assert_eq!(window.clients(), ["Claude Code"], "it says it is there");
    // Closed, the calls are run on the files again.
    drop(window);
    let (text, _) = client.call("describe", json!({}));
    assert!(text.contains("- Drums (audio"), "{text}");
}
