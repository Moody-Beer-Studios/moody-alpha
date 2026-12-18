//! The tools the assistant may call, here and through `moody mcp`: `describe` the song,
//! `analyse` an item or a stretch of a track, list the `actions` it can propose, and
//! `propose` one. They read the session and change nothing: a proposal is applied only when
//! somebody applies it.

use crate::describe;
use crate::wire::{Call, Tool};
use moody_core::{Kind, Lit, Run, Session};
use moody_model::{ItemId, Proposal, Target};
use serde_json::{Value, json};

/// The most actions `actions` lists with their arguments.
const LISTED: usize = 30;
/// The titles of a group's first actions that `actions` shows to say what the group is.
const EXAMPLES: usize = 2;

pub fn tools() -> Vec<Tool> {
    let tool = |name: &str, doc: &str, schema: Value| Tool { name: name.into(), doc: doc.into(), schema };
    vec![
        tool(
            "describe",
            "The song as a whole: its length, tempo, signature, key, sections and tracks.",
            json!({ "type": "object", "properties": {} }),
        ),
        tool(
            "analyse",
            "An analysis as text: of an item (by its id or name), or of what plays on a track (by name) from one bar to \
             another; with nothing named, of what the conversation is on. Loudness by bar, hits against the sixteenth \
             grid, sung notes with their cents, MIDI notes.",
            json!({ "type": "object", "properties": {
                "item": { "type": "string", "description": "An item's id or name" },
                "track": { "type": "string", "description": "A track's name" },
                "from_bar": { "type": "integer", "description": "The first bar, counted from 1" },
                "to_bar": { "type": "integer", "description": "The last bar, counted from 1" }
            } }),
        ),
        tool(
            "actions",
            "The actions Moody can apply, which a proposal names: each with its id, title and arguments. Give words to \
             find (\"gain\", \"quantize\", \"tempo\"), or a group to list its actions; with neither, the groups.",
            json!({ "type": "object", "properties": {
                "find": { "type": "string", "description": "Words in the actions' ids or titles" },
                "group": { "type": "string", "description": "A group, from `actions` with neither: \"item\", \"track\"" }
            } }),
        ),
        tool(
            "propose",
            "Proposes one change for the people in the conversation to audition and apply: an action by its id with its \
             arguments, run with the items named selected (by default the items the conversation is on). Nothing changes \
             until somebody applies it. Propose at most one, and say in your answer what it does.",
            json!({ "type": "object", "properties": {
                "action": { "type": "string", "description": "An action's id, from `actions`" },
                "args": { "type": "object", "description": "Its arguments, by name" },
                "items": { "type": "array", "items": { "type": "string" }, "description": "The ids of the items it acts on" },
                "says": { "type": "string", "description": "What it does, in a short line: \"Raise bar 2 by 4 dB\"" }
            }, "required": ["action", "says"] }),
        ),
    ]
}

/// What a call came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Ran {
    /// Words to send back.
    Said(String),
    /// It could not be done: why, sent back as a failure.
    Failed(String),
    /// A proposal, kept for the answer; the words go back.
    Proposed(Proposal, String),
}

impl Ran {
    /// What goes back to the model, and whether it failed.
    pub fn result(&self) -> (String, bool) {
        match self {
            Ran::Said(text) | Ran::Proposed(_, text) => (text.clone(), false),
            Ran::Failed(why) => (why.clone(), true),
        }
    }
}

/// What the assistant's line says while the call runs: "is analysing Gtr 1…".
pub fn doing(session: &Session, call: &Call) -> String {
    let text = |key: &str| call.input[key].as_str().unwrap_or_default().to_string();
    match call.name.as_str() {
        "describe" => "is reading the song…".into(),
        "analyse" if !text("item").is_empty() => {
            let name = find_item(session, &text("item"))
                .and_then(|id| session.project().item(id))
                .map(|found| found.item.name.clone().unwrap_or_else(|| found.track.props.name.clone()));
            format!("is analysing {}…", name.unwrap_or_else(|| text("item")))
        }
        "analyse" if !text("track").is_empty() => format!("is analysing {}…", text("track")),
        "analyse" => "is analysing…".into(),
        "actions" => "is looking for what it can do…".into(),
        "propose" => "is writing a proposal…".into(),
        _ => "is thinking…".into(),
    }
}

