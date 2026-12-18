//! The History window (the design page's `history`, a task's window of its own): every step
//! of the undo history, oldest at the top, the redo side dim after the state the project is
//! in, and where it was saved. A click on a line goes to the state after that step, undoing
//! or redoing the steps between (`edit.go_to_step`), so the window and ⌘Z agree. *Alone*
//! at a done line's end takes back that step only, as a new step (`edit.undo_alone`); when a
//! later step changed the same thing, a line under it asks to take them back together.

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::panels as places;
use crate::panel::Lower;
use eframe::egui::{self, Align2, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use moody_core::HistoryLine;
use moody_model::TrackId;
use serde_json::json;

/// The key and the palette's command that show and hide the window.
pub(crate) const TOGGLE: &str = "view.toggle_history";
const ROW_H: f32 = 22.0;
/// A line that marks a state rather than a step: the start, and where it was saved.
const MARK_H: f32 = 18.0;
const FOOT_H: f32 = 26.0;
const TIME_W: f32 = 36.0;
/// The line under a step that cannot go alone, asking to take the later ones too.
const ASK_H: f32 = 30.0;
const ALONE_W: f32 = 48.0;
/// The most changes a line's tip lists.
const TIP_LINES: usize = 6;

#[derive(Default)]
pub(crate) struct HistoryWindow {
    /// How far the list is scrolled, points.
    scroll: f32,
    /// The state the list was last scrolled to show, so that it follows a new step or an
    /// undo but stays where it was scrolled otherwise.
    shown: Option<(usize, usize)>,
    /// The size of the history as the foot says it, and the revision it was measured at.
    bytes: Option<(u64, usize)>,
    /// A step that cannot go alone, from 0 at the oldest, the later steps that would come
    /// with it, and the history's length when it was asked: a new step or an undo drops it.
    ask: Option<(usize, Vec<usize>, (usize, usize))>,
    /// The tip of the line under the pointer, for the revision and the step it was worked
    /// out for: what a step changed takes walking the history back.
    tip: Option<(u64, usize, String)>,
    /// Where the pointer was, for the line it is over.
    hover: Option<Pos2>,
    /// The tracks the line under the pointer touched, whose headers are lit.
    pub(crate) lit: Vec<TrackId>,
}

/// What a row of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryRow {
    /// The start: the project as it was opened, or as old as the history kept with it.
    Start,
    /// A step, counted from 1 at the oldest: a click goes to the state after it.
    Step(usize),
    /// Where the project was saved, after this many steps.
    Saved(usize),
    /// Under a step that cannot go alone: what changed it again, *Undo both* and *Cancel*.
    Ask(usize),
}

impl HistoryRow {
    /// How many steps are done in the state the row stands for.
    pub fn state(self) -> usize {
        match self {
            HistoryRow::Start => 0,
            HistoryRow::Step(n) | HistoryRow::Saved(n) | HistoryRow::Ask(n) => n,
        }
    }
}

/// Where the window's parts are, for drawing, the pointer, and tests.
#[derive(Clone, Debug)]
pub struct HistoryLayout {
    pub zone: Rect,
    pub list: Rect,
    /// The rows in sight, top to bottom.
    pub rows: Vec<(HistoryRow, Rect)>,
    pub foot: Rect,
    /// *Alone* at the end of the line under the pointer, and the step it is on.
    pub alone: Option<(usize, Rect)>,
    /// The asking line's two buttons.
    pub both: Option<Rect>,
    pub cancel: Option<Rect>,
}

impl HistoryLayout {
    pub fn row(&self, row: HistoryRow) -> Option<Rect> {
        self.rows.iter().find(|(r, _)| *r == row).map(|(_, rect)| *rect)
    }
}

/// `secs` since 1970 as the local hour and minute.
fn clock(secs: u64) -> String {
    let (_, _, _, hour, minute, _) = moody_core::local_time(secs as i64);
    format!("{hour:02}:{minute:02}")
}

/// `secs` since 1970 as the local day and month: 28 Nov.
fn day(secs: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, month, day, _, _, _) = moody_core::local_time(secs as i64);
    format!("{day} {}", MONTHS[(month as usize).saturating_sub(1).min(11)])
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

impl App {
    /// Whether the History window is shown.
    pub fn history_shown(&self) -> bool {
        self.panel_shown(Lower::History)
    }

