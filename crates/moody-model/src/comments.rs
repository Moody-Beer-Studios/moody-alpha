//! Comments (O-1, O-2): conversations pinned to what they are about. They are kept beside
//! the project in `comments.jsonl`, one line for each thing that happened, and lines are
//! only ever added. What the conversations are is worked out from all the lines in the
//! order of their ids (UUIDv7: by time), never in the order of the file, so the lines of
//! two files merge to the same conversations whatever order they come in, and a line
//! read twice counts once.
//!
//! A comment is not part of the document and not an undo step: it is taken back by
//! another line. What it is on is named by the document's ids, or a place in ticks.

use crate::{AuthorId, ConversationId, EventId, ItemId, Project, SectionId, TrackId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// What a conversation is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// The project as a whole.
    Song,
    /// One item or several, the pin on the first. It lives while one of them does.
    Items { items: Vec<ItemId> },
    /// A track or a folder.
    Track { track: TrackId },
    /// A section or a marker.
    Section { section: SectionId },
    /// A place in time, ticks of the timeline (`PPQ` a beat): on a beat, so a change of tempo
    /// keeps it where it is in the music, as it keeps a section.
    Bar { at: i64 },
    /// A stretch of time, ticks, start before end.
    Stretch { start: i64, end: i64 },
}

impl Target {
    /// Whether what it names is in `project`: an item, track or section that was deleted is
    /// not, until an undo gives it back. A place in time always is.
    pub fn exists_in(&self, project: &Project) -> bool {
        match self {
            Target::Items { items } => items.iter().any(|id| project.item(*id).is_some()),
            Target::Track { track } => project.track(*track).is_some(),
            Target::Section { section } => project.props.sections.iter().any(|s| s.id == *section),
            Target::Song | Target::Bar { .. } | Target::Stretch { .. } => true,
        }
    }
}

/// A change the assistant proposes: an action of the registry with its arguments, run with
/// `items` selected. Applying it is one undo step (O-6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub action: String,
    #[serde(default)]
    pub args: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemId>,
    /// What it does, in a line: "Raise bar 2 by 4 dB".
    pub says: String,
}

/// The assistant (*@Moody*): one author on every computer, so that a message naming it
/// names it wherever the file is read.
pub const ASSISTANT: AuthorId = AuthorId::fixed(0x0193_e000_0000_7000_8000_006d_6f6f_6479);
/// What it is called, whichever model answers for it.
pub const ASSISTANT_NAME: &str = "Moody";

/// One line of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    pub conversation: ConversationId,
    pub by: AuthorId,
    /// The author's name as it was when written: the latest line of an author names them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum What {
    /// A conversation begins, with its first message.
    Start {
        on: Target,
        text: String,
    },
    /// A message under it. A reply to a resolved conversation opens it again.
    Reply {
        text: String,
        /// The assistant's: the connection that answered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        via: Option<String>,
        /// The assistant's: a change it proposes, applied only when somebody applies it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proposal: Option<Proposal>,
    },
    /// The proposal of the message `message` was applied, by whoever wrote this line.
    Applied {
        message: EventId,
        /// Applied by the assistant from outside (`moody mcp`): the client it came through.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        via: Option<String>,
    },
    /// A message changed by the one who wrote it.
    Edit {
        message: EventId,
        text: String,
    },
    Resolve,
    Reopen,
    /// A message deleted by the one who wrote it, or with none the conversation, by the
    /// one who started it.
    Delete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<EventId>,
    },
    /// What it is on changed with the song: a split item's second piece, time put in before
    /// a bar. Written by the session after an edit, and again by its undo.
    Move {
        on: Target,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: EventId,
    pub by: AuthorId,
    pub text: String,
    pub edited: bool,
    /// The assistant's answer: the connection it came through.
    pub via: Option<String>,
    pub proposal: Option<Proposal>,
    /// Who applied its proposal, and when (the line's id); the first to do so.
    pub applied: Option<(AuthorId, EventId)>,
    /// The client the assistant applied it through, when it did.
    pub applied_via: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub id: ConversationId,
    pub on: Target,
    /// Who started it, the one who may delete it.
    pub by: AuthorId,
    /// Oldest first; the first is the one it was started with, unless it was deleted.
    pub messages: Vec<Message>,
    /// Who resolved it and when (the line's id); none while it is open.
    pub resolved: Option<(AuthorId, EventId)>,
    /// The newest line about it: what the list compares with what was read.
    pub last: EventId,
}

