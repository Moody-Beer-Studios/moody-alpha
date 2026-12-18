//! The session's comments (O-1, O-2): the conversations of the project, who is writing, and
//! the lines written that the frontend has not yet added to `comments.jsonl`.
//!
//! A comment is not an undo step. What one is on follows the song, though: the second
//! piece of a split item, the item a glue made, a bar that Insert silence moves along. That
//! is a line of its own (`What::Move`), written after the edit; the undo step keeps what
//! the edit changed it from, and undoing writes that back.

use super::{Session, Step};
use crate::Error;
use moody_model::{
    ASSISTANT, ASSISTANT_NAME, AuthorId, Comments, ConversationId, Event, EventId, ItemId, LaneId, Op, PPQ, Project, Proposal,
    Target, TempoMap, What,
};
use std::collections::{BTreeSet, HashMap};

/// Two times closer than this are the same.
const NEAR: f64 = 1e-9;

/// Who writes the comments made in this session: on this computer, in the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Author {
    pub id: AuthorId,
    pub name: String,
}

/// How an edit moved time, seconds, in the order it did: what a comment on a bar follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TimeMove {
    /// From `at`, `cut` seconds went and `len` came in (`ripple::splice`).
    Splice { at: f64, cut: f64, len: f64 },
    /// A section from `start`, `len` long, went to `to` (where it lands once its own time
    /// has closed up): what was in it goes along.
    Carry { start: f64, len: f64, to: f64 },
}

impl TimeMove {
    fn map(&self, t: f64) -> f64 {
        let splice = |t: f64, at: f64, cut: f64, len: f64| {
            if t <= at + NEAR {
                t
            } else if t >= at + cut - NEAR {
                t - cut + len
            } else {
                at
            }
        };
        match *self {
            TimeMove::Splice { at, cut, len } => splice(t, at, cut, len),
            TimeMove::Carry { start, len, to } if t >= start - NEAR && t < start + len - NEAR => to + (t - start),
            TimeMove::Carry { start, len, to } => splice(splice(t, start, len, 0.0), to, 0.0, len),
        }
    }
}

/// What an edit did to time: the moves, and the tempo before the first of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct TimeMoves {
    pub(crate) moves: Vec<TimeMove>,
    pub(crate) tempo: Option<TempoMap>,
}

/// Ticks of the timeline at `secs`.
pub fn ticks_at(tempo: &TempoMap, secs: f64) -> i64 {
    (tempo.beat_at(secs.max(0.0)) * PPQ as f64).round() as i64
}

/// Seconds at `ticks` of the timeline.
pub fn secs_at(tempo: &TempoMap, ticks: i64) -> f64 {
    tempo.secs_at(ticks as f64 / PPQ as f64)
}

impl Session {
    pub fn comments(&self) -> &Comments {
        &self.comments
    }

    /// Takes in the comments read from the project's file, in place of any there were.
    pub fn set_comments(&mut self, comments: Comments) {
        self.comments = comments;
    }

    /// Takes in the lines of the file as read again (a synced folder brought some): those
    /// not here yet are added.
    pub fn merge_comments(&mut self, comments: &Comments) {
        self.comments.merge(comments);
    }

    pub fn author(&self) -> &Author {
        &self.author
    }

    pub fn set_author(&mut self, author: Author) {
        self.author = author;
    }

