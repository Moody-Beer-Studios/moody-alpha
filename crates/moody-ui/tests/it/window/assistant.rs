//! The assistant (O-5, O-6): its connections in Settings › Assistant, over a stand-in
//! service and keys kept in memory. No test reaches the network or the keychain.

use super::*;
use eframe::egui::Rect;
use moody_assistant::{Client, Failure, Keys, MemoryKeys, Method, Request, StandIn};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// A stand-in service answering with `answer`, and the keys, given to the window.
fn serve(
    rig: &mut Rig,
    answer: impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static,
) -> (Arc<StandIn>, Arc<MemoryKeys>) {
    let (service, keys) = (Arc::new(StandIn::new(answer)), Arc::new(MemoryKeys::default()));
    rig.app.use_assistant(Client::new(service.clone(), keys.clone()));
    (service, keys)
}

/// Frames until `done`, for what a thread of its own works out.
fn until(rig: &mut Rig, what: &str, done: impl Fn(&Rig) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(rig) {
        assert!(Instant::now() < deadline, "{what} never came");
        rig.frame(vec![], NONE);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn file(test: &str) -> String {
    std::fs::read_to_string(Rig::home(test).join("assistant.toml")).unwrap_or_default()
}

fn open_assistant(rig: &mut Rig) {
    rig.key(Key::Comma, CMD);
    rig.settings_show("Assistant");
}

fn line(rig: &Rig, id: &str) -> Vec<String> {
    rig.texts_in(rig.settings_row(id).rect)
}

#[test]
fn a_connection_made_in_settings_is_written_without_its_key_which_goes_to_the_keychain() {
    let test = "assistant-connection";
    let mut rig = Rig::new(test);
    let (_, keys) = serve(&mut rig, |_| Ok(json!({})));
    open_assistant(&mut rig);
    assert!(rig.texts_in(rig.app.settings_layout().unwrap().frame).iter().any(|said| said.starts_with("None yet")));

    rig.settings_choose("assistant.new", "Ollama");
    assert!(file(test).contains("name = \"Ollama\"") && file(test).contains("address = \"http://localhost:11434/v1\""));
    assert!(line(&rig, "assistant.connection").contains(&"Ollama · in use".to_string()), "the first is in use");
    assert!(line(&rig, "assistant.address").iter().any(|said| said.starts_with("On this computer or network")));

    // The key is typed in a field that shows dots, and kept in the keychain alone.
    rig.click(rig.settings_row("assistant.key").control.center(), NONE);
    rig.text("sk-secret-1234");
    let drawn = rig.texts_in(rig.app.settings_layout().unwrap().frame);
    assert!(!drawn.iter().any(|said| said.contains("secret")), "{drawn:?}");
    rig.key(Key::Enter, NONE);
    let written = file(test);
    let (connection_id, _) = written.split_once("id = \"").and_then(|(_, rest)| rest.split_once('"')).unwrap();
    assert_eq!(keys.get(connection_id).unwrap().as_deref(), Some("sk-secret-1234"));
    assert!(!file(test).contains("secret"), "{}", file(test));
    assert!(line(&rig, "assistant.key").contains(&"••••1234".to_string()));

    // A second is shown, and is not in use until it is made so.
    rig.settings_choose("assistant.new", "Anthropic");
    assert!(line(&rig, "assistant.used").contains(&"Not in use".to_string()));
    assert!(line(&rig, "assistant.address").iter().any(|said| said.starts_with("Hosted at api.anthropic.com")));
    rig.click(rig.settings_row("assistant.used").control.center(), NONE);
    assert!(line(&rig, "assistant.connection").contains(&"Anthropic · in use".to_string()));
    assert!(file(test).contains("format = \"anthropic\""));

    // Removing one takes its key from the keychain.
    rig.settings_choose("assistant.connection", "Ollama");
    // The search brings the line into sight.
    rig.text("remove");
    rig.click(rig.settings_row("assistant.remove").control.center(), NONE);
    assert!(!file(test).contains("Ollama"));
    assert_eq!(keys.get(connection_id).unwrap(), None);
}

#[test]
fn test_lists_the_models_of_the_service_and_takes_the_first_when_none_is_chosen() {
    let test = "assistant-test";
    let mut rig = Rig::new(test);
    let (service, _) = serve(&mut rig, |request| match request.method {
        Method::Get => Ok(json!({ "object": "list", "data": [{ "id": "first" }, { "id": "second" }] })),
        Method::Post => Err(Failure::Refused { status: 400, said: "not here".into() }),
    });
    open_assistant(&mut rig);
    rig.settings_choose("assistant.new", "LM Studio");
    assert!(line(&rig, "assistant.model").contains(&"None chosen".to_string()));
    rig.click(rig.settings_row("assistant.test").control.center(), NONE);
    until(&mut rig, "the models", |rig| {
        line(rig, "assistant.test").iter().any(|said| said.starts_with("2 models · answered in"))
    });
    let asked = service.requests();
    assert_eq!((asked[0].url.as_str(), asked[0].header("authorization")), ("http://localhost:1234/v1/models", None));
    assert!(line(&rig, "assistant.model").contains(&"first".to_string()));
    assert!(file(test).contains("model = \"first\""));
    // Now the model is one of the list.
    rig.settings_choose("assistant.model", "second");
    assert!(file(test).contains("model = \"second\""));
}

#[test]
fn a_test_that_fails_says_why_in_the_settings_window() {
    let test = "assistant-test-fails";
    let mut rig = Rig::new(test);
    serve(&mut rig, |_| Err(Failure::Refused { status: 401, said: "invalid x-api-key".into() }));
    open_assistant(&mut rig);
    rig.settings_choose("assistant.new", "Anthropic");
    assert!(rig.app.settings_note().contains("give it a key"), "{}", rig.app.settings_note());
    rig.click(rig.settings_row("assistant.test").control.center(), NONE);
    until(&mut rig, "the failure", |rig| rig.app.settings_note().contains("refused"));
    assert_eq!(rig.app.settings_note(), "Anthropic: The key was refused: invalid x-api-key");
    assert!(line(&rig, "assistant.test").contains(&"The key was refused: invalid x-api-key".to_string()));
}

/// A connection to a local server, with a model chosen, made from the palette.
fn connect(rig: &mut Rig, at: &str) {
    rig.palette("New assistant connection", &[at]);
    rig.palette("Choose the assistant connection's model", &["m"]);
}

/// An OpenAI-compatible service that answers `text` to every chat.
fn answering(text: &'static str) -> impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static {
    move |request| match request.method {
        Method::Post if request.url.ends_with("/v1/messages") => {
            Ok(json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": text }] }))
        }
        Method::Post => {
            Ok(json!({ "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }] }))
        }
        Method::Get => Ok(json!({ "data": [{ "id": "m" }] })),
    }
}

/// Opens a conversation on the first item with `text` sent.
fn comment_on_first_item(rig: &mut Rig, text: &str) -> moody_model::ConversationId {
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::C, ALT);
    rig.text(text);
    rig.key(Key::Enter, NONE);
    rig.app.session().view().conversation.expect("it is open")
}

fn messages(rig: &Rig, id: moody_model::ConversationId) -> Vec<moody_model::Message> {
    rig.app.session().comments().conversation(id).unwrap().messages.clone()
}

/// Clicks the drawn word `word` in the open conversation.
fn click_word(rig: &mut Rig, word: &str) {
    // A conversation that just grew is laid out for its new height in the next frame.
    rig.frame(vec![], NONE);
    let rect = rig.app.conversation_layout().unwrap().rect;
    let found = rig.texts().into_iter().find(|(r, t)| t == word && rect.contains_rect(*r));
    let (at, _) = found.unwrap_or_else(|| panic!("{word} is not drawn in the conversation"));
    rig.click(at.center(), NONE);
}

#[test]
fn naming_moody_asks_it_about_what_the_conversation_is_on_and_its_answer_is_a_line_by_it() {
    let mut rig = Rig::new("assistant-ask");
    // The service holds its answer until the test lets it go, to see Moody at work.
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (held, answer) = (gate.clone(), answering("The second phrase is 3 dB down."));
    let (service, _) = serve(&mut rig, move |request| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while request.method == Method::Post && !held.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        answer(request)
    });
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody why does this dip?");
    let drawn = rig.texts_in(rig.app.conversation_layout().unwrap().messages);
    assert!(drawn.iter().any(|t| t == "is looking at assistant-ask-one…") && drawn.iter().any(|t| t == "Stop"), "{drawn:?}");
    gate.store(true, std::sync::atomic::Ordering::SeqCst);
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    let answer = &messages(&rig, id)[1];
    assert_eq!(
        (answer.by, answer.via.as_deref(), answer.text.as_str()),
        (moody_model::ASSISTANT, Some("Ollama"), "The second phrase is 3 dB down.")
    );
    assert_eq!(rig.app.message(), "Moody answered on assistant-ask-one");

    // It was sent the conversation and what it is on, as text.
    let asked = service.requests().into_iter().filter(|r| r.method == Method::Post).collect::<Vec<_>>();
    assert_eq!((asked.len(), asked[0].url.as_str()), (1, "http://localhost:11434/v1/chat/completions"));
    let body = asked[0].body.clone().unwrap();
    assert!(body["messages"][0]["content"].as_str().unwrap().starts_with("You are Moody"));
    let told = body["messages"][1]["content"].as_str().unwrap();
    assert!(told.contains("The conversation is on these items") && told.contains(": @Moody why does this dip?"), "{told}");
    assert!(told.contains("Loudness by bar"), "the analysis goes with it: {told}");
    let drawn = rig.texts_in(rig.app.conversation_layout().unwrap().messages);
    assert!(drawn.iter().any(|t| t == "assistant · via Ollama · now"), "{drawn:?}");

    // A reply that does not name it asks nothing.
    rig.text("Thanks");
    rig.key(Key::Enter, NONE);
    rig.frame(vec![], NONE);
    assert_eq!(service.requests().iter().filter(|r| r.method == Method::Post).count(), 1);
    assert_eq!(messages(&rig, id).len(), 3);
}

#[test]
fn a_hosted_connection_asks_before_it_is_first_sent_anything() {
    let test = "assistant-hosted";
    let mut rig = Rig::new(test);
    let (service, _) = serve(&mut rig, answering("Fine."));
    connect(&mut rig, "Anthropic");
    let id = comment_on_first_item(&mut rig, "@Moody is this in tune?");
    let drawn = rig.texts_in(rig.app.conversation_layout().unwrap().messages);
    assert!(
        drawn.iter().any(|t| t.starts_with("This sends the conversation") && t.ends_with("to api.anthropic.com.")),
        "{drawn:?}"
    );
    click_word(&mut rig, "Not now");
    rig.frame(vec![], NONE);
    assert!(service.requests().iter().all(|r| r.method == Method::Get), "nothing was sent");
    assert_eq!(messages(&rig, id).len(), 1);
    assert!(!file(test).contains("agreed"));

    // Named again, Send agrees for good and asks.
    rig.text("@Moody once more ");
    rig.key(Key::Enter, NONE);
    click_word(&mut rig, "Send");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 3);
    assert!(file(test).contains("agreed = true"));
    let asked = service.requests().into_iter().filter(|r| r.method == Method::Post).collect::<Vec<_>>();
    assert_eq!(asked[0].url, "https://api.anthropic.com/v1/messages");
    rig.text("@Moody and now? ");
    rig.key(Key::Enter, NONE);
    until(&mut rig, "the second answer", |rig| messages(rig, id).len() == 5);
}

#[test]
fn a_failure_is_said_in_the_conversation_and_writes_no_line() {
    let mut rig = Rig::new("assistant-fails");
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody hello");
    let said = "Moody could not answer through Ollama: Nothing answers at localhost:11434: no service in the tests";
    until(&mut rig, "the failure", |rig| rig.texts_in(rig.app.conversation_layout().unwrap().messages).iter().any(|t| t == said));
    assert_eq!(messages(&rig, id).len(), 1);
    assert_eq!(rig.app.message(), said);
}

#[test]
fn naming_moody_with_no_connection_says_where_to_make_one() {
    let mut rig = Rig::new("assistant-none");
    let id = comment_on_first_item(&mut rig, "@Moody hello");
    assert_eq!(rig.app.message(), "Moody has no connection: Settings › Assistant makes one");
    assert_eq!(messages(&rig, id).len(), 1);
}

/// An OpenAI-compatible service that, chat by chat, calls the tools `rounds` names and then
/// answers `text`. A round is the calls' names and their arguments.
fn calling(
    rounds: Vec<Vec<(&'static str, Value)>>,
    text: &'static str,
) -> impl Fn(&Request) -> Result<Value, Failure> + Send + Sync {
    move |request| {
        let body = request.body.clone().unwrap_or_default();
        // How many rounds of results it has been given so far.
        let done = body["messages"].as_array().map_or(0, |m| m.iter().filter(|m| m["role"] == "assistant").count());
        let message = match rounds.get(done) {
            Some(calls) => {
                let calls: Vec<Value> = calls
                    .iter()
                    .enumerate()
                    .map(|(n, (name, args))| {
                        json!({ "id": format!("call_{done}_{n}"), "type": "function",
                            "function": { "name": name, "arguments": args.to_string() } })
                    })
                    .collect();
                json!({ "role": "assistant", "content": null, "tool_calls": calls })
            }
            None => json!({ "role": "assistant", "content": text }),
        };
        Ok(json!({ "choices": [{ "finish_reason": "stop", "message": message }] }))
    }
}

/// The words drawn in the open conversation.
fn drawn(rig: &Rig) -> Vec<String> {
    rig.texts_in(rig.app.conversation_layout().unwrap().messages)
}

#[test]
fn moody_calls_its_tools_and_its_proposal_is_applied_as_one_undo_step() {
    let mut rig = Rig::new("assistant-propose");
    let rounds = vec![
        vec![("analyse", json!({})), ("actions", json!({ "find": "item gain" }))],
        vec![("propose", json!({ "action": "item.set_gain", "args": { "db": -3.0 }, "says": "Lower it by 3 dB" }))],
    ];
    let (service, _) = serve(&mut rig, calling(rounds, "It is a little hot: lower it by 3 dB."));
    connect(&mut rig, "Ollama");
    let item = rig.items(0)[0].id;
    let id = comment_on_first_item(&mut rig, "@Moody too loud? ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    let answer = &messages(&rig, id)[1];
    assert_eq!(answer.text, "It is a little hot: lower it by 3 dB.");
    let proposal = answer.proposal.clone().expect("it proposes");
    assert_eq!((proposal.action.as_str(), proposal.items.as_slice()), ("item.set_gain", &[item][..]));

    // Each round was sent the results of the last: the analysis, the actions, the proposal.
    let posts: Vec<Value> = service.requests().into_iter().filter(|r| r.method == Method::Post).filter_map(|r| r.body).collect();
    assert_eq!(posts.len(), 3);
    let results = |body: &Value| -> Vec<String> {
        body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").map(|m| m["content"].to_string()).collect()
    };
    let first = results(&posts[1]);
    assert!(first[0].contains("Loudness by bar") && first[1].contains("item.set_gain"), "{first:?}");
    assert!(results(&posts[2])[2].contains("Proposed: Lower it by 3 dB"));
    assert!(posts[0]["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "propose"));

    // Its line under the answer; Apply is one undo step and says who applied it.
    assert!(drawn(&rig).iter().any(|t| t == "Proposes: Lower it by 3 dB"), "{:?}", drawn(&rig));
    let undo = rig.undo_title();
    click_word(&mut rig, "Apply");
    assert_eq!(rig.items(0)[0].gain_db, -3.0, "{}", rig.app.message());
    assert_ne!(rig.undo_title(), undo);
    assert_eq!(rig.app.message(), "Applied: Lower it by 3 dB");
    // Who applied it is the account's name, which differs from computer to computer.
    let me = rig.app.session().author().name.clone();
    let applied = format!("Applied by {me} · now: Lower it by 3 dB");
    assert!(drawn(&rig).contains(&applied), "{:?}", drawn(&rig));
    assert!(!drawn(&rig).iter().any(|t| t == "Apply"), "it is applied once");
    rig.key(Key::Escape, NONE);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0)[0].gain_db, 0.0, "one undo takes it back");
}

#[test]
fn a_proposal_on_an_item_that_is_gone_cannot_be_applied() {
    let mut rig = Rig::new("assistant-gone");
    let rounds = vec![vec![("propose", json!({ "action": "item.set_gain", "args": { "db": 2.0 }, "says": "Raise it" }))]];
    serve(&mut rig, calling(rounds, "Raise it."));
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody louder? ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    rig.key(Key::Escape, NONE);
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::Delete, NONE);
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    let said = "Proposed Raise it: it cannot be applied, an item it is on is gone";
    assert!(drawn(&rig).iter().any(|t| t == said), "{:?}", drawn(&rig));
    assert!(!drawn(&rig).iter().any(|t| t == "Apply"));
}

#[test]
fn a_model_that_refuses_tools_answers_without_them_and_is_asked_so_from_then_on() {
    let test = "assistant-no-tools";
    let mut rig = Rig::new(test);
    let (service, _) = serve(&mut rig, |request| {
        let body = request.body.clone().unwrap_or_default();
        match request.method {
            Method::Post if body.get("tools").is_some() => {
                Err(Failure::Refused { status: 400, said: "registry.ollama.ai/library/m does not support tools".into() })
            }
            Method::Post => answering("Sounds fine to me.")(request),
            Method::Get => Ok(json!({ "data": [] })),
        }
    });
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody ok? ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    assert_eq!(messages(&rig, id)[1].proposal, None);
    assert!(file(test).contains("no_tools = true"));
    rig.text("@Moody and now? ");
    rig.key(Key::Enter, NONE);
    until(&mut rig, "the second answer", |rig| messages(rig, id).len() == 4);
    let posts: Vec<Value> = service.requests().into_iter().filter(|r| r.method == Method::Post).filter_map(|r| r.body).collect();
    assert_eq!(posts.len(), 3, "the second asking goes without tools at once");
    assert!(posts[2].get("tools").is_none());
}

#[test]
fn audition_plays_the_proposal_and_takes_it_back_when_playback_stops() {
    let mut rig = Rig::new("assistant-audition");
    let rounds = vec![vec![("propose", json!({ "action": "item.set_gain", "args": { "db": -6.0 }, "says": "Lower it" }))]];
    serve(&mut rig, calling(rounds, "Lower it."));
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody hm ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    let undo = rig.undo_title();
    click_word(&mut rig, "Audition");
    rig.frame(vec![], NONE);
    assert!(rig.app.playing(), "it plays from the conversation's place");
    assert_eq!(rig.items(0)[0].gain_db, -6.0, "with the change");
    assert!(drawn(&rig).iter().any(|t| t == "Stop"), "{:?}", drawn(&rig));
    // Stopping playback takes it back: nothing was changed, nothing applied.
    click_word(&mut rig, "Stop");
    rig.frame(vec![], NONE);
    assert!(!rig.app.playing());
    assert_eq!((rig.items(0)[0].gain_db, rig.undo_title()), (0.0, undo));
    assert_eq!(rig.app.message(), "The audition is over: nothing was changed");
    assert_eq!(rig.app.session().redo_title(), None, "there is nothing to redo");
    assert!(messages(&rig, id)[1].applied.is_none());
    assert!(drawn(&rig).iter().any(|t| t == "Apply"));
}

/// The words drawn in `rect` of the lanes.
fn in_lanes(rig: &Rig, rect: Rect) -> Vec<String> {
    rig.texts_in(rect.intersect(rig.app.layout().lanes))
}

#[test]
fn a_proposal_is_drawn_in_the_lanes_as_it_would_leave_them_and_changes_nothing() {
    let mut rig = Rig::new("assistant-ghost");
    let rounds =
        vec![vec![("propose", json!({ "action": "item.move_by", "args": { "seconds": 2.0 }, "says": "Move it later" }))]];
    serve(&mut rig, calling(rounds, "Move it 2 s later."));
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody late? ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    rig.frame(vec![], NONE);
    let item = rig.items(0)[0].clone();
    let (undo, revision) = (rig.undo_title(), rig.app.session().revision());
    // Where it would be: 2 s later, tagged; where it is, nothing said.
    let later = Rect::from_min_max(rig.at(item.start + 2.0, 0, 0.0), rig.at(item.start + 2.0 + item.len, 0, 1.0));
    assert!(in_lanes(&rig, later).iter().any(|t| t == "proposed"), "{:?}", in_lanes(&rig, later));
    let now = Rect::from_min_max(rig.at(item.start, 0, 0.0), rig.at(item.start + 1.9, 0, 1.0));
    assert!(!in_lanes(&rig, now).iter().any(|t| t == "proposed"));
    rig.look_at("ghost", rig.row_rect(0));
    assert_eq!((rig.items(0)[0].start, rig.undo_title(), rig.app.session().revision()), (item.start, undo, revision));

    // Applied, it is in the lanes for real and the ghost is gone.
    click_word(&mut rig, "Apply");
    rig.frame(vec![], NONE);
    assert_eq!(rig.items(0)[0].start, item.start + 2.0);
    assert!(!rig.texts().iter().any(|(_, t)| t == "proposed"), "no ghost once applied");
}

#[test]
fn the_ghost_shows_only_while_its_conversation_is_open_and_not_while_it_is_auditioned() {
    let mut rig = Rig::new("assistant-ghost-open");
    let rounds = vec![vec![("propose", json!({ "action": "item.delete", "says": "Remove it" }))]];
    serve(&mut rig, calling(rounds, "Remove it."));
    connect(&mut rig, "Ollama");
    let id = comment_on_first_item(&mut rig, "@Moody needed? ");
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 2);
    rig.frame(vec![], NONE);
    let ghost = rig.item_rect(0, 0);
    assert!(in_lanes(&rig, ghost).iter().any(|t| t == "removed"), "{:?}", in_lanes(&rig, ghost));
    click_word(&mut rig, "Audition");
    rig.frame(vec![], NONE);
    assert!(!rig.texts().iter().any(|(_, t)| t == "removed"), "the lanes have it for real meanwhile");
    click_word(&mut rig, "Stop");
    rig.frame(vec![], NONE);
    assert!(rig.texts().iter().any(|(_, t)| t == "removed"));
    rig.key(Key::Escape, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.session().view().conversation.is_none());
    assert!(!rig.texts().iter().any(|(_, t)| t == "removed"), "closed, it is gone");
}

/// Runs `calls` on a link to the window from a thread of its own, as `moody mcp` would,
/// while the window runs frames to answer them.
fn outside<T: Send + 'static>(
    rig: &mut Rig,
    mut link: moody_assistant::relay::Link,
    calls: impl FnOnce(&mut moody_assistant::relay::Link) -> T + Send + 'static,
) -> (moody_assistant::relay::Link, T) {
    let asking = std::thread::spawn(move || {
        let said = calls(&mut link);
        (link, said)
    });
    until(rig, "the answers", |_| asking.is_finished());
    asking.join().unwrap()
}

fn said(link: &mut moody_assistant::relay::Link, name: &str, input: Value) -> (String, bool) {
    link.call("Claude Code", name, &input).unwrap().expect("the window has the project")
}

#[test]
fn an_assistant_outside_answers_through_the_window_and_applies_as_one_undo_step() {
    let mut rig = Rig::new("assistant-outside");
    rig.app.set_mcp_enabled(true);
    rig.key(Key::S, CMD);
    rig.frame(vec![], NONE);
    let door = rig.app.store().expect("saved, it has a folder").door_file();
    let link = moody_assistant::relay::Link::connect(&door, "Claude Code").expect("the window listens");
    until(&mut rig, "the client", |rig| rig.app.outside_clients() == ["Claude Code"]);

    // With no connection of its own, the window says who will answer.
    let id = comment_on_first_item(&mut rig, "@Moody too loud? ");
    assert_eq!(rig.app.message(), "Asked through Claude Code: it answers when Claude Code reads the comments");
    assert!(drawn(&rig).iter().any(|t| t == "assistant · through Claude Code"), "{:?}", drawn(&rig));

    // It sees the song as it is in the window, unsaved changes and all.
    let item = rig.items(0)[0].id;
    rig.app.session_mut().view_mut().selection.items = [item].into();
    rig.app.session_mut().run("item.set_gain", json!({ "db": -2.0 })).unwrap();
    let c = id.to_string();
    let (link, (analysed, replied)) = outside(&mut rig, link, move |link| {
        let analysed = said(link, "analyse", json!({ "conversation": c }));
        said(
            link,
            "propose",
            json!({ "conversation": c, "action": "item.set_gain", "args": { "db": -5.0 }, "says": "Lower it" }),
        );
        (analysed, said(link, "reply", json!({ "conversation": c, "text": "A little: lower it." })))
    });
    assert!(analysed.0.contains("gain -2.0 dB"), "{}", analysed.0);
    assert!(!replied.1, "{}", replied.0);
    let answer = messages(&rig, id)[1].clone();
    assert_eq!((answer.via.as_deref(), answer.proposal.is_some()), (Some("Claude Code"), true));
    rig.frame(vec![], NONE);
    assert!(!drawn(&rig).iter().any(|t| t == "assistant · through Claude Code"), "answered, the line goes: {:?}", drawn(&rig));
    assert!(drawn(&rig).iter().any(|t| t == "Apply"));

    // Applied from outside: one undo step here, said by Moody through the client.
    let steps = rig.app.session().undo_len();
    let c = id.to_string();
    let (link, applied) = outside(&mut rig, link, move |link| said(link, "apply", json!({ "conversation": c })));
    assert!(!applied.1, "{}", applied.0);
    assert_eq!((rig.items(0)[0].gain_db, rig.app.session().undo_len()), (-5.0, steps + 1));
    assert_eq!(rig.app.message(), "Applied by Moody via Claude Code: Lower it");
    rig.frame(vec![], NONE);
    assert!(drawn(&rig).iter().any(|t| t == "Applied by Moody via Claude Code · now: Lower it"), "{:?}", drawn(&rig));
    rig.key(Key::Escape, NONE);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0)[0].gain_db, -2.0, "one undo takes it back");

    // Gone, it is no longer the one to answer.
    drop(link);
    until(&mut rig, "the client gone", |rig| rig.app.outside_clients().is_empty());
}

