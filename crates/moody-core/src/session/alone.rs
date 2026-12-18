//! What a step changed, field by field, worked out from its copies, and taking one step
//! back alone (the design page's `history`): only the fields it changed are set back, and
//! only when no later step changed them again. Steps that did come along, as one step.

use super::{Session, Step, put_back_states};
use crate::Error;
use moody_model::{AutoOwner, FxId, Op, Project};
use serde_json::Value;
use std::collections::HashMap;

/// A step of a path into a thing's JSON: a field, or the element of a list with this id.
#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Field(String),
    Id(Value),
}

/// One thing a step changed: what (`track:…`, `item:…`, `project`), where in it, and its
/// value before and after. A thing put in or taken out whole has an empty path.
#[derive(Clone, Debug)]
struct Touch {
    key: String,
    path: Vec<Seg>,
    before: Value,
    after: Value,
}

impl Touch {
    /// Whether `other` changed the same thing, or a part of it, or what holds it.
    fn meets(&self, other: &Touch) -> bool {
        let n = self.path.len().min(other.path.len());
        self.key == other.key && self.path[..n] == other.path[..n]
    }
}

/// Whether the edit replaces a thing's settings (and only some may differ), or puts in or
/// takes out the thing whole.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Set,
    Whole,
}

fn owner_key(owner: AutoOwner) -> String {
    match owner {
        AutoOwner::Track(id) => format!("automation:{id}"),
        AutoOwner::Master => "automation:master".into(),
    }
}

/// `value` as JSON; what will not serialise is null.
macro_rules! json {
    ($v:expr) => {
        serde_json::to_value($v).unwrap_or(Value::Null)
    };
}

/// What an edit touches, as what it leaves there.
fn payload(op: &Op) -> (String, Kind, Value) {
    match op {
        Op::SetRecordRate(rate) => ("record rate".into(), Kind::Set, json!(rate)),
        Op::AddSource(source) => (format!("source:{}", source.id), Kind::Whole, json!(source)),
        Op::RemoveSource(id) => (format!("source:{id}"), Kind::Whole, Value::Null),
        Op::SetSource(source) => (format!("source:{}", source.id), Kind::Set, json!(source)),
        Op::SetProject { props } => ("project".into(), Kind::Set, json!(props)),
        Op::InsertTrack { track, .. } => (format!("track:{}", track.id), Kind::Whole, json!(track)),
        Op::RemoveTrack(id) => (format!("track:{id}"), Kind::Whole, Value::Null),
        Op::SetTrack { id, props } => (format!("track:{id}"), Kind::Set, json!(props)),
        Op::InsertItem { item, .. } => (format!("item:{}", item.id), Kind::Whole, json!(item)),
        Op::RemoveItem(id) => (format!("item:{id}"), Kind::Whole, Value::Null),
        Op::SetItem(item) => (format!("item:{}", item.id), Kind::Set, json!(item)),
        Op::InsertLane { lane, .. } => (format!("lane:{}", lane.id), Kind::Whole, json!(lane)),
        Op::RemoveLane(id) => (format!("lane:{id}"), Kind::Whole, Value::Null),
        Op::SetLane { id, name } => (format!("lane:{id}"), Kind::Set, serde_json::json!({ "name": name })),
        Op::MoveLane { id, index } => (format!("lane order:{id}"), Kind::Set, json!(index)),
        Op::SetAutomation { owner, automation } => (owner_key(*owner), Kind::Set, json!(automation)),
    }
}

/// The track an edit of an item or a lane is on, in the first of `projects` that knows.
fn track_of(op: &Op, projects: &[&Project]) -> Option<String> {
    let find = |f: &dyn Fn(&Project) -> Option<moody_model::TrackId>| projects.iter().find_map(|p| f(p));
    let track = match op {
        Op::InsertItem { lane, .. } => find(&|p| p.lane(*lane).map(|(t, _)| t.id)),
        Op::RemoveItem(id) => find(&|p| p.item(*id).map(|r| r.track.id)),
        Op::SetItem(item) => find(&|p| p.item(item.id).map(|r| r.track.id)),
        Op::InsertLane { track, .. } => Some(*track),
        Op::RemoveLane(id) | Op::SetLane { id, .. } | Op::MoveLane { id, .. } => find(&|p| p.lane(*id).map(|(t, _)| t.id)),
        _ => None,
    }?;
    Some(format!("track:{track}"))
}

