//! The assistant's connections in the window (Settings › Assistant, the `assistant.`
//! commands): kept in `assistant.toml` beside the settings, the keys in the system's
//! keychain through `moody_assistant::Keys`. *Test* asks the service for its models on a
//! thread of its own and says what came back.

use crate::app::App;
use crate::palette::Choice;
use moody_assistant::{Chat, Client, Connection, Connections, Failure, Format, Http, KNOWN, Keychain, Pending, Reply, shown};
use moody_model::{ASSISTANT, ConversationId, EventId, Item, ItemId, LaneId, Project, Proposal, Target, TrackId};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// What *New connection* offers after the known places.
pub(crate) const OWN: &str = "own";

pub(crate) struct Assistant {
    path: PathBuf,
    pub connections: Connections,
    /// What could not be read of the file.
    pub problems: Vec<String>,
    pub client: Client,
    /// The id of the connection Settings shows; the one in use when none.
    pub shown: Option<String>,
    /// The models each service listed when it was last tested.
    pub models: HashMap<String, Vec<String>>,
    /// What the last test of each said.
    pub tested: HashMap<String, String>,
    testing: Option<Testing>,
    /// What the assistant is doing in each conversation it was named in: on this computer
    /// only, none of it a line of the file.
    pub asks: HashMap<ConversationId, Ask>,
    /// A proposal being auditioned.
    pub audition: Option<Audition>,
    /// The proposal of the open conversation as it would leave the lanes.
    pub ghost: Option<Ghost>,
}

/// A proposal drawn over the lanes as it would leave them (O-6): worked out on a fork of
/// the session (`Session::proposed`) once for each revision of the song.
pub(crate) struct Ghost {
    /// Which proposal, and the revision it was worked out on.
    key: (ConversationId, EventId, u64),
    /// Each item it would change, move or add, as it would be, and each it would remove.
    pub items: Vec<GhostItem>,
}

/// An item of a ghost, with the track and the lane it would be on.
#[derive(Clone, Debug)]
pub(crate) struct GhostItem {
    pub item: Item,
    pub track: TrackId,
    pub lane: LaneId,
    /// It would be removed: drawn where it is now.
    pub gone: bool,
}

/// What `proposed` changes of the items of `now`: those it changes, moves or adds as they
/// would be, then those it removes as they are.
pub(crate) fn ghost_items(now: &Project, proposed: &Project) -> Vec<GhostItem> {
    let places = |project: &Project| -> HashMap<ItemId, GhostItem> {
        let mut places = HashMap::new();
        for track in project.all_tracks() {
            for lane in &track.lanes {
                for item in &lane.items {
                    places.insert(item.id, GhostItem { item: item.clone(), track: track.id, lane: lane.id, gone: false });
                }
            }
        }
        places
    };
    let (before, after) = (places(now), places(proposed));
    let same = |a: &GhostItem, b: &GhostItem| a.item == b.item && a.track == b.track && a.lane == b.lane;
    let mut items: Vec<GhostItem> =
        after.values().filter(|a| before.get(&a.item.id).is_none_or(|b| !same(a, b))).cloned().collect();
    items.extend(before.values().filter(|b| !after.contains_key(&b.item.id)).map(|b| GhostItem { gone: true, ..b.clone() }));
    items.sort_by(|a, b| (a.gone, a.item.start).partial_cmp(&(b.gone, b.item.start)).unwrap_or(std::cmp::Ordering::Equal));
    items
}

/// The assistant in a conversation, until it has answered.
pub(crate) enum Ask {
    /// A hosted connection not yet agreed to: *Send* or *Not now*.
    Question { connection: String },
    /// Asked, and waiting for the answer: `looking` is what its line says it does.
    Working { work: Box<Work>, pending: Pending<Answer>, looking: String },
    /// What went wrong, said in the conversation until it is asked again.
    Failed(String),
    /// No connection here, but an assistant outside is connected (`moody mcp`): it answers
    /// when its client reads the comments. Its clients' names.
    Outside(String),
}

/// What a request comes back with: the reply, and whether it was asked with tools.
type Answer = Result<(Reply, bool), Failure>;

/// An asking from one round to the next: the chat so far, what the conversation is on, and
/// the proposal made, if one was.
pub(crate) struct Work {
    connection: Connection,
    chat: Chat,
    on: Target,
    proposal: Option<Proposal>,
    rounds: usize,
}