impl Conversation {
    pub fn is_open(&self) -> bool {
        self.resolved.is_none()
    }
}

/// A part of a message's words: words as written, or somebody named in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    Words(&'a str),
    Name(AuthorId),
}

/// How a name is kept in a message's words: the author's id, so that it still names them
/// once they write under another name.
pub fn name_mark(author: AuthorId) -> String {
    format!("@{{{author}}}")
}

/// The words of a message in pieces: what was written, and who it names.
pub fn pieces(text: &str) -> Vec<Said<'_>> {
    let mut out = Vec::new();
    let (mut words, mut i) = (0, 0);
    while let Some(at) = text[i..].find("@{").map(|a| a + i) {
        let tail = &text[at + 2..];
        match tail.find('}').and_then(|end| Some((tail[..end].parse::<AuthorId>().ok()?, end))) {
            Some((id, end)) => {
                if at > words {
                    out.push(Said::Words(&text[words..at]));
                }
                out.push(Said::Name(id));
                i = at + 2 + end + 1;
                words = i;
            }
            // Not a name: the `@{` is words like the rest.
            None => i = at + 2,
        }
    }
    if words < text.len() {
        out.push(Said::Words(&text[words..]));
    }
    out
}

/// Who the words name, each once, in the order they are named.
pub fn named(text: &str) -> Vec<AuthorId> {
    let mut out = Vec::new();
    for piece in pieces(text) {
        if let Said::Name(id) = piece
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The words with each `@` and a name of `people` that follows it kept as that person's
/// id: the longest name first, so that "@Ann Marie" is not "@Ann" and " Marie". An `@`
/// inside a word (an address) and a name that runs on into a longer word are left as they
/// are, and so is the case: "@mila" names Mila too.
pub fn mark_names(text: &str, people: &[(AuthorId, String)]) -> String {
    let mut people: Vec<&(AuthorId, String)> = people.iter().filter(|(_, n)| !n.trim().is_empty()).collect();
    people.sort_by_key(|(_, n)| std::cmp::Reverse(n.chars().count()));
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().expect("i is on a character boundary");
        let after_word = text[..i].chars().next_back().is_some_and(is_word);
        if c == '@' && !after_word {
            let tail = &text[i + 1..];
            let found = people.iter().find(|(_, name)| {
                tail.get(..name.len()).is_some_and(|head| head.to_lowercase() == name.to_lowercase())
                    && !tail[name.len()..].chars().next().is_some_and(is_word)
            });
            if let Some((id, name)) = found {
                out.push_str(&name_mark(*id));
                i += 1 + name.len();
                continue;
            }
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Every conversation of a project, worked out from the lines of its file.
#[derive(Clone, Debug, Default)]
pub struct Comments {
    events: BTreeMap<EventId, Event>,
    /// Lines that could not be read: broken, or written by a later Moody.
    skipped: usize,
    conversations: Vec<Conversation>,
    names: HashMap<AuthorId, String>,
}

impl Comments {
    /// Reads the lines of a comments file. A line that cannot be read is skipped and counted,
    /// so that a file half written by a sync, or by a later Moody, still opens.
    pub fn read(text: &str) -> Comments {
        let mut comments = Comments::default();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<Event>(line) {
                Ok(event) => {
                    comments.events.entry(event.id).or_insert(event);
                }
                Err(_) => comments.skipped += 1,
            }
        }
        comments.fold();
        comments
    }

    /// A line of the file for `event`.
    pub fn line(event: &Event) -> String {
        serde_json::to_string(event).expect("an event always serialises")
    }

    /// Takes in a line. False when it was there already.
    pub fn add(&mut self, event: Event) -> bool {
        if self.events.contains_key(&event.id) {
            return false;
        }
        self.events.insert(event.id, event);
        self.fold();
        true
    }

    /// Takes in every line of `other`, as when a synced copy of the file is read again.
    pub fn merge(&mut self, other: &Comments) {
        for (id, event) in &other.events {
            self.events.entry(*id).or_insert_with(|| event.clone());
        }
        // The same file read again: its broken lines are the ones counted before, and more.
        self.skipped = self.skipped.max(other.skipped);
        self.fold();
    }

    /// Every conversation that was started and not deleted, by when it was started.
    pub fn conversations(&self) -> &[Conversation] {
        &self.conversations
    }

    pub fn conversation(&self, id: ConversationId) -> Option<&Conversation> {
        self.conversations.iter().find(|c| c.id == id)
    }

    /// Every line, in the order of their ids.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.events.values()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The lines that could not be read.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// The name an author last wrote under.
    /// The name `author` last wrote under. The assistant is always called so, written or not.
    pub fn name(&self, author: AuthorId) -> Option<&str> {
        match author {
            ASSISTANT => Some(ASSISTANT_NAME),
            _ => self.names.get(&author).map(String::as_str),
        }
    }

    /// Everyone who has written, with the name they last wrote under, by name.
    pub fn people(&self) -> Vec<(AuthorId, String)> {
        let mut people: Vec<(AuthorId, String)> = self.names.iter().map(|(id, n)| (*id, n.clone())).collect();
        people.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
        people
    }

    /// The words as they are read: each name kept as an id is `@` and the name its author
    /// last wrote under.
    pub fn plain(&self, text: &str) -> String {
        pieces(text)
            .into_iter()
            .map(|p| match p {
                Said::Words(w) => w.to_string(),
                Said::Name(id) => format!("@{}", self.name(id).unwrap_or("someone")),
            })
            .collect()
    }

    /// Works the conversations out again from every line: the starts first, so that a line
    /// about a conversation whose start sorts later (a clock behind) still counts, then the
    /// rest in the order of their ids.
    fn fold(&mut self) {
        let mut conversations: BTreeMap<ConversationId, (EventId, Conversation)> = BTreeMap::new();
        self.names.clear();
        for e in self.events.values() {
            if !e.name.is_empty() {
                self.names.insert(e.by, e.name.clone());
            }
            if let What::Start { on, text } = &e.what {
                conversations.entry(e.conversation).or_insert_with(|| {
                    let first = Message {
                        id: e.id,
                        by: e.by,
                        text: text.clone(),
                        edited: false,
                        via: None,
                        proposal: None,
                        applied: None,
                        applied_via: None,
                    };
                    let c = Conversation {
                        id: e.conversation,
                        on: on.clone(),
                        by: e.by,
                        messages: vec![first],
                        resolved: None,
                        last: e.id,
                    };
                    (e.id, c)
                });
            }
        }
        let mut deleted = Vec::new();
        for e in self.events.values() {
            let Some((start, c)) = conversations.get_mut(&e.conversation) else { continue };
            if e.id == *start {
                continue;
            }
            c.last = c.last.max(e.id);
            match &e.what {
                // A second start under the same id is a fault of whoever wrote it.
                What::Start { .. } => {}
                What::Reply { text, via, proposal } => {
                    let (via, proposal) = (via.clone(), proposal.clone());
                    c.messages.push(Message {
                        id: e.id,
                        by: e.by,
                        text: text.clone(),
                        edited: false,
                        via,
                        proposal,
                        applied: None,
                        applied_via: None,
                    });
                    c.resolved = None;
                }
                What::Edit { message, text } => {
                    if let Some(m) = c.messages.iter_mut().find(|m| m.id == *message && m.by == e.by) {
                        m.text = text.clone();
                        m.edited = true;
                    }
                }
                What::Resolve => c.resolved = Some((e.by, e.id)),
                What::Reopen => c.resolved = None,
                What::Delete { message: Some(message) } => c.messages.retain(|m| !(m.id == *message && m.by == e.by)),
                What::Delete { message: None } => {
                    if e.by == c.by {
                        deleted.push(e.conversation);
                    }
                }
                What::Move { on } => c.on = on.clone(),
                What::Applied { message, via } => {
                    if let Some(m) =
                        c.messages.iter_mut().find(|m| m.id == *message && m.proposal.is_some() && m.applied.is_none())
                    {
                        m.applied = Some((e.by, e.id));
                        m.applied_via = via.clone();
                    }
                }
            }
        }
        let mut list: Vec<(EventId, Conversation)> = conversations
            .into_iter()
            .filter(|(id, (_, c))| !deleted.contains(id) && !c.messages.is_empty())
            .map(|(_, v)| v)
            .collect();
        list.sort_by_key(|(start, _)| *start);
        self.conversations = list.into_iter().map(|(_, c)| c).collect();
    }
}
