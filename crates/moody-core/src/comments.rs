//! The comments' actions (O-1): starting a conversation on what is selected, answering,
//! resolving, and stepping the playhead through them. None is an undo step: each writes a
//! line of `comments.jsonl` (`session::comments`), taken back by another.

use crate::actions::{ActionDef, Context, GLOBAL, Run};
use crate::args::{Args, Param};
use crate::session::{secs_at, ticks_at};
use crate::{Error, Session};
use moody_model::{ConversationId, EventId, ItemId, SectionId, Target, TrackId};

/// Two times closer than this are the same place.
const NEAR: f64 = 1e-6;

const fn direct(
    id: &'static str,
    title: &'static str,
    contexts: &'static [Context],
    params: &'static [Param],
    enabled: fn(&Session) -> bool,
    run: fn(&mut Session, &Args) -> Result<(), Error>,
) -> ActionDef {
    ActionDef { id, title, also: "", contexts, params, enabled, run: Run::Direct(run) }
}

const CONVERSATION: Param = Param::text("conversation", "A conversation's id; empty is the one open", Some(""));

pub(crate) fn actions() -> Vec<ActionDef> {
    const ADD: &[Param] = &[
        // Empty in the window opens a field for it there; a script gives the words.
        Param::text("text", "The first message; empty opens a field for it in the window", Some("")),
        Param::text(
            "on",
            "What it is on: \"items\", \"track\", \"section\", \"range\", \"bar\", \"here\" (the range if the playhead is in it, else its bar) or \"song\"; empty is what is selected (the selected items, else the time range, else the bar at the playhead)",
            Some(""),
        ),
        Param::text(
            "id",
            "For items their ids, separated by commas; for a track or a section its id; empty is the selection",
            Some(""),
        ),
        Param::num("seconds", "For a bar, a time in it; absent is the playhead", Some(f64::NAN)),
    ];
    const REPLY: &[Param] = &[CONVERSATION, Param::text("text", "The message", None)];
    const EDIT: &[Param] = &[
        CONVERSATION,
        Param::text("message", "The message's id", None),
        // Empty in the window puts the message in the field to be changed there.
        Param::text("text", "Its new words; empty puts the message in the field in the window", Some("")),
    ];
    const ONE: &[Param] = &[CONVERSATION];
    const DELETE: &[Param] =
        &[CONVERSATION, Param::text("message", "A message of one's own; empty is the whole conversation", Some(""))];
    vec![
        direct("comment.add", "Add comment", GLOBAL, ADD, always, add),
        direct("comment.reply", "Reply to comment", GLOBAL, REPLY, any, |s, a| {
            let c = conversation(s, a)?;
            s.reply(c, a.text("text"))?;
            s.view_mut().conversation = Some(c);
            Ok(())
        }),
        direct("comment.edit", "Edit comment", GLOBAL, EDIT, any, |s, a| {
            let c = conversation(s, a)?;
            s.edit_message(c, message(a)?, a.text("text"))
        }),
        direct("comment.resolve", "Resolve comment", GLOBAL, ONE, any, |s, a| {
            let c = conversation(s, a)?;
            s.resolve(c)?;
            // Resolving closes it.
            if s.view().conversation == Some(c) {
                s.view_mut().conversation = None;
            }
            Ok(())
        }),
        direct("comment.reopen", "Reopen comment", GLOBAL, ONE, any, |s, a| {
            let c = conversation(s, a)?;
            s.reopen(c)
        }),
        direct("comment.delete", "Delete comment", GLOBAL, DELETE, any, |s, a| {
            let c = conversation(s, a)?;
            match a.text("message") {
                "" => {
                    s.delete_conversation(c)?;
                    if s.view().conversation == Some(c) {
                        s.view_mut().conversation = None;
                    }
                    Ok(())
                }
                _ => s.delete_message(c, message(a)?),
            }
        }),
        direct("comment.next", "Next comment", GLOBAL, &[], any_placed, |s, _| step(s, true)),
        direct("comment.previous", "Previous comment", GLOBAL, &[], any_placed, |s, _| step(s, false)),
    ]
}

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("comment.add", "note, remark, annotate, feedback, review, pin, sticky, mark up"),
    ("comment.reply", "answer, respond, discuss, thread"),
    ("comment.edit", "change comment, fix comment, reword"),
    ("comment.resolve", "done, close comment, dealt with, mark resolved, tick off"),
    ("comment.reopen", "unresolve, open again"),
    ("comment.delete", "remove comment, discard comment"),
    ("comment.next", "go to comment, jump to comment, next note, review"),
    ("comment.previous", "go to comment, jump to comment, previous note, review"),
];

fn always(_: &Session) -> bool {
    true
}

fn any(s: &Session) -> bool {
    !s.comments().conversations().is_empty()
}

fn any_placed(s: &Session) -> bool {
    s.comments().conversations().iter().any(|c| c.is_open() && s.comment_secs(&c.on).is_some())
}

fn conversation(s: &Session, a: &Args) -> Result<ConversationId, Error> {
    match a.text("conversation") {
        "" => s.view().conversation.ok_or_else(|| Error::Refused("no conversation is open: name one".into())),
        id => id.parse().map_err(|_| Error::Refused(format!("“{id}” is not a conversation's id"))),
    }
}

fn message(a: &Args) -> Result<EventId, Error> {
    let id = a.text("message");
    id.parse().map_err(|_| Error::Refused(format!("“{id}” is not a message's id")))
}