/// The leaves where `a` and `b` differ. Lists whose elements have the same ids in the same
/// order are compared element by element; any other list differs as a whole.
fn diff(path: &mut Vec<Seg>, a: &Value, b: &Value, out: &mut Vec<(Vec<Seg>, Value, Value)>) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                path.push(Seg::Field(k.clone()));
                diff(path, x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), out);
                path.pop();
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            let ids = |v: &Vec<Value>| v.iter().map(|e| e.get("id").cloned()).collect::<Option<Vec<Value>>>();
            match (ids(x), ids(y)) {
                (Some(i), Some(j)) if i == j && !i.is_empty() => {
                    for ((id, a), b) in i.into_iter().zip(x).zip(y) {
                        path.push(Seg::Id(id));
                        diff(path, a, b, out);
                        path.pop();
                    }
                }
                _ => out.push((path.clone(), a.clone(), b.clone())),
            }
        }
        _ => out.push((path.clone(), a.clone(), b.clone())),
    }
}

/// What a step changed, from the edits that take it back (`before`, in the order they
/// apply) and those that make it again (`after`, in the order they were made).
fn touches(before: &[Op], after: &[Op], states: &[FxId], projects: &[&Project]) -> Vec<Touch> {
    // The last edit of a thing taking it back leaves it as it was before; the first one
    // making it again, as it was after.
    let mut was: HashMap<String, (Kind, Value)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for op in before {
        let (key, kind, value) = payload(op);
        if !order.contains(&key) {
            order.push(key.clone());
        }
        was.insert(key, (kind, value));
    }
    let mut now: HashMap<String, (Kind, Value)> = HashMap::new();
    for op in after.iter().rev() {
        let (key, kind, value) = payload(op);
        if !order.contains(&key) {
            order.push(key.clone());
        }
        now.insert(key, (kind, value));
    }
    let mut out = Vec::new();
    for key in order {
        let (a, b) = (was.get(&key), now.get(&key));
        match (a, b) {
            (Some((Kind::Set, a)), Some((Kind::Set, b))) => {
                let mut leaves = Vec::new();
                diff(&mut Vec::new(), a, b, &mut leaves);
                // Arming follows the selection outside the history (`set_armed`): no step's.
                leaves.retain(|(path, _, _)| path.last() != Some(&Seg::Field("armed".into())));
                out.extend(leaves.into_iter().map(|(path, before, after)| Touch { key: key.clone(), path, before, after }));
            }
            _ => {
                let value = |v: Option<&(Kind, Value)>| v.map_or(Value::Null, |(_, v)| v.clone());
                out.push(Touch { key: key.clone(), path: Vec::new(), before: value(a), after: value(b) })
            }
        }
    }
    // An item's or a lane's edit is one of its track's too: taking back the track takes
    // them with it.
    for op in before.iter().chain(after) {
        if let Some(track) = track_of(op, projects) {
            let (key, _, _) = payload(op);
            let touch = Touch { key: track, path: vec![Seg::Field(key)], before: Value::Null, after: Value::Null };
            if !out.iter().any(|t| t.key == touch.key && t.path == touch.path) {
                out.push(touch);
            }
        }
    }
    out.extend(states.iter().map(|fx| Touch {
        key: format!("fx:{fx}"),
        path: Vec::new(),
        before: Value::Null,
        after: Value::Null,
    }));
    out
}

/// The edits of a step as they apply, both ways: those that take it back and those that
/// make it again.
struct Pair {
    before: Vec<Op>,
    touches: Vec<Touch>,
}

