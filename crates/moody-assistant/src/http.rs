//! Sending: a request to a connection over HTTP (`Http`, `ureq`, blocking, so it is called
//! on a thread of its own), or to a stand-in that answers as a service would (`StandIn`, the
//! tests'). What goes wrong is said in words someone can act on (`Failure`).

use crate::connection::{Connection, Format};
use crate::keys::{Keys, Remembered};
use crate::wire::{self, ANTHROPIC_VERSION, Chat, Reply};
use serde_json::Value;
use std::fmt;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// A request as it goes out.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
    /// To this computer or network: sent past any proxy.
    pub local: bool,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// Nothing answered at the address.
    Unreachable { host: String, why: String },
    /// It answered with an error status.
    Refused { status: u16, said: String },
    /// It answered, but not with what a service of the format says.
    Unreadable(String),
    /// No model is chosen, or no address.
    Unset(String),
    /// The keychain would not give the key.
    Key(String),
    /// Stopped before it answered.
    Stopped,
}

impl Failure {
    /// The service refused the request for its tools: asked again without them.
    pub fn refuses_tools(&self) -> bool {
        match self {
            Failure::Refused { status: 400 | 404 | 422 | 500 | 501, said } => said.to_ascii_lowercase().contains("tool"),
            _ => false,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Unreachable { host, why } => write!(f, "Nothing answers at {host}: {why}"),
            Failure::Refused { status: 401 | 403, said } => write!(f, "The key was refused: {said}"),
            Failure::Refused { status: 404, said } => write!(f, "Not found there: {said}"),
            Failure::Refused { status: 429, said } => write!(f, "Too many requests for now: {said}"),
            Failure::Refused { status, said } => write!(f, "It answered {status}: {said}"),
            Failure::Unreadable(why) => write!(f, "Its answer could not be read: {why}"),
            Failure::Unset(what) | Failure::Key(what) => f.write_str(what),
            Failure::Stopped => f.write_str("Stopped"),
        }
    }
}

/// What sends a request and gives back the body of its answer.
pub trait Transport: Send + Sync {
    fn send(&self, request: &Request) -> Result<Value, Failure>;
}

/// HTTP, with the platform's certificates. A local address is reached directly, a hosted
/// one through the proxy the environment names, if any.
pub struct Http {
    hosted: ureq::Agent,
    local: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let agent = |proxy: Option<ureq::Proxy>| {
            let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
            ureq::Agent::config_builder()
                .tls_config(tls)
                .proxy(proxy)
                .http_status_as_error(false)
                .timeout_connect(Some(Duration::from_secs(10)))
                // A long answer from a slow local model takes minutes.
                .timeout_global(Some(Duration::from_secs(600)))
                .user_agent("Moody")
                .build()
                .new_agent()
        };
        Http { hosted: agent(ureq::Proxy::try_from_env()), local: agent(None) }
    }
}

impl Transport for Http {
    fn send(&self, request: &Request) -> Result<Value, Failure> {
        let agent = if request.local { &self.local } else { &self.hosted };
        let host = crate::connection::host_of(&request.url);
        let unreachable = |err: ureq::Error| Failure::Unreachable { host: host.clone(), why: err.to_string() };
        let mut response = match (request.method, &request.body) {
            (Method::Post, Some(body)) => {
                let mut call = agent.post(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.send(body.to_string()).map_err(unreachable)?
            }
            _ => {
                let mut call = agent.get(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.call().map_err(unreachable)?
            }
        };
        let status = response.status().as_u16();
        let text = response.body_mut().with_config().limit(64 << 20).read_to_string().map_err(unreachable)?;
        if !(200..300).contains(&status) {
            return Err(Failure::Refused { status, said: wire::error_message(&text) });
        }
        serde_json::from_str(&text).map_err(|err| Failure::Unreadable(err.to_string()))
    }
}

type Answer = dyn Fn(&Request) -> Result<Value, Failure> + Send + Sync;

/// A service in the tests: answers with what its function makes of each request, and keeps
/// every request it was sent.
pub struct StandIn {
    answer: Box<Answer>,
    pub seen: Mutex<Vec<Request>>,
}

impl StandIn {
    pub fn new(answer: impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static) -> Self {
        StandIn { answer: Box::new(answer), seen: Mutex::new(Vec::new()) }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.seen.lock().map(|seen| seen.clone()).unwrap_or_default()
    }
}

impl Transport for StandIn {
    fn send(&self, request: &Request) -> Result<Value, Failure> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(request.clone());
        }
        (self.answer)(request)
    }
}

/// Sends to the connections, with their keys.
#[derive(Clone)]
pub struct Client {
    pub transport: Arc<dyn Transport>,
    pub keys: Arc<dyn Keys>,
}

impl Client {
    /// The keys are remembered once read (`Remembered`): the keychain asks once a run.
    pub fn new(transport: Arc<dyn Transport>, keys: Arc<dyn Keys>) -> Self {
        Client { transport, keys: Arc::new(Remembered::new(keys)) }
    }

    fn request(&self, connection: &Connection, method: Method, path: &str, body: Option<Value>) -> Result<Request, Failure> {
        if connection.address.trim().is_empty() {
            return Err(Failure::Unset(format!("{} has no address", connection.name)));
        }
        let key = self.keys.get(&connection.id).map_err(Failure::Key)?.filter(|key| !key.is_empty());
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        match connection.format {
            Format::OpenAi => headers.extend(key.map(|key| ("Authorization".to_string(), format!("Bearer {key}")))),
            Format::Anthropic => {
                headers.push(("anthropic-version".into(), ANTHROPIC_VERSION.into()));
                headers.extend(key.map(|key| ("x-api-key".to_string(), key)));
            }
        }
        let url = format!("{}{path}", connection.address.trim().trim_end_matches('/'));
        Ok(Request { method, url, headers, body, local: connection.is_local() })
    }

    /// The models the service lists.
    pub fn models(&self, connection: &Connection) -> Result<Vec<String>, Failure> {
        let request = self.request(connection, Method::Get, wire::models_path(connection.format), None)?;
        let body = self.transport.send(&request)?;
        Ok(wire::read_models(&body))
    }

    /// One turn of `chat`: the reply to what it holds. A service that refuses tools is asked
    /// again without them; `tools` then says so.
    pub fn send(&self, connection: &Connection, chat: &Chat) -> Result<(Reply, bool), Failure> {
        if connection.model.trim().is_empty() {
            return Err(Failure::Unset(format!("{} has no model chosen: Settings › Assistant", connection.name)));
        }
        let mut tools = !connection.no_tools && !chat.tools.is_empty();
        loop {
            let body = chat.body(&connection.model, tools);
            let request = self.request(connection, Method::Post, chat.path(), Some(body))?;
            match self.transport.send(&request) {
                Ok(body) => return wire::read_reply(chat.format, &body).map(|reply| (reply, tools)).map_err(Failure::Unreadable),
                Err(failure) if tools && failure.refuses_tools() => tools = false,
                Err(failure) => return Err(failure),
            }
        }
    }
}

/// What a thread of its own is working out: polled each frame, so the window never waits.
pub struct Pending<T> {
    done: mpsc::Receiver<T>,
}

impl<T: Send + 'static> Pending<T> {
    pub fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tell, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(work());
        });
        Pending { done }
    }

    /// The outcome once it is there; `Some` once.
    pub fn poll(&self) -> Option<T> {
        self.done.try_recv().ok()
    }

    /// Waits for it: for tests and for `moody` without a window.
    pub fn wait(self) -> Option<T> {
        self.done.recv().ok()
    }
}