#[test]
fn moody_is_sent_what_was_asked_before_a_connection_and_its_earlier_proposals_and_a_wordless_proposal_says_its_line() {
    let mut rig = Rig::new("assistant-history");
    let rounds =
        vec![vec![("propose", json!({ "action": "item.set_gain", "args": { "db": -3.0 }, "says": "Lower it by 3 dB" }))]];
    let (service, _) = serve(&mut rig, calling(rounds, ""));
    // Asked before there is a connection: nothing is sent, the message stays.
    let id = comment_on_first_item(&mut rig, "@Moody lower it and add some hi-hats");
    assert_eq!(rig.app.message(), "Moody has no connection: Settings › Assistant makes one");
    rig.key(Key::Escape, NONE);
    connect(&mut rig, "Ollama");
    rig.app.session_mut().view_mut().conversation = Some(id);
    rig.frame(vec![], NONE);
    rig.text("@Moody can you take a look?");
    rig.key(Key::Enter, NONE);
    until(&mut rig, "the answer", |rig| messages(rig, id).len() == 3);

    // The first ask went with the second, and it is told to answer all that is open.
    let posts: Vec<Value> = service.requests().into_iter().filter(|r| r.method == Method::Post).filter_map(|r| r.body).collect();
    let told = posts[0]["messages"][1]["content"].as_str().unwrap().to_string();
    assert!(told.contains("add some hi-hats") && told.contains("can you take a look?"), "{told}");
    assert!(told.contains("Answer what is still open"), "{told}");
    // An answer of a proposal and no words says the proposal's line.
    assert_eq!(messages(&rig, id)[2].text, "Lower it by 3 dB");

    click_word(&mut rig, "Apply");
    assert_eq!(rig.items(0)[0].gain_db, -3.0, "{}", rig.app.message());
    rig.text("@Moody and the hi-hats?");
    rig.key(Key::Enter, NONE);
    until(&mut rig, "the second answer", |rig| messages(rig, id).len() == 5);
    let posts: Vec<Value> = service.requests().into_iter().filter(|r| r.method == Method::Post).filter_map(|r| r.body).collect();
    let asked = posts.iter().filter(|b| b["messages"].as_array().unwrap().len() == 2).nth(1).expect("a second ask");
    let told = asked["messages"][1]["content"].as_str().unwrap();
    let me = rig.app.session().author().name.clone();
    assert!(told.contains(&format!("You (Moody): Lower it by 3 dB\n(Proposed: Lower it by 3 dB; applied by {me}.)")), "{told}");
}

