//! Arrangements as the window offers them (O-3, O-4; DESIGN §15): a palette line and a
//! Song menu line per arrangement to play it, the arrangements and sections to choose from
//! where an action asks for one, and the route the engine is given. The arrangements and
//! the actions on them are moody-core's (`arrangements.rs`).

use crate::app::App;
use crate::commands::Entry;
use crate::palette::Choice;
use crate::plugins::keep;
use moody_model::{Arrangement, ArrangementId, Leg};
use serde_json::{Value, json};

/// Next and previous entry of the arrangement that plays, by hand.
pub(crate) const NEXT: &str = "arrangement.next_entry";
pub(crate) const PREVIOUS: &str = "arrangement.previous_entry";

/// A step to another entry, by hand: the arrangement, the played section it goes to, and
/// the stretches the engine plays meanwhile (the one being played cut at the bar line,
/// then the rest from there).
pub(crate) struct Stepped {
    pub arrangement: ArrangementId,
    pub to: usize,
    pub legs: Vec<Leg>,
}

/// The id of the palette line that plays an arrangement: this, then the arrangement's id.
pub(crate) const ARRANGEMENT_LINE: &str = "arrangement:";

/// Minutes and seconds, as a length is said beside a name.
fn length(secs: f64) -> String {
    let secs = secs.round().max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl App {
    /// The arrangement chosen to play, while it is there.
    pub(crate) fn arrangement(&self) -> Option<&Arrangement> {
        let chosen = self.session.view().arrangement?;
        self.session.project().props.arrangements.iter().find(|a| a.id == chosen)
    }

    /// What the Arrangement window shows: the arrangement that plays, unless another (or
    /// the timeline) was chosen to be shown.
    pub(crate) fn arrangement_on_show(&self) -> Option<moody_model::ArrangementId> {
        let view = self.session.view();
        let shown = view.arrangement_shown.unwrap_or(view.arrangement)?;
        self.session.project().props.arrangements.iter().any(|a| a.id == shown).then_some(shown)
    }

    /// The arrangement the window shows, while it is there.
    pub(crate) fn shown_arrangement(&self) -> Option<&Arrangement> {
        let shown = self.arrangement_on_show()?;
        self.session.project().props.arrangements.iter().find(|a| a.id == shown)
    }

    /// The arrangement shown, as the entry actions name it.
    pub(crate) fn shown_arg(&self) -> String {
        self.arrangement_on_show().map_or(String::new(), |id| id.to_string())
    }

    /// The stretches the arrangement chosen plays; none without one, or with nothing in it.
    pub(crate) fn legs(&self) -> Vec<Leg> {
        let Some(a) = self.arrangement() else { return self.queued.clone().unwrap_or_default() };
        match &self.stepped {
            Some(stepped) if stepped.arrangement == a.id => stepped.legs.clone(),
            _ => a.legs(&self.session.project().props.sections),
        }
    }

    /// Next or previous entry (`by` 1 or -1), each time an entry is repeated counting once.
    /// While it plays, the step is made at the next bar line (at the section's end, when
    /// that comes first) with the engine's short fade of a jump; stopped, the playhead goes
    /// to that entry's section.
    pub(crate) fn step_entry(&mut self, by: i64) {
        let Some(a) = self.arrangement() else {
            return self.message = "no arrangement plays: choose one to step through".into();
        };
        let sections = &self.session.project().props.sections;
        let played: Vec<(f64, f64)> = a.played(sections).iter().map(|s| (s.start, s.end())).collect();
        let Some(last) = played.len().checked_sub(1) else { return };
        let cursor = self.cursor();
        let now = match self.playing {
            true => self.entry_now,
            false => played.iter().position(|(start, end)| cursor >= start - 1e-9 && cursor < *end),
        };
        let to = match now {
            Some(n) => (n as i64 + by).clamp(0, last as i64) as usize,
            None if by > 0 => 0,
            None => last,
        };
        if now == Some(to) {
            return self.message = format!("“{}” has no entry {} this one", a.name, if by > 0 { "after" } else { "before" });
        }
        match (self.playing, now) {
            (true, Some(now)) => self.queue_entry(now, to),
            (true, None) => {}
            (false, _) => self.act("cursor.set", json!({ "seconds": played[to].0 })),
        }
    }

    /// While the arrangement plays in its played section `now`: goes on to its played
    /// section `to` at the next bar line, or at `now`'s end when that comes first.
    pub(crate) fn queue_entry(&mut self, now: usize, to: usize) {
        let Some(a) = self.arrangement() else { return };
        let id = a.id;
        let sections = &self.session.project().props.sections;
        let played: Vec<(f64, f64)> = a.played(sections).iter().map(|s| (s.start, s.end())).collect();
        let (Some(&(start, end)), true) = (played.get(now), to < played.len()) else { return };
        let tempo = self.tempo();
        let bar = tempo.bar_at(tempo.beat_at(self.cursor() + 1e-6)).0;
        let line = tempo.secs_at(tempo.beat_of_bar(bar + 1));
        // The stretch being played ends at the line; from there on, the entries from `to`.
        let mut legs = vec![Leg { start, end: line.min(end), entry: now }];
        let mut rest: Vec<Leg> = Vec::new();
        for (entry, (start, end)) in played.iter().enumerate().skip(to) {
            match rest.last_mut() {
                Some(l) if (l.end - start).abs() <= 1e-6 => l.end = *end,
                _ => rest.push(Leg { start: *start, end: *end, entry }),
            }
        }
        legs.extend(rest);
        self.stepped = Some(Stepped { arrangement: id, to, legs });
        self.sync_route();
        self.engine.set_leg(0);
    }

    /// `section.queue`: to the `n`-th section or marker from the start of the song once the
    /// section the playhead is in has played to its end (REAPER's smooth seek), or at the
    /// next bar line outside one; stopped, at once. With an arrangement playing, its own
    /// entries are stepped through instead.
    pub(crate) fn queue_section(&mut self, args: &Value) {
        let n = args.get("n").and_then(Value::as_f64).unwrap_or(0.0);
        let sections = self.session.project().props.sections.clone();
        let mut order: Vec<&moody_model::Section> = sections.iter().collect();
        order.sort_by(|a, b| a.start.total_cmp(&b.start));
        let Some(to) = order.get((n as usize).wrapping_sub(1)).filter(|_| n >= 1.0 && n.fract() == 0.0) else {
            return self.message = format!("there is no section {n} ({} in the song)", order.len());
        };
        if !self.playing {
            return self.act("cursor.set", json!({ "seconds": to.start }));
        }
        if self.arrangement().is_some() {
            return self.message = "an arrangement plays: step through its entries instead".into();
        }
        let cursor = self.cursor();
        // The innermost section the playhead is in ends the stretch; else the bar does.
        let inside = order.iter().filter(|s| !s.is_marker() && s.start <= cursor + 1e-9 && cursor < s.end());
        let at = match inside.min_by(|a, b| a.len.total_cmp(&b.len)) {
            Some(s) => s.end(),
            None => {
                let tempo = self.tempo();
                let bar = tempo.bar_at(tempo.beat_at(cursor + 1e-6)).0;
                tempo.secs_at(tempo.beat_of_bar(bar + 1))
            }
        };
        // From there it plays on as the timeline lies, to past the end of the song.
        let song = order.iter().map(|s| s.end()).fold(self.session.project().end(), f64::max);
        let legs = vec![
            Leg { start: cursor.min(at), end: at, entry: 0 },
            Leg { start: to.start, end: song.max(to.start) + 3600.0, entry: 1 },
        ];
        self.queued = Some(legs);
        self.sync_route();
        self.engine.set_leg(0);
        self.message = format!("“{}” after this one", to.name);
    }

    /// The entry a step waits to play, for tests.
    pub fn entry_waiting_now(&self) -> Option<usize> {
        self.entry_waiting()
    }

    /// The entry a step waits to play, counted among the arrangement's entries (not their
    /// repeats), until it plays.
    pub(crate) fn entry_waiting(&self) -> Option<usize> {
        let stepped = self.stepped.as_ref().filter(|s| self.playing && self.entry_now != Some(s.to))?;
        let a = self.arrangement().filter(|a| a.id == stepped.arrangement)?;
        a.entry_of(&self.session.project().props.sections, stepped.to)
    }

    /// Where playback starts from `cursor` with an arrangement chosen: there, when a
    /// stretch of it holds the place, else at the start of the first.
    pub(crate) fn arrangement_start(&self, cursor: f64) -> Option<f64> {
        let legs = self.legs();
        let first = legs.first()?.start;
        let held = legs.iter().any(|l| cursor >= l.start - 1e-9 && cursor < l.end - 1e-9);
        Some(if held { cursor } else { first })
    }

    /// A line per arrangement of the project, in their order: "Play arrangement “Live”".
    pub(crate) fn arrangement_entries(&self) -> Vec<Entry> {
        let project = self.session.project();
        let list = project.props.arrangements.iter();
        list.map(|a| Entry {
            id: keep(format!("{ARRANGEMENT_LINE}{}", a.id)),
            title: keep(format!("Play arrangement “{}”", a.name)),
            also: "song structure, setlist, order of sections, switch arrangement",
            params: &[],
            enabled: true,
            via: None,
        })
        .collect()
    }

    /// Runs a line of `arrangement_entries`; false when `id` is not one.
    pub(crate) fn choose_arrangement_line(&mut self, id: &str) -> bool {
        let Some(arrangement) = id.strip_prefix(ARRANGEMENT_LINE) else { return false };
        self.act("arrangement.choose", json!({ "arrangement": arrangement }));
        true
    }

    /// What the palette offers for the arrangement an action names, and for the section
    /// that becomes an entry.
    pub(crate) fn arrangement_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        let project = self.session.project();
        let sections = &project.props.sections;
        match (id.starts_with("arrangement."), param) {
            (true, "arrangement") => {
                let line = |a: &Arrangement| {
                    let played = a.played(sections).len();
                    let note = format!("{played} section{} · {}", if played == 1 { "" } else { "s" }, length(a.secs(sections)));
                    Choice::new(a.name.clone(), a.id.to_string()).noted(&note)
                };
                Some(project.props.arrangements.iter().map(line).collect())
            }
            (true, "section") => {
                let regions = sections.iter().filter(|s| !s.is_marker());
                Some(regions.map(|s| Choice::new(s.name.clone(), s.id.to_string()).noted(&length(s.len))).collect())
            }
            _ => None,
        }
    }

    /// What the bar at the top says of the arrangement that plays: its name, and while it
    /// plays which of its sections it is in, as "Live · 2 of 5".
    pub(crate) fn arrangement_status(&self) -> Option<String> {
        // Round a loop, and while a take is made, the timeline plays as it lies.
        let a = self.arrangement().filter(|_| !self.loop_on() && !self.recording())?;
        let count = a.played(&self.session.project().props.sections).len();
        Some(match self.entry_now.filter(|n| self.playing && *n < count) {
            Some(n) => format!("{} · {} of {count}", a.name, n + 1),
            None => a.name.clone(),
        })
    }

    /// The places of a section among the entries of the arrangement chosen, counted from
    /// 1, as its block in the Sections lane says them ("2·4", and "2×3" for an entry that
    /// plays three times); none while the timeline plays as it lies, and empty for a
    /// section the arrangement leaves out.
    pub(crate) fn entry_places(&self, section: moody_model::SectionId) -> Option<String> {
        let a = self.arrangement()?;
        let place = |(n, e): (usize, &moody_model::Entry)| match e.times {
            1 => (n + 1).to_string(),
            times => format!("{}×{times}", n + 1),
        };
        let places: Vec<String> = a.entries.iter().enumerate().filter(|(_, e)| e.section == section).map(place).collect();
        Some(places.join("·"))
    }
}