/// Runs a call against the session, about the conversation on `on`.
pub fn run(session: &Session, on: &Target, call: &Call) -> Ran {
    let input = &call.input;
    let text = |key: &str| input[key].as_str().unwrap_or_default().trim().to_string();
    match call.name.as_str() {
        "describe" => Ran::Said(describe::song(session)),
        "analyse" => analyse(session, on, &text("item"), &text("track"), bar(&input["from_bar"]), bar(&input["to_bar"])),
        "actions" => Ran::Said(actions(session, &text("find"), &text("group"))),
        "propose" => propose(session, on, input),
        other => Ran::Failed(format!("there is no tool \"{other}\"")),
    }
}

fn bar(value: &Value) -> Option<u32> {
    value.as_u64().or_else(|| value.as_f64().map(|n| n as u64)).map(|n| n.max(1) as u32)
}

/// An item by its id, or by its name or its track's.
fn find_item(session: &Session, named: &str) -> Option<ItemId> {
    let project = session.project();
    if let Some(id) = named.parse::<ItemId>().ok().filter(|id| project.item(*id).is_some()) {
        return Some(id);
    }
    let named = named.to_lowercase();
    project.all_tracks().into_iter().find_map(|track| {
        track.lanes.iter().flat_map(|l| l.items.iter()).find_map(|item| {
            let name = item.name.clone().unwrap_or_default().to_lowercase();
            (name == named || (name.is_empty() && track.props.name.to_lowercase() == named)).then_some(item.id)
        })
    })
}

fn analyse(session: &Session, on: &Target, item: &str, track: &str, from: Option<u32>, to: Option<u32>) -> Ran {
    let project = session.project();
    let tempo = &project.props.tempo;
    if !item.is_empty() {
        return match find_item(session, item).and_then(|id| project.item(id)) {
            Some(found) => Ran::Said(describe::item(session, found.track, found.item)),
            None => Ran::Failed(format!("there is no item \"{item}\"")),
        };
    }
    if !track.is_empty() {
        let Some(t) = project.all_tracks().into_iter().find(|t| t.props.name.eq_ignore_ascii_case(track)) else {
            return Ran::Failed(format!("there is no track \"{track}\""));
        };
        let start = from.map_or(0.0, |b| tempo.bar_start_secs(b - 1));
        let end = to.map_or(project.end(), |b| tempo.bar_start_secs(b));
        let mut out = format!("Track \"{}\":\n", t.props.name);
        for i in t.lanes.iter().flat_map(|l| l.items.iter()).filter(|i| !i.mute && i.end() > start && i.start < end) {
            out.push('\n');
            out.push_str(&describe::item(session, t, i));
        }
        return Ran::Said(out);
    }
    if let (Some(a), Some(b)) = (from, to) {
        return Ran::Said(describe::stretch(session, tempo.bar_start_secs(a - 1), tempo.bar_start_secs(b)));
    }
    Ran::Said(describe::on(session, on))
}

/// The actions a proposal can name: those that change the song as one undo step, and not
/// the comments themselves.
fn proposable(session: &Session) -> impl Iterator<Item = &moody_core::ActionDef> {
    session.actions().iter().filter(|a| matches!(a.run, Run::Edit(_)) && !a.id.starts_with("comment."))
}

/// An action's group: what its id has before the dot.
fn group(id: &str) -> &str {
    id.split_once('.').map_or(id, |(group, _)| group)
}