    /// Hands out the lines written since the last call, oldest first: the frontend adds them
    /// to `comments.jsonl` at once, not with the next save (`Store::append_comments`).
    pub fn take_comment_lines(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.comment_lines)
    }

    fn write(&mut self, conversation: ConversationId, what: What) -> EventId {
        let (by, name) = (self.author.id, self.author.name.clone());
        self.write_as(by, name, conversation, what)
    }

    fn write_as(&mut self, by: AuthorId, name: String, conversation: ConversationId, what: What) -> EventId {
        let id = EventId::new();
        let event = Event { id, conversation, by, name, what };
        self.comments.add(event.clone());
        self.comment_lines.push(event);
        id
    }

    fn open_conversation(&self, id: ConversationId) -> Result<&moody_model::Conversation, Error> {
        self.comments.conversation(id).ok_or_else(|| Error::Refused(format!("there is no conversation {id}")))
    }

    /// Starts a conversation on `on` with its first message.
    pub fn start_conversation(&mut self, on: Target, text: &str) -> Result<ConversationId, Error> {
        let text = self.marked(text)?;
        match &on {
            Target::Items { items } if items.is_empty() => return Err(Error::Refused("a comment needs an item to be on".into())),
            Target::Stretch { start, end } if end <= start => {
                return Err(Error::Refused("a stretch ends after it starts".into()));
            }
            _ if !on.exists_in(&self.project) => return Err(Error::Refused("what the comment would be on is not there".into())),
            _ => {}
        }
        let id = ConversationId::new();
        self.write(id, What::Start { on, text });
        Ok(id)
    }

    pub fn reply(&mut self, conversation: ConversationId, text: &str) -> Result<EventId, Error> {
        let text = self.marked(text)?;
        self.open_conversation(conversation)?;
        Ok(self.write(conversation, What::Reply { text, via: None, proposal: None }))
    }

    /// The assistant's answer in a conversation, by its author, through the connection
    /// `via`. Written here, on the computer that asked: the others read it as any line.
    pub fn answer(
        &mut self,
        conversation: ConversationId,
        text: &str,
        via: &str,
        proposal: Option<Proposal>,
    ) -> Result<EventId, Error> {
        let text = self.marked(text)?;
        self.open_conversation(conversation)?;
        let what = What::Reply { text, via: Some(via.to_string()), proposal };
        Ok(self.write_as(ASSISTANT, ASSISTANT_NAME.into(), conversation, what))
    }

    /// Applies the proposal of the assistant's message `message`, with its items selected:
    /// one undo step, and a line saying who applied it. Refused when it was applied, when
    /// an item it is on is gone, or when the action refuses.
    pub fn apply_proposal(&mut self, conversation: ConversationId, message: EventId) -> Result<(), Error> {
        let proposal = self.proposal_of(conversation, message)?;
        self.view_mut().selection.items = proposal.items.iter().copied().collect();
        self.run(&proposal.action, proposal.args.clone())?;
        self.mark_applied(conversation, message);
        Ok(())
    }

    /// As `apply_proposal`, by the assistant from outside, through the client `via`.
    pub fn apply_proposal_via(&mut self, conversation: ConversationId, message: EventId, via: &str) -> Result<(), Error> {
        let proposal = self.proposal_of(conversation, message)?;
        self.view_mut().selection.items = proposal.items.iter().copied().collect();
        self.run(&proposal.action, proposal.args.clone())?;
        self.mark_applied_via(conversation, message, via);
        Ok(())
    }

    /// Says that the assistant applied the proposal of `message`, through the client `via`.
    pub fn mark_applied_via(&mut self, conversation: ConversationId, message: EventId, via: &str) {
        let what = What::Applied { message, via: Some(via.to_string()) };
        self.write_as(ASSISTANT, ASSISTANT_NAME.to_string(), conversation, what);
    }

    /// The song as the proposal of `message` would leave it, worked out on a fork: this
    /// session, its undo and the engine are not touched.
    pub fn proposed(&self, conversation: ConversationId, message: EventId) -> Result<Project, Error> {
        let proposal = self.proposal_of(conversation, message)?;
        let mut fork = self.fork();
        fork.view_mut().selection.items = proposal.items.iter().copied().collect();
        fork.run(&proposal.action, proposal.args)?;
        Ok(fork.project)
    }

    /// Says that the proposal of `message` was applied, by the one writing: a line. The
    /// window runs the action itself, as it runs every action, and then says so.
    pub fn mark_applied(&mut self, conversation: ConversationId, message: EventId) {
        self.write(conversation, What::Applied { message, via: None });
    }

    /// The proposal of a message, while it can still be applied.
    pub fn proposal_of(&self, conversation: ConversationId, message: EventId) -> Result<Proposal, Error> {
        let c = self.open_conversation(conversation)?;
        let m = c.messages.iter().find(|m| m.id == message).ok_or_else(|| Error::Refused("there is no such message".into()))?;
        let proposal = m.proposal.clone().ok_or_else(|| Error::Refused("the message proposes nothing".into()))?;
        if m.applied.is_some() {
            return Err(Error::Refused("it was applied already".into()));
        }
        if proposal.items.iter().any(|id| self.project.item(*id).is_none()) {
            return Err(Error::Refused("an item it is on is gone".into()));
        }
        if self.action(&proposal.action).is_none() {
            return Err(Error::Refused(format!("Moody has no action \"{}\"", proposal.action)));
        }
        Ok(proposal)
    }

    /// Changes a message of one's own.
    pub fn edit_message(&mut self, conversation: ConversationId, message: EventId, text: &str) -> Result<(), Error> {
        let text = self.marked(text)?;
        let m = self.own_message(conversation, message)?;
        if m.text != text {
            self.write(conversation, What::Edit { message, text });
        }
        Ok(())
    }

    /// Deletes a message of one's own.
    pub fn delete_message(&mut self, conversation: ConversationId, message: EventId) -> Result<(), Error> {
        self.own_message(conversation, message)?;
        self.write(conversation, What::Delete { message: Some(message) });
        Ok(())
    }

    fn own_message(&self, conversation: ConversationId, message: EventId) -> Result<&moody_model::Message, Error> {
        let c = self.open_conversation(conversation)?;
        let m = c.messages.iter().find(|m| m.id == message).ok_or_else(|| Error::Refused("there is no such message".into()))?;
        match m.by == self.author.id {
            true => Ok(m),
            false => Err(Error::Refused("only the one who wrote a message can change it".into())),
        }
    }

    /// Deletes a whole conversation: only the one who started it can.
    pub fn delete_conversation(&mut self, conversation: ConversationId) -> Result<(), Error> {
        if self.open_conversation(conversation)?.by != self.author.id {
            return Err(Error::Refused("only the one who started a conversation can delete it".into()));
        }
        self.write(conversation, What::Delete { message: None });
        Ok(())
    }

    pub fn resolve(&mut self, conversation: ConversationId) -> Result<(), Error> {
        if self.open_conversation(conversation)?.is_open() {
            self.write(conversation, What::Resolve);
        }
        Ok(())
    }

    pub fn reopen(&mut self, conversation: ConversationId) -> Result<(), Error> {
        if !self.open_conversation(conversation)?.is_open() {
            self.write(conversation, What::Reopen);
        }
        Ok(())
    }

    /// Writes where conversations are on now, after an edit or its undo, and says where each
    /// was before: what crossing back has to write.
    pub(super) fn move_comments(&mut self, moves: Vec<(ConversationId, Target)>) -> Vec<(ConversationId, Target)> {
        let mut back = Vec::new();
        for (id, on) in moves {
            let Some(was) = self.comments.conversation(id).map(|c| c.on.clone()) else { continue };
            if was != on {
                self.write(id, What::Move { on });
                back.push((id, was));
            }
        }
        back
    }

    /// Crossing an undo or redo step: its conversations go back to where they were.
    pub(super) fn cross_comments(&mut self, step: &mut Step) -> Vec<(ConversationId, Target)> {
        self.move_comments(std::mem::take(&mut step.comments))
    }
}

