//! The plug-ins' settings as steps of the history (a change made in a plug-in's window,
//! `record_settings`), and the history as JSON, to be kept with the project
//! (`crate::history`).

use super::{Session, Step, now_secs, plugin_states};
use crate::states::{PieceId, StateRef};
use moody_model::{FxId, Op};
use serde_json::{Value, json};

impl Session {
    /// Records a change made in a plug-in's own window as a step of the history, titled
    /// `title`: the slot `fx` had `before` and now has `after`, which is written into the
    /// document. Undo gives the slot `before` again, and hands it out for the running plug-in
    /// to load (`take_loads`). Nothing is recorded when the two are the same; the state
    /// is still written. Returns whether a step was made.
    pub fn record_settings(&mut self, fx: FxId, title: &str, before: Option<String>, after: Option<String>) -> bool {
        self.commit_preview();
        let known = plugin_states(&self.project).contains_key(&fx);
        self.write_state(title, fx, after.clone());
        if !known || before == after {
            return false;
        }
        let before = before.map(|state| self.states.put(&state));
        self.undo.push(Step {
            title: title.into(),
            ops: Vec::new(),
            selection: self.view.selection.clone(),
            comments: Vec::new(),
            outside: None,
            states: vec![(fx, before)],
            made: now_secs(),
            id: super::step_id(),
            alone_of: Vec::new(),
        });
        self.redo.clear();
        self.fit_history();
        true
    }

    /// The settings crossing steps gave plug-in slots since last asked, for the running
    /// plug-ins to load: the last for each slot.
    pub fn take_loads(&mut self) -> Vec<(FxId, Option<String>)> {
        let mut loads: Vec<(FxId, Option<String>)> = Vec::new();
        for (fx, state) in std::mem::take(&mut self.loads) {
            loads.retain(|(id, _)| *id != fx);
            loads.push((fx, state));
        }
        loads
    }

    /// Gives the slot `fx` the settings `to` refers to, and returns what refers to those it
    /// had. A state whose pieces are not kept leaves the slot as it is.
    pub(super) fn cross_settings(&mut self, title: &str, fx: FxId, to: Option<StateRef>) -> Option<StateRef> {
        let now = plugin_states(&self.project).get(&fx).cloned().flatten();
        let state = match &to {
            Some(to) => self.states.get(to),
            None => None,
        };
        if to.is_none() || state.is_some() {
            self.write_state(title, fx, state.clone());
            self.loads.push((fx, state));
        }
        now.map(|now| self.states.put(&now))
    }

    /// How many bytes the plug-ins' states the history refers to take.
    pub fn history_state_bytes(&self) -> usize {
        self.states.bytes()
    }

    /// Forgets the states no step refers to any more.
    pub(super) fn forget_unused_states(&mut self) {
        let live = self.undo.iter().chain(&self.redo).flat_map(|s| s.states.iter().filter_map(|(_, r)| r.as_ref()));
        let live: Vec<StateRef> = live.cloned().collect();
        self.states.keep_only(&live);
    }

    /// The history as JSON: the newest `limit` steps undo can take back, every step redo can
    /// bring back, and the plug-ins' states they refer to. Steps outside the document (a
    /// drum map's file) are left out: what they stand for is the window's.
    pub fn history_json(&mut self, limit: usize) -> Value {
        self.commit_preview();
        let skip = self.undo.len().saturating_sub(limit);
        self.undo.drain(..skip);
        if skip > 0 && self.saved_step == Some(0) {
            self.saved_step = None;
        }
        self.forget_unused_states();
        let steps = |steps: &[Step]| -> Vec<Value> { steps.iter().filter(|s| s.outside.is_none()).map(step_json).collect() };
        let pieces: serde_json::Map<String, Value> = self.states.pieces().map(|(id, p)| (id.text(), Value::from(p))).collect();
        json!({ "undo": steps(&self.undo), "redo": steps(&self.redo), "pieces": pieces })
    }