/// Sets `leaf` in `value` to `to`. False when the path is not there any more.
fn set_at(value: &mut Value, path: &[Seg], to: Value) -> bool {
    let Some((first, rest)) = path.split_first() else {
        *value = to;
        return true;
    };
    let next = match first {
        Seg::Field(k) => value.as_object_mut().map(|o| o.entry(k.clone()).or_insert(Value::Null)),
        Seg::Id(id) => value.as_array_mut().and_then(|a| a.iter_mut().find(|e| e.get("id") == Some(id))),
    };
    next.is_some_and(|next| set_at(next, rest, to))
}

/// The thing `op` sets, as it is in `project` now.
fn current(op: &Op, project: &Project) -> Option<Value> {
    Some(match op {
        Op::SetRecordRate(_) => json!(&project.record_rate),
        Op::SetSource(s) => json!(project.source(s.id)?),
        Op::SetProject { .. } => json!(&project.props),
        Op::SetTrack { id, .. } => json!(&project.track(*id)?.props),
        Op::SetItem(item) => json!(project.item(item.id)?.item),
        Op::SetLane { id, .. } => serde_json::json!({ "name": project.lane(*id)?.1.name }),
        Op::SetAutomation { owner: AutoOwner::Track(id), .. } => json!(&project.track(*id)?.automation),
        Op::SetAutomation { owner: AutoOwner::Master, .. } => json!(&project.props.master.automation),
        _ => return None,
    })
}

/// `op` again, setting `value`.
fn rebuilt(op: &Op, value: Value) -> Result<Op, serde_json::Error> {
    Ok(match op {
        Op::SetRecordRate(_) => Op::SetRecordRate(serde_json::from_value(value)?),
        Op::SetSource(_) => Op::SetSource(serde_json::from_value(value)?),
        Op::SetProject { .. } => Op::SetProject { props: serde_json::from_value(value)? },
        Op::SetTrack { id, .. } => Op::SetTrack { id: *id, props: serde_json::from_value(value)? },
        Op::SetItem(_) => Op::SetItem(serde_json::from_value(value)?),
        Op::SetLane { id, .. } => Op::SetLane { id: *id, name: serde_json::from_value(value["name"].clone())? },
        Op::SetAutomation { owner, .. } => Op::SetAutomation { owner: *owner, automation: serde_json::from_value(value)? },
        other => other.clone(),
    })
}

/// An op of a step, with the leaves it changed: where, and the values before and after.
type Edit = (Op, Vec<(Vec<Seg>, Value, Value)>);

impl Session {
    /// The edits of the undo side's steps from the `n`th (counted from the oldest) to the
    /// newest, both ways, worked out by taking them back one by one on a copy.
    fn undo_pairs(&self, n: usize) -> Vec<Pair> {
        let mut project = self.project.clone();
        let mut pairs = Vec::new();
        for step in self.undo[n.min(self.undo.len())..].iter().rev() {
            pairs.push(self.pair_of(step, &mut project, false));
        }
        pairs.reverse();
        pairs
    }

    /// The edits of the redo side's step that is `m`th to come back, both ways.
    fn redo_pair(&self, m: usize) -> Option<Pair> {
        let mut project = self.project.clone();
        let steps: Vec<&Step> = self.redo.iter().rev().take(m + 1).collect();
        let mut last = None;
        for step in steps {
            last = Some(self.pair_of(step, &mut project, true));
        }
        last
    }

    /// Crosses `step` on `project`: what it was, what it is, and what it touched. `forward`
    /// for a step of redo, whose edits make it rather than take it back.
    fn pair_of(&self, step: &Step, project: &mut Project, forward: bool) -> Pair {
        let mut ops = step.ops.clone();
        put_back_states(project, &mut ops);
        let was = project.clone();
        let mut back = Vec::new();
        for op in &ops {
            match op.clone().apply(project) {
                Ok(inverse) => back.push(inverse),
                Err(_) => break,
            }
        }
        let (before, after) = if forward { (back, ops) } else { (ops, back) };
        let fx: Vec<FxId> = step.states.iter().map(|(fx, _)| *fx).collect();
        let touches = touches(&before, &after, &fx, &[&was, project, &self.project]);
        Pair { before, touches }
    }