fn message_text(text: &str) -> Result<String, Error> {
    let text = text.trim();
    match text.is_empty() {
        true => Err(Error::Refused("a message needs some words".into())),
        false => Ok(text.to_string()),
    }
}

impl Session {
    /// The words of a message to be written: `@` and the name of someone who has written
    /// here, or of the one writing, kept as their id.
    fn marked(&self, text: &str) -> Result<String, Error> {
        let text = message_text(text)?;
        Ok(moody_model::mark_names(&text, &self.people()))
    }

    /// Who can be named in a message: everyone who has written in the project, under the
    /// name they last wrote under, and the one writing now.
    /// The assistant is among them whether or not it has written yet.
    pub fn people(&self) -> Vec<(AuthorId, String)> {
        let mut people = self.comments.people();
        people.retain(|(id, _)| *id != self.author.id && *id != ASSISTANT);
        if !self.author.name.trim().is_empty() {
            people.push((self.author.id, self.author.name.clone()));
        }
        people.push((ASSISTANT, ASSISTANT_NAME.into()));
        people
    }
}

/// Where the conversations go after an edit made of `forwards`, whose inverses are
/// `inverses`, with `project` as it is after it:
///
/// - on items: an item new in the change, on the lane of one it is on that the change cut
///   back or removed, and over where that one was (the second piece of a split); and an
///   item that grew over one it is on that went, from beside it (a glue). Ids that went
///   stay named, so that an undo brings their pins back.
/// - on time: along with the time the edit moved; a stretch whose time all went is a bar.
pub(crate) fn follow(
    project: &Project,
    comments: &Comments,
    forwards: &[Op],
    inverses: &[Op],
    time: &TimeMoves,
) -> Vec<(ConversationId, Target)> {
    // The items the change touched, as they were: lane, start and end.
    let mut old: HashMap<ItemId, (Option<LaneId>, f64, f64)> = HashMap::new();
    for op in inverses {
        match op {
            Op::SetItem(item) => {
                let lane = project.item(item.id).map(|r| r.lane.id);
                old.insert(item.id, (lane, item.start, item.start + item.len));
            }
            Op::InsertItem { lane, item } => {
                old.insert(item.id, (Some(*lane), item.start, item.start + item.len));
            }
            _ => {}
        }
    }
    let mut new: BTreeSet<ItemId> = BTreeSet::new();
    let mut grown: BTreeSet<ItemId> = BTreeSet::new();
    for op in forwards {
        match op {
            Op::InsertItem { item, .. } if !old.contains_key(&item.id) => {
                new.insert(item.id);
            }
            Op::SetItem(item) => {
                grown.insert(item.id);
            }
            _ => {}
        }
    }
    let now = |id: ItemId| project.item(id).map(|r| (r.lane.id, r.item.start, r.item.start + r.item.len));
    let overlaps = |a: (f64, f64), b: (f64, f64)| a.0 < b.1 - NEAR && b.0 < a.1 - NEAR;

    let mut out = Vec::new();
    for c in comments.conversations() {
        let on = match &c.on {
            Target::Items { items } => {
                let mut items = items.clone();
                let touched: Vec<(ItemId, LaneId, f64, f64)> =
                    items.iter().filter_map(|id| old.get(id).and_then(|(l, a, b)| l.map(|l| (*id, l, *a, *b)))).collect();
                for (id, lane, a, b) in touched {
                    let removed = project.item(id).is_none();
                    for &n in &new {
                        if !items.contains(&n) && now(n).is_some_and(|(l, s, e)| l == lane && overlaps((s, e), (a, b))) {
                            items.push(n);
                        }
                    }
                    if removed {
                        for &g in &grown {
                            let Some((was_lane, s0, e0)) = old.get(&g).copied() else { continue };
                            let beside = was_lane == Some(lane) && s0 <= b + NEAR && a <= e0 + NEAR;
                            if !items.contains(&g)
                                && beside
                                && now(g).is_some_and(|(l, s, e)| l == lane && overlaps((s, e), (a, b)))
                            {
                                items.push(g);
                            }
                        }
                    }
                }
                Target::Items { items }
            }
            Target::Bar { at } if !time.moves.is_empty() => Target::Bar { at: moved(project, time, *at) },
            Target::Stretch { start, end } if !time.moves.is_empty() => {
                let (start, end) = (moved(project, time, *start), moved(project, time, *end));
                match end > start {
                    true => Target::Stretch { start, end },
                    false => Target::Bar { at: start },
                }
            }
            on => on.clone(),
        };
        if on != c.on {
            out.push((c.id, on));
        }
    }
    out
}

/// Where a place in ticks lands after the moves: through seconds, as they were counted
/// before the edit and as they are after it.
fn moved(project: &Project, time: &TimeMoves, ticks: i64) -> i64 {
    let before = time.tempo.as_ref().unwrap_or(&project.props.tempo);
    let secs = time.moves.iter().fold(secs_at(before, ticks), |t, m| m.map(t));
    ticks_at(&project.props.tempo, secs)
}