/// With nothing asked, the groups only, so that an assistant outside does not pay for 250
/// titles before it knows what it looks for.
fn actions(session: &Session, find: &str, group_named: &str) -> String {
    let words: Vec<String> = find.split_whitespace().map(str::to_lowercase).collect();
    let group_named = group_named.trim_end_matches('.').to_lowercase();
    if words.is_empty() && group_named.is_empty() {
        let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
        for a in proposable(session) {
            match groups.iter_mut().find(|(g, _)| *g == group(a.id)) {
                Some((_, titles)) => titles.push(a.title),
                None => groups.push((group(a.id), vec![a.title])),
            }
        }
        let count: usize = groups.iter().map(|(_, titles)| titles.len()).sum();
        let mut out = format!(
            "{count} actions in {} groups. Give a group to list its actions, or words to find actions with their \
             arguments:\n",
            groups.len()
        );
        for (g, titles) in &groups {
            let more = if titles.len() > EXAMPLES { ", …" } else { "" };
            out.push_str(&format!("- {g} ({}): {}{more}\n", titles.len(), titles[..titles.len().min(EXAMPLES)].join(", ")));
        }
        return out;
    }
    let found: Vec<_> = proposable(session)
        .filter(|a| group_named.is_empty() || group(a.id) == group_named)
        .filter(|a| {
            let hay = format!("{} {} {}", a.id, a.title, a.also).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect();
    if found.is_empty() {
        return match words.is_empty() {
            true => format!("There is no group \"{group_named}\". Ask with neither words nor a group for the groups."),
            false => format!("No action matches \"{find}\". Try fewer or other words, or a group."),
        };
    }
    if found.len() > LISTED {
        let mut out = format!("{} actions (ask with words to see their arguments):\n", found.len());
        for a in found {
            out.push_str(&format!("- {} \"{}\"\n", a.id, a.title));
        }
        return out;
    }
    let mut out = String::new();
    for a in found {
        out.push_str(&format!("- {} \"{}\"", a.id, a.title));
        if a.params.is_empty() {
            out.push_str(", no arguments; it acts on the selected items or what is under the cursor\n");
            continue;
        }
        out.push_str(", arguments:\n");
        for p in a.params {
            let kind = match p.kind {
                Kind::Number => "number",
                Kind::Text => "text",
                Kind::Bool => "true or false",
            };
            let default = match p.default {
                Some(Lit::Num(n)) => format!(", default {n}"),
                Some(Lit::Text(t)) => format!(", default \"{t}\""),
                Some(Lit::Bool(b)) => format!(", default {b}"),
                None => ", required".into(),
            };
            out.push_str(&format!("    {} ({kind}{default}): {}\n", p.name, p.doc));
        }
    }
    out
}

fn propose(session: &Session, on: &Target, input: &Value) -> Ran {
    let action = input["action"].as_str().unwrap_or_default().trim();
    let Some(def) = proposable(session).find(|a| a.id == action) else {
        return Ran::Failed(format!("\"{action}\" is not an action a proposal can name: call actions to find one"));
    };
    let args = match &input["args"] {
        Value::Null => json!({}),
        args => args.clone(),
    };
    if let Err(why) = moody_core::Args::parse(def.params, &args) {
        return Ran::Failed(format!("{}: {why}", def.id));
    }
    let named: Vec<String> = input["items"]
        .as_array()
        .map(|ids| ids.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let items = match named.is_empty() {
        true => match on {
            Target::Items { items } => items.clone(),
            _ => Vec::new(),
        },
        false => {
            let mut items = Vec::new();
            for name in &named {
                match find_item(session, name) {
                    Some(id) => items.push(id),
                    None => return Ran::Failed(format!("there is no item \"{name}\"")),
                }
            }
            items
        }
    };
    let says = input["says"].as_str().unwrap_or(def.title).trim().to_string();
    let proposal = Proposal { action: def.id.to_string(), args, items, says: says.clone() };
    Ran::Proposed(
        proposal,
        format!(
            "Proposed: {says}. It is shown under your answer with Audition and Apply. Now answer in words: what it \
             does, and what was asked that it leaves out, to do next."
        ),
    )
}
