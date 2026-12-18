//! The Arrangement window (O-3; DESIGN §15; the design page's `lower`, a task's window of
//! its own): the arrangement that plays as a list of its entries over the list of the
//! project's sections, as Cubase's arranger has its chain beside its events. A section is added by a double click or by
//! dragging it into the list, an entry is dragged to another place, plays as many times
//! as its count says and goes with its cross. The row on top chooses which arrangement
//! plays, or the timeline as it lies, and makes, copies, names, deletes and applies one.
//! Everything is an action (`arrangement.…`), so the palette and scripts can do the same.

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::panels as places;
use crate::panel::{self, DoubleClick, Lower};
use crate::theme::tint;
use eframe::egui::{self, Align2, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_model::{ArrangementId, MAX_REPEATS, SectionId};
use serde_json::json;

const TOP_H: f32 = 18.0;
const HEAD_H: f32 = 20.0;
const ROW_H: f32 = 22.0;
const BUTTON_W: f32 = 64.0;
/// How far the pointer moves before a press on a row is a drag.
const DRAG_FROM: f32 = 4.0;

/// The buttons at the right of the top row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrangementButton {
    New,
    Duplicate,
    Rename,
    Delete,
    Apply,
}

impl ArrangementButton {
    const ALL: [ArrangementButton; 5] = [Self::New, Self::Duplicate, Self::Rename, Self::Delete, Self::Apply];

    fn title(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Duplicate => "Duplicate",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
            Self::Apply => "Apply",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::New => "arrangement.new",
            Self::Duplicate => "arrangement.duplicate",
            Self::Rename => "arrangement.rename",
            Self::Delete => "arrangement.delete",
            Self::Apply => "arrangement.apply",
        }
    }
}

/// What is being dragged: an entry to another place, or a section into the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dragged {
    Entry(usize),
    Section(SectionId),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    what: Dragged,
    from: Pos2,
    /// It has moved far enough to be a drag and not a click.
    moved: bool,
}

#[derive(Default)]
pub(crate) struct ArrangementPanel {
    /// How far each list is scrolled, points.
    entries_scroll: f32,
    sections_scroll: f32,
    drag: Option<Drag>,
    /// The button of the top row that is held: it does its work when let go on it, since
    /// the palette it may open to ask would take the release for a press elsewhere.
    held: Option<(ArrangementButton, Rect)>,
    /// Where the pointer was when the panel was last drawn: what is dragged is over it.
    hover: Option<Pos2>,
    /// The section last clicked in the list of sections: a second click soon after adds it.
    clicked: DoubleClick<SectionId>,
}

/// An entry as the panel shows it.
#[derive(Clone, Debug)]
pub struct EntryRow {
    /// Its place in the arrangement, counted from 0.
    pub index: usize,
    pub rect: Rect,
    /// One time fewer, the count, one more, and the cross that takes it out.
    pub less: Rect,
    pub count: Rect,
    pub more: Rect,
    pub remove: Rect,
}

/// Where the panel's parts are, for drawing, the pointer, and tests.
#[derive(Clone, Debug)]
pub struct ArrangementLayout {
    pub zone: Rect,
    pub grip: Rect,
    /// What can be shown: the timeline as it lies (none), then each arrangement; and
    /// before each tab, its ▶, which makes it what plays.
    pub tabs: Vec<(Option<ArrangementId>, Rect)>,
    pub plays: Vec<(Option<ArrangementId>, Rect)>,
    pub buttons: Vec<(ArrangementButton, Rect)>,
    /// The list of entries, and those of them in sight.
    pub entries: Rect,
    pub rows: Vec<EntryRow>,
    /// The list of the project's sections, and those of them in sight.
    pub sections: Rect,
    pub available: Vec<(SectionId, Rect)>,
    /// While something is dragged over the list: the place it would take, and the line
    /// drawn there.
    pub drop: Option<(usize, f32)>,
}

impl ArrangementLayout {
    pub fn tab(&self, id: Option<ArrangementId>) -> Option<Rect> {
        self.tabs.iter().find(|(tab, _)| *tab == id).map(|(_, r)| *r)
    }

    /// The ▶ before a tab.
    pub fn play(&self, id: Option<ArrangementId>) -> Option<Rect> {
        self.plays.iter().find(|(tab, _)| *tab == id).map(|(_, r)| *r)
    }

