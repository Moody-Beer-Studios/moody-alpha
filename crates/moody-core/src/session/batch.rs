//! Several actions run as one undo step: what a macro is (A-4, D-2). Each runs as it
//! would on its own, gates and all, against the project the steps before it left; then
//! their steps are joined, or all taken back when one fails.

use super::{Change, Session, Step};
use crate::Error;
use crate::actions::Run;
use crate::macros::Planned;

impl Session {
    /// Runs `plan` in order as one undo step called `title`. When a step fails, the steps
    /// before it are taken back, the view is put back as it was, and the error names the
    /// step and says why.
    pub fn run_plan(&mut self, title: &str, plan: &[Planned]) -> Result<(), Error> {
        self.holding_history(|s| s.run_plan_now(title, plan))
    }

    fn run_plan_now(&mut self, title: &str, plan: &[Planned]) -> Result<(), Error> {
        self.commit_preview();
        let view = self.view.clone();
        // Time and notes kept by Copy or Cut go back too when a step fails.
        let (clipboard, note_clip) = (self.clipboard.clone(), self.note_clip.clone());
        let (depth, changes, revision) = (self.undo.len(), self.changes.len(), self.revision);
        // A step that changes the project clears the redo stack; it is put back if none does.
        let redo = std::mem::take(&mut self.redo);
        for planned in plan {
            let edit = self.action(&planned.action).map(|def| (def.title, matches!(def.run, Run::Edit(_))));
            let result = match edit {
                Some((_, false)) => Err(Error::Refused(format!("{} cannot be part of a macro", planned.action))),
                _ => self.run_now(&planned.action, planned.args.clone()),
            };
            if let Err(e) = result {
                for mut step in self.undo.split_off(depth).into_iter().rev() {
                    self.move_comments(step.comments);
                    super::put_back_states(&self.project, &mut step.ops);
                    for op in step.ops {
                        op.apply(&mut self.project).expect("an inverse always applies to the state it was recorded on");
                    }
                }
                self.changes.truncate(changes);
                self.redo = redo;
                self.view = view;
                (self.clipboard, self.note_clip) = (clipboard, note_clip);
                self.revision = revision;
                let name = edit.map_or(planned.action.as_str(), |(title, _)| title);
                return Err(Error::Refused(format!("{title}: step {} ({name}): {e}", planned.step)));
            }
        }
        let steps = self.undo.split_off(depth);
        if steps.is_empty() {
            self.redo = redo;
        } else {
            // Taken back last step first, and a conversation goes back to where the first
            // step that moved it found it.
            let mut comments: Vec<(moody_model::ConversationId, moody_model::Target)> = Vec::new();
            for (id, on) in steps.iter().rev().flat_map(|step| step.comments.iter().cloned()) {
                comments.retain(|(c, _)| *c != id);
                comments.push((id, on));
            }
            let ops = steps.into_iter().rev().flat_map(|step| step.ops).collect();
            let made = super::now_secs();
            self.undo.push(Step {
                title: title.into(),
                ops,
                selection: view.selection,
                comments,
                outside: None,
                states: Vec::new(),
                made,
                id: super::step_id(),
                alone_of: Vec::new(),
            });
            let forwards = self.changes.split_off(changes).into_iter().flat_map(|change| change.ops).collect();
            self.changes.push(Change { title: title.into(), ops: forwards });
        }
        Ok(())
    }
}