    /// The tracks whose headers the History window's line under the pointer lights.
    pub fn history_lit(&self) -> &[TrackId] {
        &self.history.lit
    }

    /// Where the History window's parts are, while it is shown.
    pub fn history_layout(&self) -> Option<HistoryLayout> {
        self.shown_zone(Lower::History).map(|zone| self.history_layout_in(zone))
    }

    /// The rows of the list, top to bottom, with each one's height.
    fn history_rows(&self) -> Vec<(HistoryRow, f32)> {
        let (total, _) = self.session.history_len();
        let saved = self.session.history_saved().map(|(n, _)| n).filter(|n| *n > 0);
        let asked = self.history.ask.as_ref().map(|(n, _, _)| n + 1);
        let mut rows = vec![(HistoryRow::Start, MARK_H)];
        for n in 1..=total {
            rows.push((HistoryRow::Step(n), ROW_H));
            if asked == Some(n) {
                rows.push((HistoryRow::Ask(n), ASK_H));
            }
            if saved == Some(n) {
                rows.push((HistoryRow::Saved(n), MARK_H));
            }
        }
        rows
    }

    fn history_layout_in(&self, zone: Rect) -> HistoryLayout {
        let inner = Rect::from_min_max(zone.min + vec2(6.0, 6.0), zone.max - vec2(6.0, FOOT_H));
        let foot = Rect::from_min_max(pos2(zone.left(), zone.bottom() - FOOT_H), zone.max);
        let mut y = inner.top() - self.history.scroll;
        let mut rows = Vec::new();
        for (row, h) in self.history_rows() {
            let rect = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), h));
            if rect.bottom() > inner.top() && rect.top() < inner.bottom() {
                rows.push((row, rect));
            }
            y += h;
        }
        let button = |rect: Rect, right: f32, w: f32| {
            Rect::from_center_size(pos2(right - w / 2.0, rect.center().y), vec2(w, crate::panel::BUTTON_H))
        };
        let (_, done) = self.session.history_len();
        let hover = self.history.hover.filter(|p| inner.contains(*p));
        let alone = rows.iter().find_map(|(row, rect)| match row {
            HistoryRow::Step(n) if *n <= done && hover.is_some_and(|p| rect.contains(p)) => {
                let line = self.session.history_line(n - 1)?;
                (line.gone.is_none() && !line.outside).then(|| (*n, button(*rect, rect.right() - 4.0, ALONE_W)))
            }
            _ => None,
        });
        let ask = rows.iter().find(|(row, _)| matches!(row, HistoryRow::Ask(_))).map(|(_, r)| *r);
        let cancel = ask.map(|r| button(r, r.right() - 6.0, 56.0));
        let both = ask.zip(cancel).map(|(r, c)| button(r, c.left() - 4.0, 76.0));
        HistoryLayout { zone, list: inner, rows, foot, alone, both, cancel }
    }

    /// The zone of the History window: takes the pointer, then draws.
    pub(crate) fn history_panel(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        let pointer = self.pointer_in(self.part_of(Lower::History), zone);
        let events = self.turned(&pointer);
        self.history.hover = pointer.hover;
        // A question left from before a new step or an undo no longer holds.
        if self.history.ask.as_ref().is_some_and(|(_, _, at)| *at != self.session.history_len()) {
            self.history.ask = None;
        }
        let layout = self.history_layout_in(zone);
        let on = |r: Option<Rect>, p: Pos2| r.is_some_and(|r| r.contains(p));
        if let Some(p) = pointer.press() {
            match layout.rows.iter().find(|(_, r)| r.intersect(layout.list).contains(p)) {
                _ if on(layout.alone.map(|(_, r)| r), p) => {
                    self.did(places::HISTORY_ALONE, Kind::Click);
                    if let Some((n, _)) = layout.alone {
                        self.history_alone(n);
                    }
                }
                _ if on(layout.both, p) => {
                    self.did(places::HISTORY_BOTH, Kind::Click);
                    if let Some((n, _, _)) = self.history.ask.take() {
                        self.history_take_back(n, true);
                    }
                }
                _ if on(layout.cancel, p) => {
                    self.did(places::HISTORY_CANCEL, Kind::Click);
                    self.history.ask = None;
                }
                Some((HistoryRow::Ask(_), _)) => self.press_on(places::HISTORY_REST),
                Some((row, _)) => {
                    let place = if matches!(row, HistoryRow::Step(_)) { places::HISTORY_STEP } else { places::HISTORY_MARK };
                    self.did(place, Kind::Click);
                    self.history_go(*row);
                }
                None => self.press_on(places::HISTORY_REST),
            }
        }
        let d = crate::scroll::wheel(&events).y;
        if d != 0.0 && pointer.over.is_some_and(|p| layout.list.contains(p)) {
            self.did(places::HISTORY_LIST, Kind::Wheel);
            self.history.scroll -= d;
        }
        // Scrolled to the present when it moved, as it does after a new step or an undo.
        let rows = self.history_rows();
        let (total, done) = self.session.history_len();
        if self.history.shown != Some((total, done)) {
            self.history.shown = Some((total, done));
            let top: f32 = rows.iter().take_while(|(row, _)| *row != HistoryRow::Step(done)).map(|(_, h)| h).sum();
            let top = if done == 0 { 0.0 } else { top };
            let s = &mut self.history.scroll;
            if top < *s {
                *s = top;
            } else if top + ROW_H > *s + layout.list.height() {
                *s = top + ROW_H - layout.list.height();
            }
        }
        let height: f32 = rows.iter().map(|(_, h)| h).sum();
        self.history.scroll = self.history.scroll.clamp(0.0, (height - layout.list.height()).max(0.0));

        let layout = self.history_layout_in(zone);
        if layout.rows.iter().any(|(_, r)| pointer.over.is_some_and(|p| r.intersect(layout.list).contains(p))) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        self.history.lit.clear();
        let over = layout.rows.iter().find_map(|(row, rect)| match row {
            HistoryRow::Step(n) if pointer.over.is_some_and(|p| rect.intersect(layout.list).contains(p)) => Some((*n, *rect)),
            _ => None,
        });
        if let Some((n, rect)) = over {
            if let Some(line) = self.session.history_line(n - 1) {
                self.history.lit = line.tracks.clone();
            }
            match layout.alone.filter(|(_, r)| pointer.over.is_some_and(|p| r.contains(p))) {
                Some((_, r)) => self.tip(&pointer, r, "Take back this step only, and keep every later one", "edit.undo_alone"),
                None => {
                    let tip = self.history_tip(n - 1);
                    self.tip(&pointer, rect.intersect(layout.list), tip, "");
                }
            }
        }
        self.draw_history(painter, &layout, pointer.over);
    }

    /// Goes to the state `row` stands for, and says how far it went.
    fn history_go(&mut self, row: HistoryRow) {
        let (_, done) = self.session.history_len();
        let to = row.state();
        if to == done {
            return;
        }
        self.act("edit.go_to_step", json!({ "step": to }));
        let n = to.abs_diff(done);
        let steps = if n == 1 { "1 step" } else { &format!("{n} steps") };
        let named = match row {
            HistoryRow::Start => "the start".to_string(),
            HistoryRow::Saved(_) => "where it was saved".to_string(),
            HistoryRow::Step(n) | HistoryRow::Ask(n) => {
                self.session.history_line(n - 1).map_or(String::new(), |l| format!("“{}”", l.title))
            }
        };
        self.message = match to < done {
            true => format!("Back to {named}: {steps} undone, each still a step of redo"),
            false => format!("Forward to {named}: {steps} redone"),
        };
    }

    /// *Alone* on the `n`th line, counted from 1: taken back at once, or a question when later
    /// steps changed the same thing.
    fn history_alone(&mut self, n: usize) {
        match self.session.alone_with(n - 1) {
            Ok(later) if later.is_empty() => self.history_take_back(n - 1, false),
            Ok(later) => {
                let title = self.session.history_line(n - 1).map_or(String::new(), |l| l.title);
                self.message = format!("“{title}” cannot go alone: a later step changed the same thing");
                self.history.ask = Some((n - 1, later, self.session.history_len()));
            }
            Err(why) => self.message = why,
        }
    }

    /// Takes back the step `n`, from 0, alone, or with the later steps that changed the same.
    fn history_take_back(&mut self, n: usize, with_later: bool) {
        let before = self.session.undo_len();
        let title = self.session.history_line(n).map_or(String::new(), |l| l.title);
        self.act("edit.undo_alone", json!({ "step": n + 1, "later": with_later }));
        if self.session.undo_len() > before {
            self.message = match with_later {
                false => format!("Took back “{title}” alone, as a new step: ⌘Z brings it back"),
                true => {
                    format!("Took back “{title}” and the later steps that changed the same, as one new step: ⌘Z brings them back")
                }
            };
        }
    }

    /// The tip of the `n`th step, from 0: what it changed, in words.
    fn history_tip(&mut self, n: usize) -> String {
        let revision = self.session.revision();
        if let Some((at, step, tip)) = &self.history.tip
            && *at == revision
            && *step == n
        {
            return tip.clone();
        }
        let line = self.session.history_line(n);
        let mut changes = self.session.history_changes(n);
        let tip = if changes.is_empty() {
            let on = line.as_ref().map(|l| self.history_touched(l)).unwrap_or_default();
            let title = line.map_or(String::new(), |l| l.title);
            if on.is_empty() { title } else { format!("{title}: {on}") }
        } else {
            if changes.len() > TIP_LINES {
                let more = changes.len() - (TIP_LINES - 1);
                changes.truncate(TIP_LINES - 1);
                changes.push(format!("and {more} more"));
            }
            changes.join("\n")
        };
        self.history.tip = Some((revision, n, tip.clone()));
        tip
    }

    /// What a step touched, as a line says it faintly: the tracks by name, and the items.
    fn history_touched(&self, line: &HistoryLine) -> String {
        let project = self.session.project();
        let mut parts: Vec<String> =
            line.tracks.iter().filter_map(|id| project.track(*id)).map(|t| t.props.name.clone()).collect();
        if parts.len() > 2 {
            parts = vec![format!("{} tracks", parts.len())];
        }
        if line.items > 1 {
            parts.push(format!("{} items", line.items));
        }
        if line.project && parts.is_empty() {
            parts.push("the project".into());
        }
        parts.join(" · ")
    }

    fn draw_history(&mut self, painter: &Painter, layout: &HistoryLayout, hover: Option<Pos2>) {
        let t = self.theme.clone();
        painter.rect_filled(layout.zone, 0.0, t.panel);
        let (total, done) = self.session.history_len();
        let clip = painter.with_clip_rect(layout.list);
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);
        let mono = FontId::monospace(10.0);
        for (row, rect) in &layout.rows {
            let later = row.state() > done;
            let lit = hover.is_some_and(|p| rect.intersect(layout.list).contains(p));
            match row {
                HistoryRow::Ask(n) => {
                    let with = self.history.ask.as_ref().map_or(0, |(_, with, _)| with.len());
                    clip.rect_filled(rect.shrink2(vec2(0.0, 2.0)), 4.0, t.muted.gamma_multiply(0.12));
                    let steps = if with == 1 { "1 later step".to_string() } else { format!("{with} later steps") };
                    let what = self.session.history_line(n - 1).map_or(String::new(), |l| l.title);
                    let room = Rect::from_min_max(
                        pos2(rect.left() + 8.0, rect.top()),
                        pos2(layout.both.map_or(rect.right(), |b| b.left() - 6.0), rect.bottom()),
                    );
                    let said = clip.with_clip_rect(room.intersect(layout.list));
                    let galley =
                        said.layout(format!("“{what}” was changed again by {steps}"), small.clone(), t.text, room.width());
                    said.galley(pos2(room.left(), rect.center().y - galley.size().y / 2.0), galley, t.text);
                    let both = if with == 1 { "Undo both".to_string() } else { format!("Undo all {}", with + 1) };
                    for (r, label, on) in [(layout.both, both.as_str(), true), (layout.cancel, "Cancel", false)] {
                        if let Some(r) = r {
                            crate::kit::button::text(&clip, &t, r, label, crate::kit::State::hovered(r, hover), on);
                        }
                    }
                }
                HistoryRow::Start | HistoryRow::Saved(_) => {
                    let label = match row {
                        HistoryRow::Start => match self.session.history_began() {
                            _ if self.session.history_let_go() > 0 => {
                                let oldest = self.session.history_line(0).map_or(0, |l| l.made);
                                let mb = moody_core::HISTORY_BYTES >> 20;
                                format!("From {}: older steps let go, over {mb} MB", clock(oldest))
                            }
                            (_, true) => {
                                let oldest = self.session.history_line(0).map_or(0, |l| l.made);
                                format!("Kept from {}", day(oldest))
                            }
                            (opened, false) => format!("Opened {}", clock(opened)),
                        },
                        _ => match self.session.history_saved() {
                            Some((_, secs)) if secs > 0 => format!("Saved {}", clock(secs)),
                            _ => "Saved".to_string(),
                        },
                    };
                    let present = row.state() == done && *row == HistoryRow::Start;
                    let ink = if lit || present {
                        t.text
                    } else if later {
                        t.faint.gamma_multiply(0.5)
                    } else {
                        t.faint
                    };
                    let galley = clip.layout_no_wrap(label, small.clone(), ink);
                    let x = if *row == HistoryRow::Start { rect.left() + 30.0 } else { rect.center().x - galley.size().x / 2.0 };
                    let text = pos2(x, rect.center().y - galley.size().y / 2.0);
                    let y = rect.center().y.round() + 0.5;
                    let line = Stroke::new(1.0, t.line);
                    clip.line_segment([pos2(rect.left() + 6.0, y), pos2(text.x - 8.0, y)], line);
                    clip.line_segment([pos2(text.x + galley.size().x + 8.0, y), pos2(rect.right() - 6.0, y)], line);
                    clip.galley(text, galley, ink);
                    if present {
                        clip.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, t.accent);
                    }
                }
                HistoryRow::Step(n) => {
                    let Some(line) = self.session.history_line(n - 1) else { continue };
                    let present = *n == done;
                    let asked = self.history.ask.as_ref();
                    let clash = asked.is_some_and(|(_, with, _)| with.contains(&(n - 1)));
                    if present || lit || asked.is_some_and(|(m, _, _)| *m == n - 1) {
                        clip.rect_filled(*rect, 3.0, t.button);
                    }
                    if clash {
                        clip.rect_filled(*rect, 3.0, t.muted.gamma_multiply(0.14));
                    }
                    if present || clash {
                        let bar = if clash { t.muted } else { t.accent };
                        clip.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, bar);
                    }
                    let fade = |c: egui::Color32| if later { c.gamma_multiply(0.45) } else { c };
                    let y = rect.center().y;
                    clip.text(pos2(rect.left() + 6.0, y), Align2::LEFT_CENTER, clock(line.made), mono.clone(), fade(t.faint));
                    let x = rect.left() + 6.0 + TIME_W + 8.0;
                    let alone = layout.alone.filter(|(m, _)| m == n).map(|(_, r)| r);
                    let right = alone.map_or(rect.right() - 6.0, |r| r.left() - 6.0);
                    let room = Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
                    let text = clip.with_clip_rect(room.intersect(layout.list));
                    let ink = if line.gone.is_some() { fade(t.dim) } else { fade(t.text) };
                    let title = text.layout_no_wrap(line.title.clone(), body.clone(), ink);
                    let (w, h) = (title.size().x, title.size().y);
                    text.galley(pos2(x, y - h / 2.0), title, ink);
                    let on = match line.gone {
                        Some(at) => {
                            let strike = y.round() + 0.5;
                            text.line_segment([pos2(x, strike), pos2(x + w, strike)], Stroke::new(1.0, ink));
                            format!("taken back at {}", clock(at))
                        }
                        None => self.history_touched(&line),
                    };
                    if !on.is_empty() {
                        text.text(pos2(x + w + 8.0, y), Align2::LEFT_CENTER, on, body.clone(), fade(t.dim));
                    }
                    if let Some(r) = alone {
                        crate::kit::button::text(&clip, &t, r, "Alone", crate::kit::State::hovered(r, hover), false);
                    }
                }
            }
        }
        // The foot: how much is kept.
        painter.line_segment(
            [pos2(layout.foot.left(), layout.foot.top() + 0.5), pos2(layout.foot.right(), layout.foot.top() + 0.5)],
            Stroke::new(1.0, t.line),
        );
        let revision = self.session.revision();
        let bytes = match self.history.bytes {
            Some((at, bytes)) if at == revision => bytes,
            _ => {
                let bytes = self.session.history_bytes();
                self.history.bytes = Some((revision, bytes));
                bytes
            }
        };
        let steps = if total == 1 { "1 step".to_string() } else { format!("{total} steps") };
        let kept = match moody_core::kept_steps(&self.session) {
            0 => "not kept with the project",
            _ if self.store().is_some() => "kept with the project",
            _ => "kept once the project is saved",
        };
        let foot = format!("{steps} · {kept} · {}", size(bytes));
        painter.text(pos2(layout.foot.left() + 12.0, layout.foot.center().y), Align2::LEFT_CENTER, foot, small, t.faint);
    }
}
