//! A question with rows to tick, asked in the palette (`#templates`): several of a choice,
//! where the palette's other questions take one. `Space` or a click ticks the lit row,
//! `⌘A` all the rows of the list or none, typing narrows, Enter answers. A row can stand
//! for a list's member (a track), or for an argument of its own set to yes or no (the song).
//! A row with rows deeper under it (a folder) is ticked when every one of them is.

use crate::commands::{Entry, fuzzy};
use crate::field::TextField;
use eframe::egui::Color32;
use serde_json::{Value, json};

/// A row of a list to tick.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tick {
    pub title: String,
    /// Shown dimmed beside the title, and found by typing as well.
    pub note: String,
    /// What the row adds to the list when it is ticked. Empty for a row that only shows
    /// (the set-up, always kept) or that stands for an argument (`arg`).
    pub value: String,
    /// The argument the row's tick sets to yes or no, in place of a member of the list.
    pub arg: Option<&'static str>,
    /// What the first line says of it while it is ticked: "the song".
    pub short: String,
    pub depth: usize,
    pub on: bool,
    /// Ticked, and stays so: it is always there.
    pub fixed: bool,
    /// Drawn with a line above it: another part of the list starts.
    pub apart: bool,
    pub colour: Option<Color32>,
}

impl Tick {
    pub fn member(title: impl Into<String>, value: impl Into<String>, depth: usize) -> Self {
        Tick { title: title.into(), value: value.into(), depth, ..Default::default() }
    }

    pub fn arg(title: impl Into<String>, arg: &'static str, short: &str, on: bool) -> Self {
        Tick { title: title.into(), arg: Some(arg), short: short.into(), on, ..Default::default() }
    }

    pub fn noted(self, note: impl Into<String>) -> Self {
        Tick { note: note.into(), ..self }
    }

    pub fn ticked(self, on: bool) -> Self {
        Tick { on, ..self }
    }
}

/// The question: the rows, what is typed to narrow them, and what Enter runs.
pub(crate) struct Ticks {
    pub entry: Entry,
    pub given: Value,
    /// The argument the ticked members go to, joined by commas ("-" for none).
    pub param: &'static str,
    pub rows: Vec<Tick>,
    pub query: TextField,
    pub question: String,
    /// What the members are called in the first line's count: "tracks".
    pub counted: &'static str,
}

impl Ticks {
    pub fn new(
        entry: Entry,
        given: Value,
        param: &'static str,
        rows: Vec<Tick>,
        question: String,
        counted: &'static str,
    ) -> Self {
        let mut ticks = Ticks { entry, given, param, rows, query: TextField::default(), question, counted };
        for n in (0..ticks.rows.len()).rev() {
            ticks.settle(n);
        }
        ticks
    }

    /// The rows under row `n`: those after it that lie deeper, up to the next that does not.
    fn inside(&self, n: usize) -> std::ops::Range<usize> {
        let depth = self.rows[n].depth;
        let end = (n + 1..self.rows.len()).find(|&m| self.rows[m].depth <= depth).unwrap_or(self.rows.len());
        n + 1..end
    }

    /// Whether row `n` holds rows (a folder).
    pub fn holds(&self, n: usize) -> bool {
        !self.inside(n).is_empty()
    }

    /// A row that holds rows takes its tick from them: none, some or all.
    fn settle(&mut self, n: usize) {
        let inside = self.inside(n);
        if !inside.is_empty() {
            self.rows[n].on = inside.clone().all(|m| self.rows[m].on);
        }
    }

    /// Whether some but not every row under row `n` is ticked: it shows a dash.
    pub fn some(&self, n: usize) -> bool {
        let inside = self.inside(n);
        !self.rows[n].on && inside.clone().any(|m| self.rows[m].on)
    }

    /// The rows shown for what is typed, by their places: those that match by title or
    /// note, and a row above one that does, so a track keeps its folder.
    pub fn shown(&self) -> Vec<usize> {
        let query = self.query.text().trim().to_lowercase();
        if query.is_empty() {
            return (0..self.rows.len()).collect();
        }
        let hit = |t: &Tick| fuzzy(&query, &t.title).is_some() || (!t.note.is_empty() && t.note.to_lowercase().contains(&query));
        (0..self.rows.len()).filter(|&n| hit(&self.rows[n]) || self.inside(n).any(|m| hit(&self.rows[m]))).collect()
    }

    /// Ticks or unticks row `n`: a row that holds rows with all of them.
    pub fn toggle(&mut self, n: usize) {
        if self.rows[n].fixed {
            return;
        }
        let on = !self.rows[n].on;
        for m in std::iter::once(n).chain(self.inside(n)) {
            if !self.rows[m].fixed {
                self.rows[m].on = on;
            }
        }
        // The rows above it that hold it.
        for m in (0..n).rev() {
            if self.inside(m).contains(&n) {
                self.settle(m);
            }
        }
    }

    /// `⌘A`: every member ticked, or none when all were.
    pub fn toggle_all(&mut self) {
        let members: Vec<usize> = (0..self.rows.len()).filter(|&n| self.rows[n].arg.is_none() && !self.rows[n].fixed).collect();
        let on = !members.iter().all(|&n| self.rows[n].on);
        members.into_iter().for_each(|n| self.rows[n].on = on);
    }

    /// The members: the rows that are part of the list, those that hold rows left out.
    fn members(&self) -> impl Iterator<Item = (usize, &Tick)> {
        let rows = self.rows.iter().enumerate();
        rows.filter(|(n, t)| t.arg.is_none() && !t.value.is_empty() && !self.holds(*n))
    }

    /// The first line: the question, and what is ticked.
    pub fn head(&self) -> String {
        let mut said: Vec<String> = self.rows.iter().filter(|t| t.arg.is_some() && t.on).map(|t| t.short.clone()).collect();
        let total = self.members().count();
        if total > 0 {
            let on = self.members().filter(|(_, t)| t.on).count();
            said.push(format!("{on} of {total} {}", self.counted));
        }
        match said.is_empty() {
            true => self.question.clone(),
            false => format!("{} · {}", self.question, said.join(", ")),
        }
    }

    /// What Enter runs with, or why it does not: nothing is ticked.
    pub fn answer(&self) -> Result<Value, String> {
        let mut args = if self.given.is_object() { self.given.clone() } else { json!({}) };
        for t in self.rows.iter().filter(|t| t.arg.is_some()) {
            args[t.arg.unwrap_or_default()] = json!(if t.on { "yes" } else { "no" });
        }
        let ticked: Vec<&str> = self.members().filter(|(_, t)| t.on).map(|(_, t)| t.value.as_str()).collect();
        let folders =
            self.rows.iter().enumerate().filter(|(n, t)| t.arg.is_none() && t.on && !t.value.is_empty() && self.holds(*n));
        let listed: Vec<&str> = folders.map(|(_, t)| t.value.as_str()).chain(ticked.iter().copied()).collect();
        if !self.param.is_empty() {
            args[self.param] = json!(if listed.is_empty() { "-".to_string() } else { listed.join(",") });
        }
        let something = !ticked.is_empty() || self.rows.iter().any(|t| t.on && (t.arg.is_some() || t.fixed));
        match something {
            true => Ok(args),
            false => Err("Tick something first: Space ticks the lit row".into()),
        }
    }
}