/// How many times it may call tools before it must answer.
const ROUNDS: usize = 8;

/// The buttons the assistant's lines in a conversation have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskButton {
    Send,
    NotNow,
    Stop,
    /// Of the proposal of a message of the assistant's.
    Audition(EventId),
    Apply(EventId),
}

/// A proposal being heard: applied for as long as the transport plays, then taken back.
pub(crate) struct Audition {
    /// The undo steps there were once it was applied: it is taken back only while that is
    /// still the newest.
    steps: usize,
    cursor: f64,
    /// The message whose proposal it is.
    pub message: EventId,
}

/// A test under way: of which connection, since when, and what it will come back with.
type Testing = (String, Instant, Pending<Result<Vec<String>, Failure>>);

impl Assistant {
    /// The connections in `path`, sent with `client`; with none, the system's keychain and
    /// HTTP.
    pub fn new(path: PathBuf, client: Option<Client>) -> Self {
        let (connections, problems) = Connections::load(&path);
        let client = client.unwrap_or_else(|| Client::new(Arc::new(Http::new()), Arc::new(Keychain)));
        Assistant {
            path,
            connections,
            problems,
            client,
            shown: None,
            models: HashMap::new(),
            tested: HashMap::new(),
            testing: None,
            asks: HashMap::new(),
            audition: None,
            ghost: None,
        }
    }

    /// The connection Settings shows.
    pub fn shown(&self) -> Option<&Connection> {
        self.shown.as_ref().and_then(|id| self.connections.get(id)).or_else(|| self.connections.used())
    }

    pub fn is_used(&self, id: &str) -> bool {
        self.connections.used().is_some_and(|c| c.id == id)
    }

    /// Whether something is on its way back: the window comes round for it.
    pub fn waiting(&self) -> bool {
        self.testing.is_some() || self.asks.values().any(|ask| matches!(ask, Ask::Working { .. }))
    }

    /// The key as Settings shows it: as it was last kept or sent, never read for it, since
    /// the keychain asks the user each time it is read (and the lines are made every frame).
    pub fn key_shown(&self, id: &str) -> String {
        match self.client.keys.known(id) {
            Some(Some(key)) if !key.is_empty() => shown(&key),
            Some(_) => "None".into(),
            None => "Not read yet".into(),
        }
    }

    fn write(&self) -> Result<(), String> {
        self.connections.save(&self.path).map_err(|err| format!("assistant.toml was not written: {err}"))
    }
}

impl App {
    /// Sends with `client` from now on: a stand-in, in the tests.
    pub fn use_assistant(&mut self, client: Client) {
        self.assistant.client = client;
    }