    fn pair(&self, n: usize) -> Option<Pair> {
        match n.checked_sub(self.undo.len()) {
            None => self.undo_pairs(n).into_iter().next(),
            Some(m) => self.redo_pair(m),
        }
    }

    /// The `n`th step's changes in words, counted from the oldest: `Pan of Bass, C → L40`.
    pub fn history_changes(&self, n: usize) -> Vec<String> {
        let Some(pair) = self.pair(n) else { return Vec::new() };
        pair.touches.iter().filter_map(|t| self.say(t)).collect()
    }

    /// The later steps, up to the present, that changed what the `n`th step changed (and
    /// what they changed in turn): those that taking it back alone would take with it.
    /// Refused for a step that is not on the undo side, outside the document, or taken back
    /// alone already.
    pub fn alone_with(&self, n: usize) -> Result<Vec<usize>, String> {
        let step = self.undo.get(n).ok_or("only a step that is done can be taken back alone")?;
        if step.outside.is_some() {
            return Err("a step outside the project cannot be taken back alone".into());
        }
        if self.taken_back(step.id).is_some() {
            return Err("that step was taken back alone already".into());
        }
        Ok(Self::later(&self.undo_pairs(n)).into_iter().map(|j| n + j).collect())
    }

    /// Of `pairs`, the first step's and those after, the ones after that touch what the
    /// first touched, as indices into `pairs`.
    fn later(pairs: &[Pair]) -> Vec<usize> {
        let Some(first) = pairs.first() else { return Vec::new() };
        let mut held: Vec<&Touch> = first.touches.iter().collect();
        let mut with = Vec::new();
        for (j, pair) in pairs.iter().enumerate().skip(1) {
            if pair.touches.iter().any(|t| held.iter().any(|h| h.meets(t))) {
                with.push(j);
                held.extend(pair.touches.iter());
            }
        }
        with
    }

    /// The time the step `id` was taken back alone, while the step that did it is done.
    pub(super) fn taken_back(&self, id: u64) -> Option<u64> {
        self.undo.iter().find(|s| s.alone_of.contains(&id)).map(|s| s.made)
    }

    /// Takes back the `n`th step alone, counted from the oldest, as a new step: only what
    /// it changed is set back, and every later step stays. When later steps changed the same
    /// things it is refused, unless `with_later`: then they are taken back with it, as one
    /// step. ⌘Z brings it all back.
    pub fn undo_alone(&mut self, n: usize, with_later: bool) -> Result<(), Error> {
        self.commit_preview();
        self.holding_history(|s| s.undo_alone_now(n, with_later))
    }

