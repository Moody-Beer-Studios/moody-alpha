//! The history as the History window shows it: every step, the redo side after the undo
//! side, and a way to any of them (the design page's `history`).

use super::{HistoryLine, Session, Step};
use moody_model::{AutoOwner, Op, TrackId};

impl Session {
    /// How many steps the history holds, both sides, and how many of them are done: the
    /// state the project is in comes after that many.
    pub fn history_len(&self) -> (usize, usize) {
        (self.undo.len() + self.redo.len(), self.undo.len())
    }

    fn step_at(&self, n: usize) -> Option<&Step> {
        match n.checked_sub(self.undo.len()) {
            None => self.undo.get(n),
            Some(m) => self.redo.len().checked_sub(m + 1).map(|m| &self.redo[m]),
        }
    }

    /// The `n`th step, counted from the oldest.
    pub fn history_line(&self, n: usize) -> Option<HistoryLine> {
        let step = self.step_at(n)?;
        let mut line = HistoryLine {
            title: step.title.clone(),
            made: step.made,
            tracks: Vec::new(),
            items: 0,
            project: false,
            settings: step.states.iter().map(|(fx, _)| *fx).collect(),
            gone: self.taken_back(step.id),
            outside: step.outside.is_some(),
        };
        let mut items = Vec::new();
        let track = |id: TrackId, line: &mut HistoryLine| {
            if !line.tracks.contains(&id) {
                line.tracks.push(id);
            }
        };
        for op in &step.ops {
            match op {
                Op::SetTrack { id, .. } | Op::RemoveTrack(id) | Op::InsertLane { track: id, .. } => track(*id, &mut line),
                Op::InsertTrack { track: t, .. } => track(t.id, &mut line),
                Op::SetAutomation { owner: AutoOwner::Track(id), .. } => track(*id, &mut line),
                Op::SetAutomation { owner: AutoOwner::Master, .. } | Op::SetProject { .. } => line.project = true,
                Op::SetItem(item) | Op::InsertItem { item, .. } => items.push(item.id),
                Op::RemoveItem(id) => items.push(*id),
                _ => {}
            }
        }
        items.sort();
        items.dedup();
        line.items = items.len();
        for id in items {
            if let Some(placed) = self.project.item(id) {
                track(placed.track.id, &mut line);
            }
        }
        if let Some((fx, _)) = step.states.first() {
            let on = self.project.all_tracks().into_iter().find(|t| t.props.fx.iter().any(|f| f.id == *fx));
            if let Some(t) = on {
                track(t.id, &mut line);
            }
        }
        Some(line)
    }

    /// How many steps come before where the project was last saved, while that step is still
    /// in the history, and when it was saved (0 when not in this session).
    pub fn history_saved(&self) -> Option<(usize, u64)> {
        let n = match self.saved_step? {
            0 => 0,
            id => (0..self.history_len().0).find(|n| self.step_at(*n).is_some_and(|s| s.id == id))? + 1,
        };
        Some((n, self.saved_secs))
    }

    /// When the session began, and whether its oldest steps were kept with the project
    /// from an earlier one.
    pub fn history_began(&self) -> (u64, bool) {
        (self.opened, self.kept)
    }

    /// Goes to the state after the first `n` steps, back or forward: each step between is
    /// undone or redone, so that undo and redo agree with where it went. Going is not a step
    /// itself. Returns whether anything changed.
    pub fn go_to_step(&mut self, n: usize) -> bool {
        self.commit_preview();
        let n = n.min(self.history_len().0);
        let mut moved = false;
        while self.undo.len() > n && self.undo() {
            moved = true;
        }
        while self.undo.len() < n && self.redo() {
            moved = true;
        }
        moved
    }
}
