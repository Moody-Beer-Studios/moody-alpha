//! Macros (A-4): a named, ordered list of actions with their arguments, run as one undo
//! step. A step may call another macro by its id. The frontend reads them from a text
//! file; here they are checked against the registry, expanded and run.

use crate::Error;
use crate::actions::Run;
use crate::args::Args;
use crate::session::Session;
use serde_json::Value;

/// What every macro's id begins with: `macro.short_fades`.
pub const MACRO_PREFIX: &str = "macro.";

#[derive(Clone, Debug, PartialEq)]
pub struct Macro {
    /// `macro.` and its name, as in key bindings and in other macros' steps.
    pub id: String,
    /// Shown in the palette and as the undo step's name.
    pub title: String,
    pub steps: Vec<MacroStep>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MacroStep {
    /// An action's id, or another macro's.
    pub action: String,
    /// A JSON object, or null for none.
    pub args: Value,
}

/// One action of an expanded macro, ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub action: String,
    pub args: Value,
    /// Which step it is, for messages: "2", or "3.1" for the first step of the macro that
    /// step 3 calls.
    pub step: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Macros(Vec<Macro>);

impl Macros {
    pub fn new(macros: Vec<Macro>) -> Self {
        Self(macros)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Macro> {
        self.0.iter()
    }

    pub fn get(&self, id: &str) -> Option<&Macro> {
        self.0.iter().find(|m| m.id == id)
    }

    /// Keeps the macros `keep` says yes to.
    pub fn retain(&mut self, keep: impl FnMut(&Macro) -> bool) {
        self.0.retain(keep);
    }

    /// The actions `id` comes to, with the macros it calls expanded in place. Fails when a
    /// step names no action, gives arguments the action does not take, works on the
    /// history rather than the document (undo, redo), or when macros call each other in a
    /// circle. Whether the actions have something to work on is only known when they run.
    pub fn expand(&self, session: &Session, id: &str) -> Result<Vec<Planned>, Error> {
        let mut out = Vec::new();
        self.walk(session, id, "", &mut vec![id.to_string()], &mut out)?;
        Ok(out)
    }

    fn walk(
        &self,
        session: &Session,
        id: &str,
        at: &str,
        calling: &mut Vec<String>,
        out: &mut Vec<Planned>,
    ) -> Result<(), Error> {
        let m = self.get(id).ok_or_else(|| Error::UnknownAction(id.into()))?;
        for (n, step) in m.steps.iter().enumerate() {
            let here = format!("{at}{}", n + 1);
            let fail = |why: String| Error::Refused(format!("step {here}: {why}"));
            if step.action.starts_with(MACRO_PREFIX) {
                if calling.contains(&step.action) {
                    calling.push(step.action.clone());
                    return Err(fail(format!("macros call each other in a circle: {}", calling.join(" → "))));
                }
                if !step.args.is_null() && step.args.as_object().is_none_or(|args| !args.is_empty()) {
                    return Err(fail(format!("{} is a macro and takes no arguments", step.action)));
                }
                if self.get(&step.action).is_none() {
                    return Err(fail(format!("there is no macro \"{}\"", step.action)));
                }
                calling.push(step.action.clone());
                self.walk(session, &step.action, &format!("{here}."), calling, out)?;
                calling.pop();
                continue;
            }
            let def = session.action(&step.action).ok_or_else(|| fail(Error::UnknownAction(step.action.clone()).to_string()))?;
            if matches!(def.run, Run::Direct(_)) {
                return Err(fail(format!("{} works on the history, not the project, and cannot be part of a macro", def.id)));
            }
            Args::parse(def.params, &step.args).map_err(|why| fail(format!("{}: {why}", def.id)))?;
            out.push(Planned { action: step.action.clone(), args: step.args.clone(), step: here });
        }
        Ok(())
    }

    /// Whether `id` can be run now, as far as can be told without running it: it expands,
    /// and its first action has something to work on. What the later steps need is only
    /// there once the earlier ones have run.
    pub fn enabled(&self, session: &Session, id: &str) -> bool {
        self.expand(session, id).is_ok_and(|plan| plan.first().is_some_and(|first| session.enabled(&first.action)))
    }
}

impl Session {
    /// Runs the macro `id` of `macros` as one undo step named after it; if a step fails,
    /// nothing is changed and the error says which step and why.
    pub fn run_macro(&mut self, macros: &Macros, id: &str) -> Result<(), Error> {
        let title = macros.get(id).ok_or_else(|| Error::UnknownAction(id.into()))?.title.clone();
        let plan = macros.expand(self, id).map_err(|e| Error::Refused(format!("{title}: {e}")))?;
        self.run_plan(&title, &plan)
    }
}