    fn undo_alone_now(&mut self, n: usize, with_later: bool) -> Result<(), Error> {
        let later = self.alone_with(n).map_err(Error::Refused)?;
        let title = self.undo[n].title.clone();
        if !later.is_empty() && !with_later {
            let steps = if later.len() == 1 { "1 later step".into() } else { format!("{} later steps", later.len()) };
            return Err(Error::Refused(format!("“{title}” was changed again by {steps}")));
        }
        let pairs = self.undo_pairs(n);
        let chosen: Vec<usize> = std::iter::once(0).chain(later.iter().map(|j| j - n)).collect();
        let name = match later.len() {
            0 => format!("Undo alone: {title}"),
            k => format!("Undo alone: {title} and {k} later"),
        };
        let ids: Vec<u64> = chosen.iter().map(|j| self.undo[n + j].id).collect();
        let settings: Vec<(FxId, Option<crate::states::StateRef>)> =
            chosen.iter().rev().flat_map(|j| self.undo[n + j].states.clone()).collect();
        let depth = self.undo.len();
        let plan: Vec<&Pair> = chosen.iter().rev().map(|j| &pairs[*j]).collect();
        // Each step's edits, newest first: what it put in or took out goes as it is, what
        // it set is set back only where it changed.
        let mut edits: Vec<Vec<Edit>> = Vec::new();
        for pair in &plan {
            let mut last: HashMap<String, usize> = HashMap::new();
            for (i, op) in pair.before.iter().enumerate() {
                last.insert(payload(op).0, i);
            }
            let mut steps = Vec::new();
            for (i, op) in pair.before.iter().enumerate() {
                let (key, kind, _) = payload(op);
                match kind {
                    // A recording's file stays: sources only go last (`RemoveSource`).
                    Kind::Whole if matches!(op, Op::RemoveSource(_)) => {}
                    Kind::Whole => steps.push((op.clone(), Vec::new())),
                    Kind::Set if matches!(op, Op::MoveLane { .. }) => steps.push((op.clone(), Vec::new())),
                    Kind::Set if last.get(&key) == Some(&i) => {
                        let leaves = pair.touches.iter().filter(|t| t.key == key && !t.path.is_empty());
                        steps.push((op.clone(), leaves.map(|t| (t.path.clone(), t.before.clone(), t.after.clone())).collect()));
                    }
                    Kind::Set => {}
                }
            }
            edits.push(steps);
        }
        self.edit(&name, |t| {
            for steps in edits {
                for (op, leaves) in steps {
                    if leaves.is_empty() {
                        if matches!(op, Op::MoveLane { .. } | Op::SetLane { .. } | Op::SetRecordRate(_))
                            || payload(&op).1 == Kind::Whole
                        {
                            t.apply(op)?;
                        }
                        continue;
                    }
                    let Some(mut value) = current(&op, t.project()) else {
                        return Err(Error::Refused(format!("what “{title}” changed is gone")));
                    };
                    for (path, before, _) in leaves {
                        set_at(&mut value, &path, before);
                    }
                    let op =
                        rebuilt(&op, value).map_err(|e| Error::Refused(format!("“{title}” cannot be taken back alone: {e}")))?;
                    t.apply(op)?;
                }
            }
            Ok(())
        })?;
        // The plug-ins' settings it changed get those they had before.
        if !settings.is_empty() {
            let mut states = Vec::new();
            for (fx, before) in settings {
                states.push((fx, self.cross_settings(&name, fx, before)));
            }
            if self.undo.len() == depth {
                self.undo.push(Step {
                    title: name.clone(),
                    ops: Vec::new(),
                    selection: self.view.selection.clone(),
                    comments: Vec::new(),
                    outside: None,
                    states: Vec::new(),
                    made: super::now_secs(),
                    id: super::step_id(),
                    alone_of: Vec::new(),
                });
                self.redo.clear();
                self.revision += 1;
            }
            if let Some(step) = self.undo.last_mut() {
                step.states.extend(states);
            }
        }
        let made = self.undo.len() > depth;
        match self.undo.last_mut() {
            Some(step) if made => step.alone_of = ids,
            _ => return Err(Error::Refused(format!("“{title}” changed nothing that is still there"))),
        }
        Ok(())
    }