    /// The `assistant.` commands. Those that change a connection change the one named by
    /// `connection`, else the one Settings shows.
    pub(crate) fn assistant_command(&mut self, id: &str, args: &Value) {
        let text = |name: &str| args[name].as_str().unwrap_or("").trim().to_string();
        if id == "assistant.panel" {
            return self.open_settings_at(crate::settingswindow::Place::Assistant);
        }
        if id == "assistant.new" {
            return self.new_connection(&text("at"));
        }
        let named = text("connection");
        let target = match named.is_empty() {
            true => self.assistant.shown().map(|c| c.id.clone()),
            false => {
                let found = self.assistant.connections.list.iter().find(|c| c.id == named || c.name.eq_ignore_ascii_case(&named));
                found.map(|c| c.id.clone())
            }
        };
        let Some(target) = target else {
            self.message = match named.is_empty() {
                true => "There is no connection yet: New connection makes one".into(),
                false => format!("There is no connection \"{named}\""),
            };
            return;
        };
        let assistant = &mut self.assistant;
        let name = assistant.connections.get(&target).map(|c| c.name.clone()).unwrap_or_default();
        let said = match id {
            "assistant.show" => {
                assistant.shown = Some(target);
                return;
            }
            "assistant.use" => {
                assistant.connections.used = Some(target);
                format!("@Moody asks {name} from now on")
            }
            "assistant.rename" => match text("name") {
                new if new.is_empty() => return self.message = "A connection needs a name".into(),
                new => {
                    let new = if new.eq_ignore_ascii_case(&name) { new } else { assistant.connections.fresh_name(&new) };
                    change(assistant, &target, |c| c.name = new.clone());
                    format!("{name} is now {new}")
                }
            },
            "assistant.set_format" => {
                match Format::ALL.into_iter().find(|f| f.key() == text("format") || f.label() == text("format")) {
                    Some(format) => {
                        change(assistant, &target, |c| c.format = format);
                        format!("{name} speaks {}", format.label())
                    }
                    None => return self.message = format!("not a format: \"{}\"; openai or anthropic", text("format")),
                }
            }
            "assistant.set_address" => {
                let address = text("address").trim_end_matches('/').to_string();
                change(assistant, &target, |c| {
                    c.address = address.clone();
                    // A new address is a new service: what the old one agreed or refused is not its.
                    (c.agreed, c.no_tools) = (false, false);
                });
                assistant.models.remove(&target);
                match moody_assistant::is_local(&address) {
                    true => format!("{name} is at {address}, on this computer or network"),
                    false => format!("{name} is at {address}: hosted, so it asks before it is first sent anything"),
                }
            }
            "assistant.set_model" => {
                let model = text("model");
                change(assistant, &target, |c| (c.model, c.no_tools) = (model.clone(), false));
                format!("{name} asks {model}")
            }
            "assistant.set_key" => {
                let key = args["key"].as_str().unwrap_or("").trim().to_string();
                let done = match key.is_empty() {
                    true => assistant.client.keys.remove(&target),
                    false => assistant.client.keys.set(&target, &key),
                };
                self.message = match done {
                    Ok(()) if key.is_empty() => format!("{name} has no key: taken from the keychain"),
                    Ok(()) => format!("{name}'s key is kept in the keychain"),
                    Err(why) => why,
                };
                return;
            }
            "assistant.test" => return self.test_connection(&target),
            "assistant.remove" => {
                let key = assistant.client.keys.remove(&target);
                assistant.connections.list.retain(|c| c.id != target);
                if assistant.connections.used.as_deref() == Some(target.as_str()) {
                    assistant.connections.used = None;
                }
                assistant.shown = None;
                match key {
                    Ok(()) => format!("{name} is gone, and its key from the keychain"),
                    Err(why) => format!("{name} is gone; {why}"),
                }
            }
            _ => return,
        };
        self.message = match self.assistant.write() {
            Ok(()) => said,
            Err(why) => why,
        };
    }

    /// A connection to one of the known places, or to an address of one's own; shown in
    /// Settings, and in use when it is the first.
    fn new_connection(&mut self, at: &str) {
        let known = KNOWN.iter().find(|k| k.name.eq_ignore_ascii_case(at));
        let connection = match known {
            Some(known) => Connection::new(&self.assistant.connections.fresh_name(known.name), known.format, known.address),
            None => Connection::new(&self.assistant.connections.fresh_name("My server"), Format::OpenAi, ""),
        };
        let said = match (known, connection.is_local()) {
            (None, _) => format!("{}: type its address", connection.name),
            (Some(_), true) => format!("{}: Test asks it for its models", connection.name),
            (Some(_), false) => format!("{}: give it a key, then Test asks it for its models", connection.name),
        };
        self.assistant.shown = Some(connection.id.clone());
        self.assistant.connections.list.push(connection);
        self.message = match self.assistant.write() {
            Ok(()) => said,
            Err(why) => why,
        };
    }

    fn test_connection(&mut self, id: &str) {
        let Some(connection) = self.assistant.connections.get(id).cloned() else { return };
        let client = self.assistant.client.clone();
        self.message = format!("Asking {} for its models…", connection.host());
        self.assistant.tested.insert(id.into(), self.message.clone());
        let pending = Pending::spawn(move || client.models(&connection));
        self.assistant.testing = Some((id.into(), Instant::now(), pending));
    }

    /// A message naming the assistant was sent in `conversation`: it is asked, or a hosted
    /// connection not yet agreed to asks first.
    pub(crate) fn ask_assistant(&mut self, conversation: ConversationId) {
        let Some(connection) = self.assistant.connections.used().cloned() else {
            let outside = self.outside_clients();
            if !outside.is_empty() {
                let names = outside.join(" or ");
                self.message = format!("Asked through {names}: it answers when {names} reads the comments");
                self.assistant.asks.insert(conversation, Ask::Outside(names));
                return;
            }
            let said = "Moody has no connection: Settings › Assistant makes one".to_string();
            self.message = said.clone();
            self.assistant.asks.insert(conversation, Ask::Failed(said));
            return;
        };
        match connection.is_local() || connection.agreed {
            true => self.start_asking(conversation, connection),
            false => _ = self.assistant.asks.insert(conversation, Ask::Question { connection: connection.id }),
        }
    }