    /// Puts back a history `history_json` wrote, for the document as it was then. Refused,
    /// and the history left empty, when a step does not apply to the document as it is.
    pub fn restore_history(&mut self, history: &Value) -> Result<usize, String> {
        let mut states = crate::states::States::default();
        for (id, piece) in history["pieces"].as_object().ok_or("no pieces")? {
            let id = PieceId::parse(id).ok_or("a piece's id is not one")?;
            if !states.insert(id, piece.as_str().ok_or("a piece is not text")?) {
                return Err("a piece is not what its id says".into());
            }
        }
        let read = |list: &Value| -> Result<Vec<Step>, String> {
            list.as_array().ok_or("no list of steps")?.iter().map(step_of).collect()
        };
        let (undo, redo) = (read(&history["undo"])?, read(&history["redo"])?);
        // Each step must apply to the document it would be crossed on, so that undo never
        // meets a step it cannot take: undo from here down, and redo from here up.
        for (steps, name) in [(&undo, "undo"), (&redo, "redo")] {
            let mut project = self.project.clone();
            for step in steps.iter().rev() {
                let mut ops = step.ops.clone();
                super::put_back_states(&project, &mut ops);
                for op in ops {
                    op.apply(&mut project).map_err(|e| format!("a step to {name} does not fit the document: {e}"))?;
                }
            }
        }
        let n = undo.len() + redo.len();
        (self.undo, self.redo, self.states) = (undo, redo, states);
        // The document as it is opened is the one these steps lead to.
        self.saved_step = Some(self.undo.last().map_or(0, |s| s.id));
        self.kept = n > 0;
        self.fit_history();
        Ok(n)
    }
}

fn step_json(step: &Step) -> Value {
    let selection = &step.selection;
    let states: Vec<Value> = step
        .states
        .iter()
        .map(|(fx, state)| json!([fx, state.as_ref().map(|s| s.0.iter().map(|p| p.text()).collect::<Vec<_>>())]))
        .collect();
    json!({
        "title": step.title,
        "made": step.made,
        "ops": step.ops,
        "selection": {
            "items": selection.items,
            "tracks": selection.tracks,
            "notes": selection.notes,
            "controls": selection.controls,
        },
        "comments": step.comments,
        "states": states,
    })
}

fn step_of(v: &Value) -> Result<Step, String> {
    let field = |name: &str| v.get(name).cloned().unwrap_or(Value::Null);
    let parse = |name: &str| field(name);
    let ops: Vec<Op> = serde_json::from_value(parse("ops")).map_err(|e| format!("a step's edits: {e}"))?;
    let s = &v["selection"];
    let sel = |name: &str| s.get(name).cloned().unwrap_or(json!([]));
    let selection = super::Selection {
        items: serde_json::from_value(sel("items")).map_err(|e| e.to_string())?,
        tracks: serde_json::from_value(sel("tracks")).map_err(|e| e.to_string())?,
        notes: serde_json::from_value(sel("notes")).map_err(|e| e.to_string())?,
        controls: serde_json::from_value(sel("controls")).map_err(|e| e.to_string())?,
    };
    let comments = match field("comments") {
        Value::Null => Vec::new(),
        c => serde_json::from_value(c).map_err(|e| format!("a step's conversations: {e}"))?,
    };
    let mut states = Vec::new();
    for entry in field("states").as_array().into_iter().flatten() {
        let fx: FxId = serde_json::from_value(entry[0].clone()).map_err(|e| e.to_string())?;
        let state = match &entry[1] {
            Value::Null => None,
            Value::Array(ids) => {
                let ids: Option<Vec<PieceId>> = ids.iter().map(|id| id.as_str().and_then(PieceId::parse)).collect();
                Some(StateRef(ids.ok_or("a state's piece is not an id")?))
            }
            _ => return Err("a state is not a list of pieces".into()),
        };
        states.push((fx, state));
    }
    Ok(Step {
        title: v["title"].as_str().ok_or("a step without a title")?.into(),
        ops,
        selection,
        comments,
        outside: None,
        states,
        made: v["made"].as_u64().unwrap_or(0),
        id: super::step_id(),
        alone_of: Vec::new(),
    })
}