#[test]
fn searching_settings_never_reads_a_key_from_the_keychain_only_sending_does() {
    let test = "assistant-key-unread";
    let mut rig = Rig::new(test);
    let (service, keys) = (Arc::new(StandIn::new(|_| Ok(json!({ "data": [{ "id": "m" }] })))), Arc::new(MemoryKeys::default()));
    rig.app.use_assistant(Client::new(service.clone(), keys.clone()));
    open_assistant(&mut rig);
    rig.settings_choose("assistant.new", "Anthropic");
    let written = file(test);
    let (id, _) = written.split_once("id = \"").and_then(|(_, rest)| rest.split_once('"')).unwrap();
    // A key kept in an earlier run: in the keychain, unknown to this one.
    keys.set(id, "sk-earlier-9876").unwrap();
    rig.app.use_assistant(Client::new(service.clone(), keys.clone()));

    // Typed letter by letter into the search, as a person does: every frame makes the lines.
    for typed in ["k", "e", "y"] {
        rig.text(typed);
    }
    assert!(line(&rig, "assistant.key").contains(&"Not read yet".to_string()));
    for _ in 0..3 {
        rig.key(Key::Backspace, NONE);
    }
    rig.settings_show("Assistant");
    assert_eq!(keys.reads(), 0, "neither the search nor the page asked the keychain");

    // Test sends it: read once, then shown as it was sent.
    rig.click(rig.settings_row("assistant.test").control.center(), NONE);
    until(&mut rig, "the models", |rig| line(rig, "assistant.test").iter().any(|said| said.starts_with("1 model")));
    assert_eq!(service.requests()[0].header("x-api-key"), Some("sk-earlier-9876"));
    assert!(line(&rig, "assistant.key").contains(&"••••9876".to_string()));
    rig.click(rig.settings_row("assistant.test").control.center(), NONE);
    until(&mut rig, "a second answer", |_| service.requests().len() == 2);
    assert_eq!(keys.reads(), 1, "the keychain asks once a run");
}
