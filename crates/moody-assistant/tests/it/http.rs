//! Requests over real HTTP, to a server on 127.0.0.1 that the test runs: what goes out on the
//! wire, and what comes of each kind of answer.

use moody_assistant::{Chat, Client, Connection, Failure, Format, Http, Keys, MemoryKeys, StandIn, Tool};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// A request as the server read it.
#[derive(Clone, Debug, Default)]
struct Heard {
    line: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Heard {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Serves each connection with the next of `answers` (a status and a body), keeping what it
/// was sent. Gives the address and what was heard.
fn serve(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<Heard>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    std::thread::spawn(move || {
        for (status, body) in answers {
            let Ok((stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream);
            let mut request = Heard::default();
            reader.read_line(&mut request.line).unwrap();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    request.headers.push((name.trim().into(), value.trim().into()));
                }
            }
            let length = request.header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
            let mut sent = vec![0; length];
            reader.read_exact(&mut sent).unwrap();
            request.body = String::from_utf8(sent).unwrap();
            kept.lock().unwrap().push(request);
            let text = body.to_string();
            let mut stream = reader.into_inner();
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
    });
    (address, heard)
}

fn client(keys: MemoryKeys) -> Client {
    Client::new(Arc::new(Http::new()), Arc::new(keys))
}

fn asked(format: Format) -> Chat {
    let mut chat = Chat::new(format, "You are Moody.");
    chat.user("@Moody hello");
    chat
}

#[test]
fn an_openai_compatible_connection_posts_to_chat_completions_with_its_key_as_a_bearer() {
    let answer = json!({ "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "Hello." } }] });
    let (address, heard) = serve(vec![(200, answer)]);
    let mut connection = Connection::new("Server", Format::OpenAi, &format!("{address}/v1"));
    connection.model = "m".into();
    let keys = MemoryKeys::default();
    keys.set(&connection.id, "sk-123").unwrap();
    let (reply, tools) = client(keys).send(&connection, &asked(Format::OpenAi)).unwrap();
    assert_eq!(reply.text, "Hello.");
    assert!(!tools, "the chat had none to send");
    let heard = heard.lock().unwrap()[0].clone();
    assert_eq!(heard.line.trim(), "POST /v1/chat/completions HTTP/1.1");
    assert_eq!(heard.header("authorization"), Some("Bearer sk-123"));
    let body: Value = serde_json::from_str(&heard.body).unwrap();
    assert_eq!(body["model"], "m");
    assert_eq!(body["messages"][1]["content"], "@Moody hello");
}

#[test]
fn an_anthropic_connection_posts_to_messages_with_its_key_and_the_api_version() {
    let answer = json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Hello." }] });
    let (address, heard) = serve(vec![(200, answer)]);
    let mut connection = Connection::new("Claude", Format::Anthropic, &address);
    connection.model = "m".into();
    let keys = MemoryKeys::default();
    keys.set(&connection.id, "sk-ant").unwrap();
    let (reply, _) = client(keys).send(&connection, &asked(Format::Anthropic)).unwrap();
    assert_eq!(reply.text, "Hello.");
    let heard = heard.lock().unwrap()[0].clone();
    assert_eq!(heard.line.trim(), "POST /v1/messages HTTP/1.1");
    assert_eq!(heard.header("x-api-key"), Some("sk-ant"));
    assert_eq!(heard.header("anthropic-version"), Some("2026-10-21"));
    assert_eq!(heard.header("authorization"), None);
}

#[test]
fn the_models_are_asked_for_with_a_get_and_read_from_the_list() {
    let (address, heard) = serve(vec![(200, json!({ "object": "list", "data": [{ "id": "one" }, { "id": "two" }] }))]);
    let connection = Connection::new("Server", Format::OpenAi, &format!("{address}/v1"));
    let models = client(MemoryKeys::default()).models(&connection).unwrap();
    assert_eq!(models, ["one", "two"]);
    assert_eq!(heard.lock().unwrap()[0].line.trim(), "GET /v1/models HTTP/1.1");
}

#[test]
fn a_refused_key_is_said_with_what_the_service_said() {
    let (address, _) = serve(vec![(401, json!({ "error": { "type": "authentication_error", "message": "invalid x-api-key" } }))]);
    let mut connection = Connection::new("Claude", Format::Anthropic, &address);
    connection.model = "m".into();
    let failure = client(MemoryKeys::default()).send(&connection, &asked(Format::Anthropic)).unwrap_err();
    assert_eq!(failure, Failure::Refused { status: 401, said: "invalid x-api-key".into() });
    assert_eq!(failure.to_string(), "The key was refused: invalid x-api-key");
}

#[test]
fn nothing_answering_at_the_address_is_said_with_its_host() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut connection = Connection::new("Ollama", Format::OpenAi, &format!("http://127.0.0.1:{port}/v1"));
    connection.model = "m".into();
    let failure = client(MemoryKeys::default()).send(&connection, &asked(Format::OpenAi)).unwrap_err();
    let Failure::Unreachable { host, .. } = &failure else { panic!("{failure:?}") };
    assert_eq!(host, &format!("127.0.0.1:{port}"));
}

#[test]
fn a_service_that_refuses_tools_is_asked_again_without_them() {
    let refused = json!({ "error": { "message": "registry.ollama.ai/library/m does not support tools" } });
    let answer = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "Hello without tools." } }] });
    let (address, heard) = serve(vec![(400, refused), (200, answer)]);
    let mut connection = Connection::new("Ollama", Format::OpenAi, &format!("{address}/v1"));
    connection.model = "m".into();
    let mut chat = asked(Format::OpenAi);
    chat.tools.push(Tool { name: "describe".into(), doc: "The song".into(), schema: json!({ "type": "object" }) });
    let (reply, tools) = client(MemoryKeys::default()).send(&connection, &chat).unwrap();
    assert_eq!(reply.text, "Hello without tools.");
    assert!(!tools, "it says it was asked without them");
    let heard = heard.lock().unwrap();
    let first: Value = serde_json::from_str(&heard[0].body).unwrap();
    let second: Value = serde_json::from_str(&heard[1].body).unwrap();
    assert!(first.get("tools").is_some() && second.get("tools").is_none());
}

#[test]
fn no_model_chosen_is_said_before_anything_is_sent() {
    let stand_in = Arc::new(StandIn::new(|_| Ok(json!({}))));
    let connection = Connection::new("Ollama", Format::OpenAi, "http://localhost:11434/v1");
    let failure =
        Client::new(stand_in.clone(), Arc::new(MemoryKeys::default())).send(&connection, &asked(Format::OpenAi)).unwrap_err();
    assert!(matches!(failure, Failure::Unset(_)), "{failure:?}");
    assert!(stand_in.requests().is_empty());
}