fn add(s: &mut Session, a: &Args) -> Result<(), Error> {
    let on = target(s, a)?;
    let c = s.start_conversation(on, a.text("text"))?;
    s.view_mut().conversation = Some(c);
    Ok(())
}

/// What `comment.add` is about: what it names, or what is selected.
fn target(s: &Session, a: &Args) -> Result<Target, Error> {
    s.comment_target(a.text("on"), a.text("id"), a.num("seconds"))
}

/// What a comment `on` (as `comment.add` takes it) with `id` and a time `at` is on.
fn target_of(s: &Session, on: &str, id: &str, at: f64) -> Result<Target, Error> {
    let tempo = &s.project().props.tempo;
    let bad = |what: &str| Error::Refused(format!("“{id}” is not {what}'s id"));
    let bar = || Target::Bar { at: ticks_at(tempo, if at.is_finite() { at } else { s.view().cursor }) };
    let range = || s.view().range.map(|(a, b)| Target::Stretch { start: ticks_at(tempo, a), end: ticks_at(tempo, b) });
    let selected: Vec<ItemId> = {
        // In the order of the song, so that the pin goes on the first.
        let mut items: Vec<_> =
            s.view().selection.items.iter().filter_map(|id| s.project().item(*id)).map(|r| (r.item.start, r.item.id)).collect();
        items.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        items.into_iter().map(|(_, id)| id).collect()
    };
    Ok(match on {
        "" if !selected.is_empty() => Target::Items { items: selected },
        "" => range().unwrap_or_else(bar),
        "song" => Target::Song,
        "items" if id.is_empty() => match selected.is_empty() {
            true => return Err(Error::Refused("select an item to comment on".into())),
            false => Target::Items { items: selected },
        },
        "items" => {
            let items: Result<Vec<ItemId>, _> = id.split(',').map(|i| i.trim().parse()).collect();
            Target::Items { items: items.map_err(|_| bad("an item"))? }
        }
        "track" if id.is_empty() => match s.view().selection.tracks.iter().next() {
            Some(track) => Target::Track { track: *track },
            None => return Err(Error::Refused("select a track to comment on".into())),
        },
        "track" => Target::Track { track: id.parse::<TrackId>().map_err(|_| bad("a track"))? },
        "section" if id.is_empty() => match moody_model::region_at(&s.project().props.sections, s.view().cursor) {
            Some(section) => Target::Section { section: section.id },
            None => return Err(Error::Refused("there is no section at the playhead".into())),
        },
        "section" => Target::Section { section: id.parse::<SectionId>().map_err(|_| bad("a section"))? },
        "range" => range().ok_or_else(|| Error::Refused("there is no time range".into()))?,
        "bar" => bar(),
        "here" => {
            let t = if at.is_finite() { at } else { s.view().cursor };
            match s.view().range.filter(|(a, b)| t >= *a && t < *b) {
                Some(_) => range().expect("checked above"),
                None => bar(),
            }
        }
        other => return Err(Error::Refused(format!("a comment cannot be on “{other}”"))),
    })
}

/// Moves the playhead to the next open conversation that has a place in time after it, or
/// the one before it, and opens that.
fn step(s: &mut Session, later: bool) -> Result<(), Error> {
    let cursor = s.view().cursor;
    let mut placed: Vec<(f64, ConversationId)> = s
        .comments()
        .conversations()
        .iter()
        .filter(|c| c.is_open())
        .filter_map(|c| s.comment_secs(&c.on).map(|t| (t, c.id)))
        .collect();
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let open = s.view().conversation;
    // Among those at the playhead, the order of the list: past the one open.
    let at_open = placed.iter().position(|(t, c)| Some(*c) == open && (t - cursor).abs() < NEAR);
    let found = match (later, at_open) {
        (true, Some(n)) => placed.get(n + 1).copied(),
        (true, None) => placed.iter().find(|(t, _)| *t > cursor + NEAR).copied(),
        (false, Some(n)) => n.checked_sub(1).map(|n| placed[n]),
        (false, None) => placed.iter().rev().find(|(t, _)| *t < cursor - NEAR).copied(),
    };
    let (t, c) = found.ok_or_else(|| {
        Error::Refused(
            if later { "there is no open comment after the playhead" } else { "there is no open comment before the playhead" }
                .into(),
        )
    })?;
    let view = s.view_mut();
    view.cursor = t;
    view.conversation = Some(c);
    Ok(())
}

impl Session {
    /// What a comment would be on: `on` as `comment.add` takes it ("items", "track",
    /// "section", "range", "bar", "song"; empty is what is selected), with an `id` for what
    /// it names and a time `seconds` for a bar (NaN: the playhead).
    pub fn comment_target(&self, on: &str, id: &str, seconds: f64) -> Result<Target, Error> {
        target_of(self, on, id, seconds)
    }

    /// Where a conversation is in time, seconds: an item's start, a section's, a bar's. None
    /// for the song, a track, and what was deleted.
    pub fn comment_secs(&self, on: &Target) -> Option<f64> {
        let project = self.project();
        let tempo = &project.props.tempo;
        match on {
            Target::Items { items } => items.iter().filter_map(|id| project.item(*id)).map(|r| r.item.start).reduce(f64::min),
            Target::Section { section } => project.props.sections.iter().find(|s| s.id == *section).map(|s| s.start),
            Target::Bar { at } => Some(secs_at(tempo, *at)),
            Target::Stretch { start, .. } => Some(secs_at(tempo, *start)),
            Target::Song | Target::Track { .. } => None,
        }
    }
}