    pub fn button(&self, button: ArrangementButton) -> Option<Rect> {
        self.buttons.iter().find(|(b, _)| *b == button).map(|(_, r)| *r)
    }

    pub fn available(&self, id: SectionId) -> Option<Rect> {
        self.available.iter().find(|(s, _)| *s == id).map(|(_, r)| *r)
    }
}

/// Minutes and seconds.
fn length(secs: f64) -> String {
    let secs = secs.round().max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// The place in a list of `count` rows, scrolled by `scroll`, that a drop at `y` takes.
fn place_at(list: Rect, scroll: f32, count: usize, y: f32) -> usize {
    (((y - list.top() + scroll) / ROW_H).round().max(0.0) as usize).min(count)
}

impl App {
    /// Whether the Arrangement window is shown.
    pub fn arrangement_shown(&self) -> bool {
        self.panel_shown(Lower::Arrangement)
    }

    /// Where the Arrangement panel is, while it is shown.
    pub fn arrangement_layout(&self) -> Option<ArrangementLayout> {
        self.shown_zone(Lower::Arrangement).map(|zone| self.arrangement_layout_in(zone, self.arrangement_panel.hover))
    }

    fn arrangement_layout_in(&self, zone: Rect, hover: Option<Pos2>) -> ArrangementLayout {
        let inner = panel::inner(zone);
        let project = self.session.project();
        let shown = self.arrangement_on_show();

        // The top row: what can be shown, each with its ▶. The buttons that act on it are
        // at the foot.
        let (mut tabs, mut plays) = (Vec::new(), Vec::new());
        let mut x = inner.left();
        let names =
            std::iter::once((None, "Timeline")).chain(project.props.arrangements.iter().map(|a| (Some(a.id), a.name.as_str())));
        for (id, name) in names {
            plays.push((id, Rect::from_min_size(pos2(x, inner.top()), vec2(TOP_H, TOP_H))));
            x += TOP_H + 1.0;
            let w = (name.chars().count() as f32 * 6.5 + 18.0).clamp(48.0, 160.0);
            tabs.push((id, Rect::from_min_size(pos2(x, inner.top()), vec2(w, TOP_H))));
            x += w + 6.0;
        }
        let count = ArrangementButton::ALL.len();
        let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - TOP_H), inner.right_bottom());
        // The foot's buttons share its width, but grow no wider than twice their least.
        let w = ((foot.width() - 3.0 * (count as f32 - 1.0)) / count as f32).min(BUTTON_W * 2.0);
        let buttons = ArrangementButton::ALL.into_iter().enumerate().map(|(n, button)| {
            (button, Rect::from_min_size(pos2(foot.left() + n as f32 * (w + 3.0), foot.top()), vec2(w, TOP_H)))
        });

        // Two lists, one over the other: the entries, and the sections to take from, which
        // has the room its sections need, up to two fifths of the window.
        let top = inner.top() + TOP_H + 8.0 + HEAD_H;
        let bottom = foot.top() - 8.0;
        let regions = project.props.sections.iter().filter(|s| !s.is_marker()).count().max(2) as f32;
        let sections_h = (regions * ROW_H).min(((bottom - top) * 0.4).max(2.0 * ROW_H));
        let sections = Rect::from_min_max(pos2(inner.left(), bottom - sections_h), pos2(inner.right(), bottom));
        let entries = Rect::from_min_max(pos2(inner.left(), top), pos2(inner.right(), sections.top() - 8.0 - HEAD_H));
        let in_sight = |list: Rect, r: Rect| r.bottom() > list.top() && r.top() < list.bottom();

        let mut rows = Vec::new();
        let listed = project.props.arrangements.iter().find(|a| Some(a.id) == shown);
        let total = listed.map_or(0, |a| a.entries.len());
        for index in 0..total {
            let y = entries.top() + index as f32 * ROW_H - self.arrangement_panel.entries_scroll;
            let rect = Rect::from_min_size(pos2(entries.left(), y), vec2(entries.width(), ROW_H - 2.0));
            if !in_sight(entries, rect) {
                continue;
            }
            let square = |right: f32| Rect::from_min_size(pos2(rect.right() - right, rect.top() + 2.0), vec2(16.0, ROW_H - 6.0));
            let count = Rect::from_min_size(pos2(rect.right() - 68.0, rect.top()), vec2(24.0, ROW_H - 2.0));
            rows.push(EntryRow { index, rect, less: square(86.0), count, more: square(42.0), remove: square(20.0) });
        }
        let regions = project.props.sections.iter().filter(|s| !s.is_marker());
        let mut available = Vec::new();
        for (n, section) in regions.enumerate() {
            let y = sections.top() + n as f32 * ROW_H - self.arrangement_panel.sections_scroll;
            let rect = Rect::from_min_size(pos2(sections.left(), y), vec2(sections.width(), ROW_H - 2.0));
            if in_sight(sections, rect) {
                available.push((section.id, rect));
            }
        }
        let over = hover.filter(|p| {
            p.x >= entries.left() && p.x <= entries.right() && p.y >= entries.top() - HEAD_H && p.y <= entries.bottom()
        });
        let drop = match (self.arrangement_panel.drag.filter(|d| d.moved), over, listed) {
            (Some(_), Some(p), Some(_)) => {
                let place = place_at(entries, self.arrangement_panel.entries_scroll, total, p.y);
                Some((place, entries.top() + place as f32 * ROW_H - self.arrangement_panel.entries_scroll - 1.0))
            }
            _ => None,
        };
        ArrangementLayout {
            zone,
            grip: self.grip_of(Lower::Arrangement, zone),
            tabs,
            plays,
            buttons: buttons.collect(),
            entries,
            rows,
            sections,
            available,
            drop,
        }
    }

    /// The lower zone, when it shows the Arrangement panel: takes the pointer, then draws.
    pub(crate) fn arrangement_panel(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        self.arrangement_pointer(ui, zone);
        let hover = self.arrangement_panel.hover;
        let layout = self.arrangement_layout_in(zone, hover);
        self.draw_arrangement(painter, &layout, hover);
    }

    fn arrangement_pointer(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let pointer = self.pointer_in(self.part_of(Lower::Arrangement), zone);
        let events = self.turned(&pointer);
        self.arrangement_panel.hover = pointer.hover;
        let layout = self.arrangement_layout_in(zone, pointer.hover);
        if let Some(p) = pointer.press()
            && !self.press_zone_grip(layout.grip, p, pointer.now)
        {
            self.arrangement_press(p, &layout, pointer.now);
        }
        self.follow_zone_grip(pointer);
        if let (Some(drag), Some(p)) = (&mut self.arrangement_panel.drag, pointer.hover) {
            drag.moved |= pointer.down && (p - drag.from).length() > DRAG_FROM;
            // A press that became a drag is not the first of a double click.
            if drag.moved {
                self.arrangement_panel.clicked.forget();
            }
        }
        if self.arrangement_panel.drag.is_some_and(|drag| drag.moved) {
            self.does(Kind::Drag);
        }
        if pointer.released
            && let Some(drag) = self.arrangement_panel.drag.take()
        {
            self.arrangement_drop(drag, &layout);
        }
        if pointer.released
            && let Some((button, rect)) = self.arrangement_panel.held.take()
            && pointer.hover.is_some_and(|p| rect.contains(p))
        {
            // On the arrangement shown; a new name is asked for in the palette, as the
            // menus ask.
            let given = match (button, self.arrangement()) {
                (ArrangementButton::New, _) | (_, None) => serde_json::Value::Null,
                (_, Some(a)) => json!({ "arrangement": a.name }),
            };
            self.does(Kind::Click);
            self.run_menu_with(button.action(), given);
        }
        // Each list scrolls under the pointer, no further than its last row.
        let project = self.session.project();
        let entries = self.arrangement().map_or(0, |a| a.entries.len());
        let regions = project.props.sections.iter().filter(|s| !s.is_marker()).count();
        let d = crate::scroll::wheel(&events).y;
        let state = &mut self.arrangement_panel;
        let turned = match pointer.over.filter(|_| d != 0.0) {
            Some(p) if layout.entries.contains(p) => {
                state.entries_scroll -= d;
                Some(places::ARR_ENTRIES)
            }
            Some(p) if layout.sections.contains(p) => {
                state.sections_scroll -= d;
                Some(places::ARR_SECTIONS)
            }
            _ => None,
        };
        if let Some(list) = turned {
            self.did(list, Kind::Wheel);
        }
        let state = &mut self.arrangement_panel;
        let most = |rows: usize, list: Rect| (rows as f32 * ROW_H - list.height()).max(0.0);
        state.entries_scroll = state.entries_scroll.clamp(0.0, most(entries, layout.entries));
        state.sections_scroll = state.sections_scroll.clamp(0.0, most(regions, layout.sections));

        let over = |r: &Rect| pointer.over.is_some_and(|p| r.contains(p));
        let on_button = layout.tabs.iter().any(|(_, r)| over(r))
            || layout.buttons.iter().any(|(_, r)| over(r))
            || layout.rows.iter().any(|row| over(&row.less) || over(&row.more) || over(&row.remove));
        let icon = if self.zone.grip.held() || over(&layout.grip) {
            Some(CursorIcon::ResizeVertical)
        } else if self.arrangement_panel.drag.is_some_and(|d| d.moved) {
            Some(CursorIcon::Grabbing)
        } else if on_button {
            Some(CursorIcon::PointingHand)
        } else {
            None
        };
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }
    }

    fn arrangement_press(&mut self, p: Pos2, layout: &ArrangementLayout, now: f64) {
        if let Some((id, _)) = layout.plays.iter().find(|(_, r)| r.contains(p)) {
            let arrangement = id.map_or(String::new(), |id| id.to_string());
            self.did(places::ARR_PLAY, Kind::Click);
            return self.act("arrangement.choose", json!({ "arrangement": arrangement }));
        }
        if let Some((id, _)) = layout.tabs.iter().find(|(_, r)| r.contains(p)) {
            let arrangement = id.map_or(String::new(), |id| id.to_string());
            self.did(places::ARR_TAB, Kind::Click);
            return self.act("arrangement.show", json!({ "arrangement": arrangement }));
        }
        if let Some(held) = layout.buttons.iter().find(|(_, r)| r.contains(p)) {
            self.arrangement_panel.held = Some(*held);
            self.press_on(places::ARR_BUTTON);
            return;
        }
        if let Some(row) = layout.rows.iter().find(|row| row.rect.intersect(layout.entries).contains(p)) {
            let entry = row.index + 1;
            let times = self.shown_arrangement().and_then(|a| a.entries.get(row.index)).map_or(1, |e| e.times);
            if row.remove.contains(p) {
                self.did(places::ARR_REMOVE, Kind::Click);
                self.act("arrangement.remove_entry", json!({ "entry": entry , "arrangement": self.shown_arg() }));
            } else if row.less.contains(p) {
                self.press_on(places::ARR_LESS);
                if times > 1 {
                    self.does(Kind::Click);
                    self.act(
                        "arrangement.set_repeats",
                        json!({ "entry": entry, "times": times - 1 , "arrangement": self.shown_arg() }),
                    );
                }
            } else if row.more.contains(p) {
                self.press_on(places::ARR_MORE);
                if times < MAX_REPEATS {
                    self.does(Kind::Click);
                    self.act(
                        "arrangement.set_repeats",
                        json!({ "entry": entry, "times": times + 1 , "arrangement": self.shown_arg() }),
                    );
                }
            } else {
                self.press_on(places::ARR_ENTRY);
                self.arrangement_panel.drag = Some(Drag { what: Dragged::Entry(row.index), from: p, moved: false });
            }
            return;
        }
        if let Some((id, _)) = layout.available.iter().find(|(_, r)| r.intersect(layout.sections).contains(p)) {
            self.press_on(places::ARR_SECTION);
            if self.arrangement_panel.clicked.second(*id, now) {
                self.does(Kind::Double);
                self.act("arrangement.add_entry", json!({ "section": id.to_string() , "arrangement": self.shown_arg() }));
            } else {
                self.arrangement_panel.drag = Some(Drag { what: Dragged::Section(*id), from: p, moved: false });
            }
            return;
        }
        self.press_on(places::ARR_REST);
    }

    /// Escape: what is dragged or held in the panel is let go and does nothing. Whether
    /// anything was.
    pub(crate) fn arrangement_escape(&mut self) -> bool {
        let state = &mut self.arrangement_panel;
        state.drag.take().is_some() | state.held.take().is_some()
    }

    /// What was dragged is let go: over the list it takes the place the line shows. An
    /// entry that was only clicked puts the playhead on its section.
    fn arrangement_drop(&mut self, drag: Drag, layout: &ArrangementLayout) {
        match (drag.what, drag.moved, layout.drop) {
            (Dragged::Entry(from), true, Some((place, _))) => {
                // Its own row is out of the way of the places after it.
                let to = if place > from { place - 1 } else { place };
                if to != from {
                    self.act(
                        "arrangement.move_entry",
                        json!({ "entry": from + 1, "to": to + 1 , "arrangement": self.shown_arg() }),
                    );
                }
            }
            (Dragged::Section(id), true, Some((place, _))) => {
                self.act(
                    "arrangement.add_entry",
                    json!({ "section": id.to_string(), "at": place + 1 , "arrangement": self.shown_arg() }),
                );
            }
            (Dragged::Entry(index), false, _) => {
                let project = self.session.project();
                let section = self.shown_arrangement().and_then(|a| a.entries.get(index)).map(|e| e.section);
                let start = section.and_then(|id| project.props.sections.iter().find(|s| s.id == id)).map(|s| s.start);
                if let Some(start) = start.filter(|_| !self.playing) {
                    self.does(Kind::Click);
                    self.act("cursor.set", json!({ "seconds": start }));
                } else if self.playing && self.arrangement_on_show() == self.session.view().arrangement {
                    // While it plays, the entry is queued: played from the next bar line.
                    let sections = &self.session.project().props.sections;
                    let first = self
                        .arrangement()
                        .and_then(|a| (0..a.played(sections).len()).find(|n| a.entry_of(sections, *n) == Some(index)));
                    if let (Some(to), Some(now)) = (first, self.entry_now) {
                        self.does(Kind::Click);
                        self.queue_entry(now, to);
                    }
                }
            }
            _ => {}
        }
    }

    fn draw_arrangement(&self, painter: &Painter, layout: &ArrangementLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        panel::draw_ground(painter, t, layout.zone, self.zone.grip.held());
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);

        let project = self.session.project();
        let sections = &project.props.sections;
        let (chosen, shown) = (self.session.view().arrangement, self.arrangement_on_show());
        let listed = self.shown_arrangement();
        let name_of = |id: Option<ArrangementId>| match id {
            Some(id) => project.props.arrangements.iter().find(|a| a.id == id).map_or("", |a| a.name.as_str()),
            None => "Timeline",
        };
        for (id, r) in &layout.tabs {
            crate::kit::button::text(painter, t, *r, name_of(*id), crate::kit::State::hovered(*r, hover), *id == shown);
        }
        // What plays has its ▶ in the accent; the others' are there to be pressed.
        for (id, r) in &layout.plays {
            let state = crate::kit::State::hovered(*r, hover);
            let ink = t.icon_button(state, (*id == chosen).then_some(t.accent));
            crate::kit::button::icon(painter, *r, crate::kit::Icon::Play, ink);
        }
        for (button, r) in &layout.buttons {
            // What needs an arrangement is faint without one.
            let ready = *button == ArrangementButton::New || listed.is_some();
            let state = if ready { crate::kit::State::hovered(*r, hover) } else { crate::kit::State::NotNow };
            crate::kit::button::text(painter, t, *r, button.title(), state, false);
        }

        // The heads of the two lists.
        let head = |list: Rect| list.top() - HEAD_H * 0.5;
        // Whether what is shown is what plays: the head says so.
        let plays = if shown == chosen { "Plays" } else { "Not playing" };
        let says = match listed {
            Some(a) => {
                let played = a.played(sections).len();
                format!("{plays} · {played} section{} · {}", if played == 1 { "" } else { "s" }, length(a.secs(sections)))
            }
            None => plays.to_string(),
        };
        painter.text(pos2(layout.entries.left() + 4.0, head(layout.entries)), Align2::LEFT_CENTER, says, small.clone(), t.dim);
        let sections_head = pos2(layout.sections.left() + 4.0, head(layout.sections));
        painter.text(sections_head, Align2::LEFT_CENTER, "Sections", small.clone(), t.dim);
        for list in [layout.entries, layout.sections] {
            let y = list.top() - 2.5;
            painter.line_segment([pos2(list.left(), y), pos2(list.right(), y)], Stroke::new(1.0, t.line));
        }

        let colour_of = |id: SectionId| {
            let n = sections.iter().position(|s| s.id == id)?;
            Some((&sections[n], self.section_colour(n, &sections[n])))
        };
        // The row of a section: a band of its colour, its name, and its length at `right`.
        let row = |clip: &Painter, r: Rect, id: SectionId, lit: bool, right: f32| {
            let Some((section, colour)) = colour_of(id) else { return };
            clip.rect_filled(r, 3.0, tint(colour, if lit { 0.5 } else { 0.22 }, t.lane));
            clip.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 1.0, tint(colour, 1.0, t.lane));
            let name = clip.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 44.0, r.bottom())));
            name.text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, &section.name, body.clone(), t.text);
            clip.text(pos2(right - 6.0, r.center().y), Align2::RIGHT_CENTER, length(section.len), small.clone(), t.dim);
        };

        let clip = painter.with_clip_rect(layout.entries);
        let waiting = self.entry_waiting().filter(|_| shown == chosen);
        // The entry that plays now is lit.
        let playing =
            self.entry_now.filter(|_| self.playing && shown == chosen).zip(listed).and_then(|(n, a)| a.entry_of(sections, n));
        match listed {
            Some(a) if a.entries.is_empty() => {
                let hint = "Nothing plays yet: double-click a section, or drag it here";
                hint_at(&clip, layout.entries, hint, &body, t.dim);
            }
            Some(a) => {
                for r in &layout.rows {
                    let Some(entry) = a.entries.get(r.index) else { continue };
                    let dragged = self.arrangement_panel.drag.is_some_and(|d| d.moved && d.what == Dragged::Entry(r.index));
                    row(&clip, r.rect, entry.section, playing == Some(r.index), r.less.left() - 4.0);
                    let number = pos2(r.rect.left() + 18.0, r.rect.center().y);
                    clip.text(number, Align2::CENTER_CENTER, (r.index + 1).to_string(), FontId::monospace(10.0), t.dim);
                    for (square, sign, ready) in [(r.less, "-", entry.times > 1), (r.more, "+", entry.times < MAX_REPEATS)] {
                        let state = if ready { crate::kit::State::hovered(square, hover) } else { crate::kit::State::NotNow };
                        crate::kit::button::text(&clip, t, square, sign, state, false);
                    }
                    let ink = if entry.times > 1 { t.text } else { t.dim };
                    clip.text(r.count.center(), Align2::CENTER_CENTER, format!("×{}", entry.times), FontId::monospace(10.0), ink);
                    crate::kit::button::cancel(&clip, t, r.remove);
                    if dragged {
                        clip.rect_filled(r.rect, 3.0, t.bg.gamma_multiply(0.55));
                    }
                    // The entry a step waits to play, outlined until the bar line.
                    if waiting == Some(r.index) {
                        clip.rect_stroke(r.rect, 3.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
                    }
                }
            }
            None => {
                let hint = match project.props.arrangements.is_empty() {
                    true => "The timeline plays as it lies. New makes an arrangement of the sections as they lie",
                    false => "The timeline is shown. Choose an arrangement above to change it; its ▶ makes it what plays",
                };
                hint_at(&clip, layout.entries, hint, &body, t.dim);
            }
        }
        if let Some((_, y)) = layout.drop {
            let y = y.clamp(layout.entries.top() - 1.0, layout.entries.bottom());
            painter.line_segment([pos2(layout.entries.left(), y), pos2(layout.entries.right(), y)], Stroke::new(2.0, t.accent));
        }

        let clip = painter.with_clip_rect(layout.sections);
        if layout.available.is_empty() {
            let hint = "There are no sections yet: double-click in the Sections lane";
            hint_at(&clip, layout.sections, hint, &body, t.dim);
        }
        for (id, r) in &layout.available {
            row(&clip, *r, *id, false, r.right());
        }

        // What is dragged goes with the pointer.
        if let (Some(drag), Some(p)) = (self.arrangement_panel.drag.filter(|d| d.moved), hover) {
            let id = match drag.what {
                Dragged::Section(id) => Some(id),
                Dragged::Entry(n) => listed.and_then(|a| a.entries.get(n)).map(|e| e.section),
            };
            if let Some((section, colour)) = id.and_then(colour_of) {
                let ghost = Rect::from_min_size(p + vec2(10.0, -ROW_H * 0.5), vec2(150.0, ROW_H - 2.0));
                painter.rect_filled(ghost, 3.0, tint(colour, 0.6, t.lane));
                painter.rect_stroke(ghost, 3.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
                let name = painter.with_clip_rect(ghost);
                name.text(pos2(ghost.left() + 8.0, ghost.center().y), Align2::LEFT_CENTER, &section.name, body, t.text);
            }
        }
    }
}

/// A hint at the top of `list`, wrapped to its width.
fn hint_at(painter: &Painter, list: Rect, hint: &str, font: &FontId, ink: egui::Color32) {
    let galley = painter.layout(hint.to_string(), font.clone(), ink, list.width() - 8.0);
    painter.galley(list.left_top() + vec2(4.0, 5.0), galley, ink);
}