    /// The answer to a hosted connection's question: *Send* agrees to it for good and asks.
    pub(crate) fn answer_ask(&mut self, conversation: ConversationId, button: AskButton) {
        match (button, self.assistant.asks.remove(&conversation)) {
            (AskButton::Send, Some(Ask::Question { connection })) => {
                change(&mut self.assistant, &connection, |c| c.agreed = true);
                if let Err(why) = self.assistant.write() {
                    self.message = why;
                }
                if let Some(c) = self.assistant.connections.get(&connection).cloned() {
                    self.start_asking(conversation, c);
                }
            }
            (AskButton::Stop, Some(Ask::Working { .. })) => self.message = "Moody stopped: nothing was written".into(),
            (_, Some(_)) => {}
            (_, None) => {}
        }
    }

    /// What the asking sends: the conversation and what it is on, described as text, and
    /// the tools it may call for more.
    fn start_asking(&mut self, conversation: ConversationId, connection: Connection) {
        let Some(c) = self.session.comments().conversation(conversation).cloned() else { return };
        let comments = self.session.comments();
        let said: Vec<moody_assistant::ask::Said> = c
            .messages
            .iter()
            .map(|m| moody_assistant::ask::Said {
                who: comments.name(m.by).unwrap_or("Someone").to_string(),
                text: comments.plain(&m.text),
                assistant: m.by == ASSISTANT,
                proposal: m.proposal.as_ref().map(|p| {
                    let by = m.applied.map(|(by, _)| comments.name(by).unwrap_or("someone").to_string());
                    (p.says.clone(), by)
                }),
            })
            .collect();
        let described = moody_assistant::describe::on(&self.session, &c.on);
        let mut chat = moody_assistant::ask::chat(connection.format, &described, &said);
        chat.tools = moody_assistant::tools::tools();
        let looking = format!("is looking at {}…", self.target_words(&c.on).0);
        let work = Work { connection, chat, on: c.on.clone(), proposal: None, rounds: 0 };
        self.send_work(conversation, work, looking);
    }

    fn send_work(&mut self, conversation: ConversationId, work: Work, looking: String) {
        let (client, chat, connection) = (self.assistant.client.clone(), work.chat.clone(), work.connection.clone());
        let pending = Pending::spawn(move || client.send(&connection, &chat));
        self.assistant.asks.insert(conversation, Ask::Working { work: Box::new(work), pending, looking });
    }

    /// Each frame: what came back, from a test or an asking.
    pub(crate) fn poll_assistant(&mut self) {
        let done: Vec<(ConversationId, Answer)> = self
            .assistant
            .asks
            .iter()
            .filter_map(|(id, ask)| match ask {
                Ask::Working { pending, .. } => pending.poll().map(|outcome| (*id, outcome)),
                _ => None,
            })
            .collect();
        for (conversation, outcome) in done {
            let Some(Ask::Working { work, .. }) = self.assistant.asks.remove(&conversation) else { continue };
            self.answered(conversation, *work, outcome);
        }
        self.poll_test();
        self.poll_audition();
        self.poll_ghost();
    }

    /// What it said in a conversation that has since been answered from outside: old news.
    pub(crate) fn clear_answered_asks(&mut self) {
        let comments = self.session.comments();
        let answered =
            |id: &ConversationId| comments.conversation(*id).and_then(|c| c.messages.last()).is_some_and(|m| m.by == ASSISTANT);
        self.assistant.asks.retain(|id, ask| !(matches!(ask, Ask::Failed(_) | Ask::Outside(_)) && answered(id)));
    }

    /// The proposal a ghost is drawn of: the newest that can still be applied in the open
    /// conversation. None while one is auditioned, as the lanes then have it for real.
    pub(crate) fn ghost_of(&self) -> Option<(ConversationId, EventId)> {
        if self.assistant.audition.is_some() {
            return None;
        }
        let id = self.session.view().conversation?;
        let c = self.session.comments().conversation(id)?;
        let m = c.messages.iter().rev().find(|m| m.proposal.is_some() && m.applied.is_none())?;
        self.session.proposal_of(id, m.id).ok().map(|_| (id, m.id))
    }