    /// One change in words, or none for what only says where a thing lives.
    fn say(&self, touch: &Touch) -> Option<String> {
        let project = &self.project;
        let (kind, id) = touch.key.split_once(':').unwrap_or((touch.key.as_str(), ""));
        let track_name =
            |id: &str| project.all_tracks().into_iter().find(|t| t.id.to_string() == id).map(|t| t.props.name.clone());
        let thing = match kind {
            "track" => track_name(id).or_else(|| {
                touch.before.get("props").or(touch.after.get("props")).and_then(|p| p["name"].as_str()).map(String::from)
            }),
            "item" => Some(item_name(project, id, touch)),
            "automation" if id == "master" => Some("the master's automation".into()),
            "automation" => track_name(id).map(|n| format!("the automation of {n}")),
            "lane" | "lane order" => Some("a take lane".into()),
            "source" => Some("a file".into()),
            "fx" => {
                let fx = project
                    .all_tracks()
                    .into_iter()
                    .find_map(|t| t.props.fx.iter().find(|f| f.id.to_string() == id).map(|f| (f.clone(), t.props.name.clone())));
                return Some(match fx {
                    Some((slot, track)) => format!("The settings of {} on {track}", fx_name(&slot)),
                    None => "A plug-in's settings".into(),
                });
            }
            "project" => None,
            _ => None,
        };
        if touch.path.is_empty() {
            let what = match kind {
                "track" => "track",
                "item" => "item",
                "lane" => "take lane",
                "source" => "file",
                _ => "thing",
            };
            let named = thing.map_or(String::new(), |t| format!(" {t}"));
            return Some(match (&touch.before, &touch.after) {
                (Value::Null, Value::Null) => return None,
                (Value::Null, _) => format!("Added the {what}{named}"),
                (_, Value::Null) => format!("Removed the {what}{named}"),
                _ => format!("Replaced the {what}{named}"),
            });
        }
        if touch.before.is_null() && touch.after.is_null() {
            return None;
        }
        let field = field_name(&touch.path, kind);
        let of = thing.map_or(String::new(), |t| format!(" of {t}"));
        Some(format!("{field}{of}, {} → {}", value_text(&touch.path, &touch.before), value_text(&touch.path, &touch.after)))
    }
}

fn fx_name(slot: &moody_model::FxSlot) -> String {
    match &slot.kind {
        moody_model::FxKind::Plugin { name, .. } => name.clone(),
        moody_model::FxKind::Builtin { .. } => json!(&slot.kind)
            .get("builtin")
            .and_then(|b| b.get("kind").or(b.get("type")))
            .and_then(Value::as_str)
            .map_or("a built-in".into(), String::from),
    }
}

fn item_name(project: &Project, id: &str, touch: &Touch) -> String {
    let named = |v: &Value| v.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(String::from);
    let found = project.all_tracks().into_iter().flat_map(|t| t.items()).find(|i| i.id.to_string() == id).map(|i| json!(i));
    found
        .as_ref()
        .and_then(named)
        .or_else(|| named(&touch.before))
        .or_else(|| named(&touch.after))
        .map_or("an item".into(), |n| format!("“{n}”"))
}

/// The name of the field a path ends in, as a sentence starts it: `Pan`, `Fade in`.
fn field_name(path: &[Seg], kind: &str) -> String {
    let fields: Vec<&str> = path.iter().filter_map(|s| if let Seg::Field(f) = s { Some(f.as_str()) } else { None }).collect();
    let last = fields.last().copied().unwrap_or(kind);
    let words = match last {
        "gain_db" if kind == "track" => "Volume".to_string(),
        "gain_db" => "Gain".to_string(),
        "bypass" => "Bypass".to_string(),
        other => {
            let mut s = other.replace('_', " ");
            if let Some(c) = s.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            s
        }
    };
    // A setting inside a list (an fx, a send) says which.
    if fields.first().is_some_and(|f| *f == "fx") && last != "fx" {
        return format!("{words} of an fx");
    }
    words
}

/// A value as the window says it: a pan as `L40`, a level in dB, a switch as on or off.
fn value_text(path: &[Seg], value: &Value) -> String {
    let last = path.iter().rev().find_map(|s| if let Seg::Field(f) = s { Some(f.as_str()) } else { None }).unwrap_or("");
    match value {
        Value::Null => "none".into(),
        Value::Bool(b) => (if *b { "on" } else { "off" }).into(),
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            match last {
                "pan" if x.abs() < 0.005 => "C".into(),
                "pan" => format!("{}{:.0}", if x < 0.0 { "L" } else { "R" }, x.abs() * 100.0),
                f if f.ends_with("_db") => format!("{x:+.1} dB").replace('-', "−"),
                _ if x.fract() == 0.0 => format!("{x:.0}"),
                _ => format!("{x:.3}").trim_end_matches('0').to_string(),
            }
        }
        Value::String(s) => format!("“{s}”"),
        Value::Array(a) => format!("{} entries", a.len()),
        Value::Object(_) => "a setting".into(),
    }
}
