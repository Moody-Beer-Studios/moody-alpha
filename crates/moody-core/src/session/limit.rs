//! The history's limit in memory: past it, the oldest steps are let go (the design page's
//! `history`, "Keep the newest steps up to a limit").

use super::{Session, Step};

/// How much the undo and redo steps may take in memory before the oldest go.
pub const HISTORY_BYTES: usize = 50 << 20;

impl Session {
    /// Sets how many bytes the history may take in memory, for tests.
    pub fn set_history_limit(&mut self, bytes: usize) {
        self.history_limit = bytes;
        self.fit_history();
    }

    /// Runs `f` with the oldest steps kept where they are, then fits the history.
    pub(super) fn holding_history<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let held = std::mem::replace(&mut self.fit_held, true);
        let out = f(self);
        self.fit_held = held;
        self.fit_history();
        out
    }

    /// How many of the oldest steps were let go this session to stay under the limit.
    pub fn history_let_go(&self) -> usize {
        self.let_go
    }

    /// About how many bytes the undo and redo steps take, their edits written as JSON and
    /// the plug-ins' states they refer to: what keeping the history costs.
    pub fn history_bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(step_bytes).sum::<usize>() + self.states.bytes()
    }

    /// Lets the oldest undo steps go while the history is over its limit, keeping the
    /// newest. Each step is measured once, by its id: a step crossed keeps its id, and its
    /// way back costs about what its way there did.
    pub(super) fn fit_history(&mut self) {
        // A drag's step, a macro's or a step taken back alone is still being made: the steps
        // it counts on must stay where they are until it is.
        if self.holding || self.fit_held || self.preview.is_some() {
            return;
        }
        let mut sizes = std::mem::take(&mut self.step_bytes);
        let mut total = self.states.bytes();
        for step in self.undo.iter().chain(&self.redo) {
            total += *sizes.entry(step.id).or_insert_with(|| step_bytes(step));
        }
        let mut gone = 0;
        // The newest step stays, however big: undo must take back what was just done.
        while total > self.history_limit && self.undo.len() - gone > 1 {
            let step = &self.undo[gone];
            total -= sizes.get(&step.id).copied().unwrap_or(0);
            gone += 1;
        }
        if gone > 0 {
            for step in self.undo.drain(..gone) {
                // The project as saved was after a step let go: now it is the start.
                if self.saved_step == Some(step.id) {
                    self.saved_step = Some(0);
                } else if self.saved_step == Some(0) {
                    self.saved_step = None;
                }
            }
            self.let_go += gone;
            self.forget_unused_states();
        }
        let live: std::collections::HashSet<u64> = self.undo.iter().chain(&self.redo).map(|s| s.id).collect();
        sizes.retain(|id, _| live.contains(id));
        self.step_bytes = sizes;
    }
}

fn step_bytes(step: &Step) -> usize {
    serde_json::to_vec(&step.ops).map_or(0, |b| b.len()) + step.states.len() * 64 + step.title.len()
}