    /// Works the ghost out again when the proposal or the song has changed since.
    fn poll_ghost(&mut self) {
        let Some((conversation, message)) = self.ghost_of() else {
            self.assistant.ghost = None;
            return;
        };
        let key = (conversation, message, self.session.revision());
        if self.assistant.ghost.as_ref().is_some_and(|g| g.key == key) {
            return;
        }
        let items = match self.session.proposed(conversation, message) {
            Ok(proposed) => ghost_items(self.session.project(), &proposed),
            Err(_) => Vec::new(),
        };
        self.assistant.ghost = Some(Ghost { key, items });
    }

    fn answered(&mut self, conversation: ConversationId, mut work: Work, outcome: Answer) {
        let name = work.connection.name.clone();
        let failed = |why: String| format!("Moody could not answer through {name}: {why}");
        let reply = match outcome {
            Ok((reply, tools)) => {
                // A service that refused tools is asked without them from now on.
                if !tools && !work.chat.tools.is_empty() && !work.connection.no_tools {
                    change(&mut self.assistant, &work.connection.id, |c| c.no_tools = true);
                    let _ = self.assistant.write();
                    work.connection.no_tools = true;
                }
                reply
            }
            Err(failure) => {
                let said = failed(failure.to_string());
                self.message = said.clone();
                self.assistant.asks.insert(conversation, Ask::Failed(said));
                return;
            }
        };
        // It called tools: they run here, on the song as it is, and it is asked again.
        if !reply.calls.is_empty() && work.rounds < ROUNDS {
            let looking = reply.calls.first().map(|call| moody_assistant::tools::doing(&self.session, call)).unwrap_or_default();
            let mut results = Vec::new();
            for call in &reply.calls {
                let ran = moody_assistant::tools::run(&self.session, &work.on, call);
                if let moody_assistant::tools::Ran::Proposed(proposal, _) = &ran {
                    work.proposal = Some(proposal.clone());
                }
                let (text, failed) = ran.result();
                results.push((call.id.clone(), text, failed));
            }
            work.chat.heard(&reply);
            work.chat.results(&results);
            work.rounds += 1;
            return self.send_work(conversation, work, looking);
        }
        let text = match (reply.declined, reply.text.trim()) {
            (true, _) => Err("the service declined to answer".to_string()),
            // A proposal and no words: its line says what it does.
            (false, "") if work.proposal.is_some() => Ok(work.proposal.as_ref().map(|p| p.says.clone()).unwrap_or_default()),
            (false, "") => Err("it answered with nothing".to_string()),
            (false, text) if reply.cut => Ok(format!("{text} …")),
            (false, text) => Ok(text.to_string()),
        };
        let written = text.and_then(|text| {
            self.session.answer(conversation, &text, &work.connection.name, work.proposal.clone()).map_err(|e| e.to_string())
        });
        match written {
            Ok(_) => self.message = format!("Moody answered on {}", self.on_words(conversation).0),
            Err(why) => {
                let said = failed(why);
                self.message = said.clone();
                self.assistant.asks.insert(conversation, Ask::Failed(said));
            }
        }
    }

    /// *Apply* on a proposal: its items selected and its action run as every action is, one
    /// undo step, and a line saying who applied it.
    pub(crate) fn apply_proposal(&mut self, conversation: ConversationId, message: EventId) -> bool {
        let proposal = match self.session.proposal_of(conversation, message) {
            Ok(proposal) => proposal,
            Err(e) => {
                self.message = format!("The proposal cannot be applied: {e}");
                return false;
            }
        };
        let steps = self.session.undo_len();
        self.session.view_mut().selection.items = proposal.items.iter().copied().collect();
        self.act(&proposal.action, proposal.args.clone());
        if self.session.undo_len() == steps {
            if self.message.is_empty() {
                self.message = format!("The proposal changed nothing: {}", proposal.says);
            }
            return false;
        }
        true
    }

    /// The buttons under a proposal.
    pub(crate) fn proposal_button(&mut self, conversation: ConversationId, button: AskButton) {
        match button {
            AskButton::Apply(message) => {
                self.stop_audition();
                let says = self.session.proposal_of(conversation, message).map(|p| p.says).unwrap_or_default();
                if self.apply_proposal(conversation, message) {
                    self.session.mark_applied(conversation, message);
                    self.message = format!("Applied: {says}");
                }
            }
            AskButton::Audition(message) => {
                if self.assistant.audition.is_some() {
                    return self.stop_audition();
                }
                let cursor = self.cursor();
                if !self.apply_proposal(conversation, message) {
                    return;
                }
                let on = self.session.comments().conversation(conversation).map(|c| c.on.clone());
                let from = on.and_then(|on| self.session.comment_secs(&on)).unwrap_or(cursor);
                self.session.view_mut().cursor = from;
                self.assistant.audition = Some(Audition { steps: self.session.undo_len(), cursor, message });
                if !self.playing() {
                    self.run_command("transport.toggle_play", serde_json::Value::Null);
                }
                self.message = "Auditioning the proposal: it is taken back when playback stops".into();
            }
            _ => self.answer_ask(conversation, button),
        }
    }

    /// Each frame: an audition ends when playback does (at once when there is no device to
    /// play on), and its change is taken back.
    fn poll_audition(&mut self) {
        if self.assistant.audition.is_some() && !self.playing {
            self.stop_audition();
        }
    }

    pub(crate) fn stop_audition(&mut self) {
        let Some(audition) = self.assistant.audition.take() else { return };
        if self.playing {
            self.run_command("transport.toggle_play", serde_json::Value::Null);
        }
        if self.session.undo_len() == audition.steps {
            self.session.take_back();
        }
        self.session.view_mut().cursor = audition.cursor;
        self.message = "The audition is over: nothing was changed".into();
    }

    fn poll_test(&mut self) {
        let Some((id, started, pending)) = &self.assistant.testing else { return };
        let Some(outcome) = pending.poll() else { return };
        let (id, secs) = (id.clone(), started.elapsed().as_secs_f64());
        self.assistant.testing = None;
        let name = self.assistant.connections.get(&id).map(|c| c.name.clone()).unwrap_or_default();
        let said = match outcome {
            Ok(models) => {
                let count = match models.len() {
                    1 => "1 model".to_string(),
                    n => format!("{n} models"),
                };
                // The first listed is taken when none is chosen yet.
                if let Some(first) =
                    models.first().filter(|_| self.assistant.connections.get(&id).is_some_and(|c| c.model.is_empty()))
                {
                    let first = first.clone();
                    change(&mut self.assistant, &id, |c| c.model = first.clone());
                    if let Err(why) = self.assistant.write() {
                        self.message = why;
                    }
                }
                self.assistant.models.insert(id.clone(), models);
                format!("{count} · answered in {secs:.1} s")
            }
            Err(failure) => failure.to_string(),
        };
        self.message = format!("{name}: {said}");
        self.assistant.tested.insert(id, said);
    }

    pub(crate) fn assistant_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        let assistant = &self.assistant;
        match (id, param) {
            ("assistant.new", "at") => {
                let mut choices: Vec<Choice> = KNOWN
                    .iter()
                    .map(|k| Choice {
                        title: k.name.into(),
                        note: format!(
                            "{} · {}",
                            if moody_assistant::is_local(k.address) { "this computer" } else { "hosted" },
                            k.address
                        ),
                        value: k.name.into(),
                    })
                    .collect();
                choices.push(Choice {
                    title: "An address of your own".into(),
                    note: Format::OpenAi.label().into(),
                    value: OWN.into(),
                });
                Some(choices)
            }
            ("assistant.show" | "assistant.use", "connection") => Some(
                assistant
                    .connections
                    .list
                    .iter()
                    .map(|c| Choice {
                        title: c.name.clone(),
                        note: format!("{}{}", where_(c), if assistant.is_used(&c.id) { " · in use" } else { "" }),
                        value: c.id.clone(),
                    })
                    .collect(),
            ),
            ("assistant.set_format", "format") => {
                Some(Format::ALL.into_iter().map(|f| Choice::new(f.label(), f.key())).collect())
            }
            ("assistant.set_model", "model") => {
                let shown = assistant.shown()?;
                Some(assistant.models.get(&shown.id)?.iter().map(|m| Choice::new(m.as_str(), m.as_str())).collect())
            }
            _ => None,
        }
    }
}

/// Where a connection is, as a list says it.
pub(crate) fn where_(c: &Connection) -> String {
    match c.is_local() {
        true => "this computer".into(),
        false => format!("hosted · {}", c.host()),
    }
}

fn change(assistant: &mut Assistant, id: &str, f: impl FnOnce(&mut Connection)) {
    if let Some(c) = assistant.connections.get_mut(id) {
        f(c);
    }
}
