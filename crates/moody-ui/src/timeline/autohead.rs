//! The header of an automation row and the row under a track's automation rows where one
//! is added (Track Headers Compared, `#try`: the mock's `autoRows`), and the lower edge
//! that gives an automation row or a take row a height of its own.
//!
//! A row's head, one level in from its track with the track's bar faint beside it: the
//! dot that bypasses the row, its name on as many lines as the row has room for (a press
//! opens the list of what it can move instead), W, the cross that hides it, and in the
//! level's column the value at the playhead as a bar, with its text under it from 40
//! points. A frozen track's rows of the chain's parameters are baked into its render:
//! grey, a snowflake in place of W, and nothing on them answers.

use super::auto::AutoRowLayout;
use super::draw::{Paint, TrackRow};
use super::header::{columns, fit, indent};
use super::{Frame, GRIP, Press};
use crate::app::App;
use crate::context::{NOTE, Target};
use crate::gestures::SHIFT;
use crate::gestures::{Kind, Place, automation as on, takes};
use crate::kit::{State, button, value};
use crate::menu::MenuItem;
use crate::takes::{ADD_H, AUTO_H, MAX_SUB_H, MIN_AUTO_H, MIN_TAKE_H, Row};
use crate::theme::tint;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::{AutoId, AutoLane, AutoMode, AutoOwner, LaneId, TrackId};
use serde_json::{Value, json};

/// The heights a dragged lower edge lands on when within `SNAP` of them, as a track's.
const SNAPS: [f32; 3] = [24.0, 48.0, 68.0];
const SNAP: f32 = 6.0;
/// From a row's top to its W and to its other controls, and how high W and the cross are.
const TOP: f32 = 3.0;
const LETTER: egui::Vec2 = super::header::LETTER;
const CROSS: egui::Vec2 = egui::vec2(17.0, 18.0);
/// The value bar's top in its row, and the top of the text under it.
const BAR_TOP: f32 = 9.0;
const TEXT_TOP: f32 = 22.0;
/// From the dot's room to the name, and the room of the triangle after the name.
const AFTER_DOT: f32 = 2.0;
const MARK: f32 = 15.0;
/// How many lines a list shows before the parameters of the fx give way to one line that
/// asks in the palette.
const LIST_MOST: usize = 24;
/// The room a character takes in the words of the row where automation is added: a
/// layout is worked out without the fonts.
const WORD_W: f32 = 6.0;
/// How wide the box is that a row's selected value is typed in.
const TYPING_W: f32 = 66.0;

/// A row under a track's own that has a height of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubRow {
    Auto(AutoId),
    Take(LaneId),
}

/// The row under a track's automation rows, where one is added.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoAddLayout {
    pub track: TrackId,
    /// Its header, left of the lanes, and the row in the lanes.
    pub head: Rect,
    pub rect: Rect,
    /// "+ Add automation".
    pub add: Rect,
    /// "Show all", on a track that has rows, and how many with points are hidden.
    pub show_all: Option<Rect>,
    pub hidden: usize,
}

impl AutoAddLayout {
    /// What "Show all" says: with the count while rows with points are hidden.
    pub fn show_text(&self) -> String {
        match self.hidden {
            0 => "Show all".into(),
            n => format!("Show all · {n} hidden"),
        }
    }
}

/// How many lines of its name a row `h` high has room for.
pub(crate) fn name_lines(h: f32) -> usize {
    (((h - 2.0) / 20.0).floor() as usize).max(1)
}

/// The controls of the header of an automation row whose top is at `top`, `h` high, of a
/// track `depth` down: the dot's room, the name's, W, the cross, the bar and the text
/// under it.
pub(super) fn head_parts(lanes: Rect, header_w: f32, depth: usize, top: f32, h: f32) -> [Rect; 6] {
    let (head, top) = ((lanes.left() - header_w).round(), top.round());
    let right = head + header_w.round();
    let left = indent(head, depth + 1) + 4.0;
    let (end, letters) = columns(head, header_w.round());
    let (level, pan) = fit(header_w.round());
    let dot = Rect::from_min_size(pos2(left - 4.0, top + 4.0), vec2(button::ROW_DOT_ROOM, button::ROW_DOT_ROOM));
    let hide = Rect::from_min_size(pos2(end - CROSS.x, top + TOP), CROSS);
    // In R's column where the pan leaves room for the cross beside it, else before the cross.
    let write_left = if pan { letters[2] } else { hide.left() - 5.0 - LETTER.x };
    let write = Rect::from_min_size(pos2(write_left, top + TOP + 1.0), LETTER);
    let name_left = dot.right() + AFTER_DOT;
    let lines = name_lines(h) as f32;
    let name_bottom = (top + TOP + lines * value::WRAP_LINE).min(top + h - 1.0);
    let name = Rect::from_min_max(pos2(name_left, top + TOP), pos2((write.left() - 3.0).max(name_left), name_bottom));
    let bar = Rect::from_min_size(pos2(right - 5.0 - level, top + BAR_TOP), vec2(level, value::BAR_H));
    // The text is wider than a thin level's bar: it has the room of the wide one.
    let text = Rect::from_min_max(pos2(bar.right() - 64.0, top + TEXT_TOP), pos2(bar.right(), top + TEXT_TOP + 12.0));
    [dot, name, write, hide, bar, text]
}

impl AutoRowLayout {
    /// The place of the table of gestures at `p` in this row's header.
    fn place_at(&self, p: Pos2) -> Place {
        let live = !self.frozen;
        let parts = [
            (self.dot, on::DOT, true),
            (self.hide, on::HIDE, true),
            (self.write, on::WRITE, live),
            (self.bar.expand2(vec2(0.0, 4.0)), on::VALUE, live),
            // The text under it, where a row is tall enough to have it.
            (self.value, on::VALUE, live && self.head.height() + 1.0 >= value::BAR_TEXT_FROM),
            (self.name, on::NAME, true),
        ];
        parts.into_iter().find(|(r, _, there)| *there && r.contains(p)).map_or(on::HEAD, |(_, place, _)| place)
    }
}

impl App {
    /// The row where automation is added under the rows of the track on `row`, while they
    /// show.
    fn auto_add_layout(&self, lanes: Rect, row: &Row) -> Option<AutoAddLayout> {
        if !row.add {
            return None;
        }
        let track = self.session.project().track(row.track)?;
        let top = (lanes.top() + row.add_top() - self.scroll_y).round();
        let head_left = (lanes.left() - self.header_w).round();
        let left = indent(head_left, row.depth + 1) + 4.0;
        let wide = |text: &str| (text.chars().count() as f32 * WORD_W).ceil();
        let hidden = &self.session.view().auto_hidden;
        let with_points = track.automation.lanes.iter().filter(|l| hidden.contains(&l.id) && !l.points.is_empty()).count();
        let mut layout = AutoAddLayout {
            track: row.track,
            head: Rect::from_min_max(pos2(head_left, top), pos2(lanes.left() - 1.0, top + ADD_H - 1.0)),
            rect: Rect::from_min_max(pos2(lanes.left(), top), pos2(lanes.right(), top + ADD_H - 1.0)),
            add: Rect::from_min_size(pos2(left, top + 2.0), vec2(wide("+ Add automation"), 20.0)),
            show_all: None,
            hidden: with_points,
        };
        if !track.automation.lanes.is_empty() {
            let w = wide(&layout.show_text());
            let right = lanes.left() - 8.0;
            // Narrow headers: it gives way rather than stand on "Add automation".
            let show = Rect::from_min_size(pos2(right - w, top + 2.0), vec2(w, 20.0));
            layout.show_all = (show.left() >= layout.add.right() + 8.0).then_some(show);
        }
        Some(layout)
    }

    /// Every row where automation is added, on screen, in the order of the tracks.
    pub(crate) fn auto_adds(&self, lanes: Rect) -> Vec<AutoAddLayout> {
        self.track_rows().iter().filter_map(|row| self.auto_add_layout(lanes, row)).collect()
    }

    /// The row where automation is added under `p`, header or lane.
    pub(crate) fn auto_add_at(&self, lanes: Rect, p: Pos2) -> Option<AutoAddLayout> {
        if p.y < lanes.top() || p.x >= lanes.right() {
            return None;
        }
        let rows = self.track_rows();
        let row = crate::takes::add_spot_in(&rows, p.y - lanes.top() + self.scroll_y)?;
        self.auto_add_layout(lanes, &rows[row])
    }

    /// The row under a track whose lower edge is under `p`, across its header: an
    /// automation row's or a take's (not the empty one's). With how high it is, the height
    /// it has when it has none of its own, and the least it can have.
    pub(crate) fn row_edge_at(&self, lanes: Rect, p: Pos2) -> Option<(SubRow, f32, f32, f32)> {
        if p.x >= lanes.left() || p.x < lanes.left() - self.header_w || p.y < lanes.top() {
            return None;
        }
        let y = p.y - lanes.top() + self.scroll_y;
        let rows = self.track_rows();
        let row = rows.iter().rfind(|r| r.top <= y)?;
        let takes =
            (0..row.lanes.len()).map(|n| (SubRow::Take(row.lanes[n]), row.lane_top(n), row.lane_h(n), row.sub, MIN_TAKE_H));
        let autos =
            (0..row.autos.len()).map(|n| (SubRow::Auto(row.autos[n]), row.auto_top(n), row.auto_h(n), AUTO_H, MIN_AUTO_H));
        let mut subs = takes.chain(autos);
        subs.find(|(_, top, h, ..)| y >= top + h - GRIP && y < top + h)
            .map(|(sub, _, h, default, least)| (sub, h, default, least))
    }

    /// The height `sub` has of its own, if any.
    fn own_height(&self, sub: SubRow) -> Option<f32> {
        match sub {
            SubRow::Auto(id) => self.auto_h.get(&id).copied(),
            SubRow::Take(id) => self.take_h.get(&id).copied(),
        }
    }

    /// Gives `sub` a height of its own, or (`None`) the one it has without.
    pub(crate) fn set_own_height(&mut self, sub: SubRow, h: Option<f32>) {
        match (sub, h) {
            (SubRow::Auto(id), Some(h)) => _ = self.auto_h.insert(id, h),
            (SubRow::Auto(id), None) => _ = self.auto_h.remove(&id),
            (SubRow::Take(id), Some(h)) => _ = self.take_h.insert(id, h),
            (SubRow::Take(id), None) => _ = self.take_h.remove(&id),
        }
    }

    /// A press on the lower edge of an automation row or a take row: a second one soon
    /// after the first puts its height back; else it begins a drag.
    pub(super) fn press_row_edge(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some((sub, h, _, least)) = self.row_edge_at(f.lanes, p).filter(|_| self.rename.is_none()) else { return false };
        self.press_on(match sub {
            SubRow::Auto(_) => on::ROW_EDGE,
            SubRow::Take(_) => takes::LANE_EDGE,
        });
        if self.row_edge_click.second(sub, f.now) {
            self.does(Kind::Double);
            self.set_own_height(sub, None);
        } else {
            self.press = Press::RowEdge { row: sub, at: p.y, base: h, before: self.own_height(sub), least };
        }
        true
    }

    /// Follows a drag of a row's lower edge: the row gets the height the pointer is at.
    pub(super) fn drag_row_edge(&mut self, p: Pos2) {
        let Press::RowEdge { row, at, base, least, .. } = self.press else { return };
        // It holds from the press: there is no distance to start it.
        self.does(Kind::Drag);
        if (p.y - at).abs() > 2.0 {
            self.row_edge_click.forget();
        }
        let h = (base + p.y - at).round().clamp(least, MAX_SUB_H);
        let h = SNAPS.into_iter().find(|snap| (h - snap).abs() < SNAP && *snap >= least).unwrap_or(h);
        self.set_own_height(row, Some(h));
    }

    /// A press on the header of an automation row: its controls, else the row's track is
    /// selected.
    pub(super) fn press_auto_head(&mut self, row: &AutoRowLayout, p: Pos2) {
        let place = row.place_at(p);
        self.press_on(place);
        self.only_track(row.track);
        let Some((owner, lane)) = self.auto_lane(row.lane).map(|(owner, lane)| (owner, lane.clone())) else { return };
        if place == on::VALUE {
            // The press holds the bar; only a drag says what it is.
            let orig = self.shown_value(owner, &lane.target).map_or(0.0, |v| lane.position(v));
            let span = row.bar.width().max(value::BAR_LEAST_SPAN);
            self.press = Press::AutoValue { lane: row.lane, orig, span, moved: false };
            return;
        }
        self.does(Kind::Click);
        let id = row.lane.to_string();
        match place {
            // Baked into the render: nothing to switch or to choose.
            _ if row.frozen && place != on::HIDE => {}
            _ if place == on::DOT => self.act("automation.toggle_bypass", json!({ "lane": id })),
            _ if place == on::HIDE => self.act("automation.hide", json!({ "lane": id })),
            _ if place == on::WRITE => {
                // The mode is the track's: W shows it, and switches reading and writing.
                let writes = self.automation_of(owner).is_some_and(|a| a.mode.writes());
                let mode = if writes { AutoMode::Read } else { AutoMode::Touch };
                self.act("automation.set_mode", json!({ "mode": mode.name(), "track": row.track.to_string() }));
            }
            _ if place == on::NAME => {
                self.open_context_on(pos2(row.name.left(), row.name.top() + value::WRAP_LINE + 2.0), Target::AutoParam(row.lane))
            }
            _ => {}
        }
    }

    /// A press on the row where automation is added, header or lane. Whether it was one.
    pub(super) fn press_auto_add(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(row) = self.auto_add_at(f.lanes, p) else { return false };
        let place = match p {
            p if row.add.contains(p) => on::ADD,
            p if row.show_all.is_some_and(|r| r.contains(p)) => on::SHOW_ALL,
            _ => on::ADD_ROW,
        };
        self.did(place, Kind::Click);
        self.only_track(row.track);
        if place == on::ADD {
            self.open_context_on(pos2(row.add.left(), row.add.bottom() + 2.0), Target::AutoAdd(row.track));
        } else if place == on::SHOW_ALL && row.hidden > 0 {
            self.act("automation.show", json!({ "track": row.track.to_string() }));
        }
        true
    }

    /// Follows a drag of a row's value bar: the parameter is set as its own control sets
    /// it, written to the row in a pass or left where its automation has it (X-7).
    pub(super) fn drag_auto_value(&mut self, p: Pos2, fine: bool) {
        let Press::AutoValue { lane, orig, span, ref mut moved } = self.press else { return };
        let d = self.finer.moved(p, fine, crate::finer::FINE);
        // Back where it was pressed is no edit: a click leaves no undo step.
        if d == egui::Vec2::ZERO && !self.session.previewing() {
            return;
        }
        *moved = true;
        self.does_live(Kind::Drag, SHIFT);
        let Some((owner, lane)) = self.auto_lane(lane).map(|(owner, lane)| (owner, lane.clone())) else { return };
        let to = lane.value(orig + (d.x / span) as f64);
        if !self.automate(owner, &lane.target, to) {
            self.set_control(owner, &lane.target, to);
        }
    }

    /// Lets go of a row's value bar: a lane it wrote in touch goes back to its curve. A click
    /// with points of the row selected opens the box their value is typed in (`#autoedit`).
    pub(super) fn release_auto_value(&mut self, lane: AutoId, moved: bool, lanes: Rect) {
        if let Some((owner, target)) = self.auto_lane(lane).map(|(owner, lane)| (owner, lane.target.clone())) {
            self.let_go(owner, &target);
        }
        if moved {
            return;
        }
        self.does(Kind::Click);
        let live = self.auto_rows(lanes).into_iter().any(|r| r.lane == lane && !r.frozen);
        if let Some((text, _)) = self.selected_value(lane).filter(|_| live) {
            self.autos.typing = Some((lane, crate::field::TextField::selected(text)));
        }
    }

    /// The value of the first selected point of `lane` as its row writes it, and whether
    /// the others selected have other values.
    pub(crate) fn selected_value(&self, lane: AutoId) -> Option<(String, bool)> {
        let (_, l) = self.auto_lane(lane)?;
        let chosen = self.auto_selected(lane);
        let first = l.points.get(*chosen.first()?)?;
        let differ = chosen.iter().filter_map(|n| l.points.get(*n)).any(|q| (q.v - first.v).abs() > 1e-9);
        Some((self.auto_text(l, first.v), differ))
    }

    /// Where the box a row's selected value is typed in goes: over the text under the bar,
    /// or on a row too low for it, over the bar's right end.
    pub(crate) fn auto_typing_rect(&self, row: &AutoRowLayout) -> Rect {
        let tall = row.head.height() + 1.0 >= value::BAR_TEXT_FROM;
        let right = row.bar.right() + 2.0;
        let (top, bottom) = match tall {
            true => (row.value.top() - 2.0, row.value.bottom() + 2.0),
            false => (row.bar.center().y - 8.0, row.bar.center().y + 8.0),
        };
        Rect::from_min_max(pos2(right - TYPING_W, top), pos2(right, bottom))
    }

    /// While a row's selected value is typed, all typing goes to it: Return sets it,
    /// Escape leaves it.
    pub(crate) fn auto_value_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some((_, field)) = self.autos.typing.as_mut() else { return };
            match field.feed(event) {
                crate::field::Typed::Enter => self.finish_auto_value(true),
                crate::field::Typed::Escape => self.finish_auto_value(false),
                crate::field::Typed::Edited | crate::field::Typed::Nothing => {}
            }
        }
    }

    /// Ends the typing of a row's selected value: set, when `apply`, the first point to it
    /// and the others by the same difference.
    pub(crate) fn finish_auto_value(&mut self, apply: bool) {
        let Some((id, field)) = self.autos.typing.take() else { return };
        let typed = field.text().trim().to_string();
        let Some((_, lane)) = self.auto_lane(id).map(|(o, l)| (o, l.clone())) else { return };
        let points: Vec<String> = self.auto_selected(id).iter().map(|n| n.to_string()).collect();
        if !apply || typed.is_empty() || points.is_empty() {
            return;
        }
        match self.parse_auto_value(&lane, &typed) {
            Some(v) => {
                self.act("automation.set_values", json!({ "lane": id.to_string(), "points": points.join(","), "value": v }))
            }
            None => self.message = format!("“{typed}” is not a value of {}", lane.name),
        }
    }

    /// The parameters a list offers of `choices`, as lines that run `action` with `args`
    /// and the parameter as its target. A long list keeps what is not a parameter of an fx
    /// or a bare controller, and ends in a line that asks for the rest in the palette.
    fn target_lines(&self, choices: Vec<crate::palette::Choice>, action: &'static str, args: &Value) -> Vec<(MenuItem, Value)> {
        let line = |title: String, target: Option<&str>| {
            let mut args = args.clone();
            if let (Some(target), Some(map)) = (target, args.as_object_mut()) {
                map.insert("target".into(), json!(target));
            }
            (MenuItem::Action { id: action, title, shortcut: None, enabled: true }, args)
        };
        let long = choices.len() > LIST_MOST;
        let deep = |c: &crate::palette::Choice| c.value.starts_with("fx:") || c.title.starts_with("CC ");
        let mut lines: Vec<(MenuItem, Value)> =
            choices.iter().filter(|c| !(long && deep(c))).map(|c| line(c.title.clone(), Some(&c.value))).collect();
        if long {
            lines.push(line("Other parameters…".into(), None));
        }
        lines
    }

    /// The list a row's name opens: what the row can move instead, and deleting it. The
    /// core moves only a row without points to another parameter, so one with points is
    /// told so and offered the deletion alone.
    pub(crate) fn auto_param_lines(&self, lane: AutoId) -> Vec<(MenuItem, Value)> {
        let Some((AutoOwner::Track(track), found)) = self.auto_lane(lane) else { return Vec::new() };
        let says = |title: String| (MenuItem::Action { id: NOTE, title, shortcut: None, enabled: false }, Value::Null);
        let name = self.session.project().track(track).map_or(String::new(), |t| t.props.name.clone());
        let mut lines = vec![says(format!("{name} · automate"))];
        if found.points.is_empty() {
            let choices = self.automation_choices_of(&[track].into());
            lines.extend(self.target_lines(choices, "automation.set_target", &json!({ "lane": lane.to_string() })));
        } else {
            lines.push(says("It has points: only an empty row moves to another parameter".into()));
        }
        lines.push((MenuItem::Separator, Value::Null));
        let delete = MenuItem::Action {
            id: "automation.remove",
            title: "Delete this row and its points".into(),
            shortcut: None,
            enabled: true,
        };
        lines.push((delete, json!({ "lane": lane.to_string() })));
        lines
    }

    /// The list "Add automation" opens: the track's hidden rows, those with points first,
    /// and "Show all"; then what has no row yet.
    pub(crate) fn auto_add_lines(&self, track: TrackId) -> Vec<(MenuItem, Value)> {
        let Some(found) = self.session.project().track(track) else { return Vec::new() };
        let says = |title: String| (MenuItem::Action { id: NOTE, title, shortcut: None, enabled: false }, Value::Null);
        let name = &found.props.name;
        let hidden = &self.session.view().auto_hidden;
        let mut rows: Vec<&AutoLane> = found.automation.lanes.iter().filter(|l| hidden.contains(&l.id)).collect();
        rows.sort_by_key(|l| l.points.is_empty());
        let mut lines = Vec::new();
        if !rows.is_empty() {
            lines.push(says(format!("{name} · hidden")));
            for lane in rows {
                let show = MenuItem::Action { id: "automation.show", title: lane.name.clone(), shortcut: None, enabled: true };
                lines.push((show, json!({ "lane": lane.id.to_string() })));
            }
            let all = MenuItem::Action { id: "automation.show", title: "Show all".into(), shortcut: None, enabled: true };
            lines.push((all, json!({ "track": track.to_string() })));
            lines.push((MenuItem::Separator, Value::Null));
        }
        lines.push(says(format!("{name} · add automation")));
        let choices = self.automation_choices_of(&[track].into());
        if choices.is_empty() {
            lines.push(says("Everything is automated".into()));
        }
        lines.extend(self.target_lines(choices, "automation.add", &json!({ "track": track.to_string() })));
        lines
    }

    /// The ground of a row under a track's own, its upper line, and the bars at its left:
    /// its track's, faint, and those of the folders above that are edited as one.
    pub(crate) fn draw_sub_head(&self, head_clip: &egui::Painter, head: Rect, of: (TrackId, usize, [u8; 3]), panel: f32) {
        let (track, depth, colour) = of;
        let ground = self.theme.lane.lerp_to_gamma(self.theme.panel, panel);
        head_clip.rect_filled(head, 0.0, ground);
        head_clip.line_segment([head.left_top(), head.right_top()], Stroke::new(1.0, self.theme.line));
        let (y0, y1) = (head.top(), head.bottom() + 1.0);
        self.draw_group_mark(head_clip, head.left(), track, depth, (y0, y1));
        let x = super::header::bar_x(head.left(), depth);
        let bar = Rect::from_min_max(pos2(x, y0), pos2(x + super::header::BAR_W, y1 - 1.0));
        head_clip.rect_filled(bar, 0.0, tint(colour, 1.0, self.theme.bg).gamma_multiply(0.45));
    }

    /// The header of an automation row.
    pub(super) fn draw_auto_head(&self, d: &Paint, t: &TrackRow, row: &AutoRowLayout, lane: &AutoLane, mode: AutoMode) {
        self.draw_sub_head(&d.head_clip, row.head, (t.track.id, t.depth, t.colour), 0.6);
        let head = &d.head_clip.with_clip_rect(row.head.intersect(d.head_clip.clip_rect()));
        // The pointer lifts a button only while nothing is held.
        let pointer = d.f.hover.filter(|_| matches!(self.press, Press::None));
        let state = |r: Rect| State::at(r, pointer, d.f.down);
        let read = mode.reads() && !lane.bypass;
        let dot = match (row.frozen, lane.bypass) {
            (true, _) => button::RowDot::Frozen,
            (false, true) => button::RowDot::Bypassed,
            (false, false) => button::RowDot::On,
        };
        button::row_dot(head, &self.theme, row.dot.center(), dot, state(row.dot));

        // The name, on as many lines as the row has room for, and the triangle on the first.
        let lit = !row.frozen && pointer.is_some_and(|p| row.name.contains(p));
        let ink = if lit { self.theme.text } else { self.theme.dim };
        let lines = value::wrapped(head, &lane.name, row.name.width() - MARK, row.lines);
        let mut first = row.name.left();
        for (n, line) in lines.iter().enumerate() {
            let at = pos2(row.name.left(), row.name.top() + (n as f32 + 0.5) * value::WRAP_LINE);
            let drawn = head.text(at, Align2::LEFT_CENTER, line, FontId::proportional(value::WRAP_FONT), ink);
            if n == 0 {
                first = drawn.right();
            }
        }
        let mark = pos2(first + 3.0 + 6.0, row.name.top() + value::WRAP_LINE * 0.5 + 0.5);
        button::row_mark(head, mark, if lit { self.theme.text } else { self.theme.faint });
        // A controller the track's items have events of too: both are sent.
        if let Some(kind) = lane.target.control()
            && self.items_have(row.track, kind)
            && lines.len() == 1
        {
            let at = pos2(mark.x + 12.0, row.name.top() + value::WRAP_LINE * 0.5);
            let note = head.with_clip_rect(row.name.intersect(head.clip_rect()));
            note.text(at, Align2::LEFT_CENTER, "also in items", FontId::proportional(10.0), self.theme.faint);
        }

        match row.frozen {
            true => button::frozen_mark(head, &self.theme, row.write),
            false => {
                let lit = mode.writes() && !lane.bypass;
                let look = self.theme.letter_button(state(row.write), lit.then_some(self.theme.arm_fill));
                button::letter(head, row.write, "W", look);
            }
        }
        // The cross shows while the pointer is on the row.
        if pointer.is_some_and(|p| row.head.contains(p) || row.rect.contains(p)) {
            button::row_cross(head, &self.theme, row.hide, state(row.hide));
        }

        let owner = AutoOwner::Track(row.track);
        // With points of the row selected, their value stands in for the one at the playhead.
        let chosen = self.auto_selected(lane.id).first().and_then(|n| lane.points.get(*n)).map(|q| q.v);
        let shown = chosen.or(self.shown_value(owner, &lane.target));
        let held = matches!(self.press, Press::AutoValue { lane: id, .. } if id == lane.id);
        let look = match (row.frozen, read) {
            (true, _) => value::Bar::Frozen,
            (false, true) => value::Bar::Read,
            (false, false) => value::Bar::Quiet,
        };
        let bar_state = if held { State::Press } else { state(row.bar.expand2(vec2(0.0, 4.0))) };
        let colour = tint(t.colour, 1.0, self.theme.bg);
        value::bar(head, &self.theme, row.bar, shown.map_or(0.0, |v| lane.position(v)), colour, look, bar_state);
        let typing = self.autos.typing.as_ref().filter(|(id, _)| *id == lane.id).map(|(_, field)| field);
        let tall = row.head.height() + 1.0 >= value::BAR_TEXT_FROM;
        match (typing, chosen, self.selected_value(lane.id)) {
            (Some(field), ..) => {
                let rect = self.auto_typing_rect(row);
                let font = FontId::monospace(value::BAR_FONT);
                value::typing(head, &self.theme, rect, field, pos2(rect.left() + 4.0, rect.center().y), font);
            }
            (None, Some(_), Some((text, differ))) if tall => {
                // In the accent, underlined with dots: a click types it. How many before it.
                let text = if differ { format!("{text} …") } else { text };
                let font = FontId::monospace(value::BAR_FONT);
                let drawn = head.text(row.value.right_top(), Align2::RIGHT_TOP, &text, font.clone(), self.theme.accent);
                let mut x = drawn.left();
                while x < drawn.right() {
                    head.circle_filled(pos2(x + 0.5, drawn.bottom() + 0.5), 0.5, self.theme.accent);
                    x += 3.0;
                }
                let n = self.auto_selected(lane.id).len();
                let count = if n == 1 { "1 pt".to_string() } else { format!("{n} pts") };
                head.text(pos2(drawn.left() - 6.0, drawn.top()), Align2::RIGHT_TOP, count, font, self.theme.faint);
            }
            (None, _, _) => {
                if let (Some(v), true) = (shown, tall) {
                    let text = self.auto_text(lane, v);
                    value::bar_text(head, &self.theme, row.value.right_top(), &text, look, self.writing(lane.id));
                }
            }
        }
        if matches!(self.press, Press::None) {
            self.auto_head_tips(&d.f.pointer, row, lane, mode);
        }
    }

    /// Each control of a row's header says what it does after a rest.
    fn auto_head_tips(&self, pointer: &crate::pointer::Pointer, row: &AutoRowLayout, lane: &AutoLane, mode: AutoMode) {
        const FROZEN: &str = "Frozen: this row is baked into the render. Unfreeze to change it";
        if row.frozen {
            // Inside a frozen folder it is the folder that is unfrozen.
            let says = match self.frozen_in(row.track) {
                Some(folder) => format!("Frozen with {folder}: this row is baked into the render. Unfreeze it there"),
                None => FROZEN.into(),
            };
            for rect in [row.dot, row.name, row.write, row.bar.expand2(vec2(0.0, 4.0))] {
                self.tip(pointer, rect, says.clone(), "");
            }
        } else {
            let dot = if lane.bypass { "Switch this row on" } else { "Bypass this row: the parameter stays where it is" };
            self.tip(pointer, row.dot, dot, "automation.toggle_bypass");
            self.tip(pointer, row.name, format!("{}: choose the parameter", lane.name), "");
            let write = match mode.writes() {
                true => format!("The track writes ({}): back to read", mode.name()),
                false => "Write: set the track to touch, for all its rows".to_string(),
            };
            self.tip(pointer, row.write, write, "automation.set_mode");
            let says = match self.auto_selected(lane.id).len() {
                0 => "Drag: the value at the playhead".to_string(),
                1 => "Click: type the selected point's value · drag: the value at the playhead".to_string(),
                n => format!(
                    "Click: type the value of the {n} selected points, the others move with the first · drag: the value at the playhead"
                ),
            };
            self.tip(pointer, row.bar.expand2(vec2(0.0, 4.0)), says, "");
            if !self.auto_selected(lane.id).is_empty() {
                self.tip(pointer, row.value, "Click: type the value of the selected points", "");
            }
        }
        self.tip(pointer, row.hide, "Hide this row", "automation.hide");
    }

    /// The row where automation is added, under a track's automation rows.
    pub(super) fn draw_auto_add(&self, d: &Paint, t: &TrackRow) {
        let Some(row) = self.auto_add_layout(d.f.lanes, t.place) else { return };
        if row.head.bottom() < d.f.lanes.top() || row.head.top() > d.f.lanes.bottom() {
            return;
        }
        self.draw_sub_head(&d.head_clip, row.head, (t.track.id, t.depth, t.colour), 0.6);
        d.lane_clip.line_segment([row.rect.left_top(), row.rect.right_top()], Stroke::new(1.0, self.theme.line));
        let head = &d.head_clip.with_clip_rect(row.head.intersect(d.head_clip.clip_rect()));
        let pointer = d.f.hover.filter(|_| matches!(self.press, Press::None));
        let open = self.context_target() == Some(Target::AutoAdd(row.track));
        let state = if open { State::Hover } else { State::at(row.add, pointer, d.f.down) };
        button::words(head, &self.theme, row.add, "+ Add automation", state);
        if let Some(show) = row.show_all {
            let state = if row.hidden == 0 { State::NotNow } else { State::at(show, pointer, d.f.down) };
            // Its right end keeps its place whatever the fonts make of its width.
            let text = row.show_text();
            let w = button::words_width(head, &text);
            let drawn = Rect::from_min_max(pos2(show.right() - w, show.top()), show.max);
            button::words(head, &self.theme, drawn, &text, state);
            if matches!(self.press, Press::None) {
                let says = match row.hidden {
                    0 => "Every row with points is showing",
                    _ => "Show every hidden row of this track",
                };
                self.tip(&d.f.pointer, show, says, "");
            }
        }
    }
}

/// The colour of a row's curve: the track's while the row is read, weak while it is not,
/// grey on a frozen row.
pub(super) fn curve_colour(app: &App, t: &TrackRow, read: bool, frozen: bool) -> egui::Color32 {
    match (frozen, read) {
        (true, _) => app.theme.faint,
        (false, true) => tint(t.colour, 0.9, app.theme.lane),
        (false, false) => tint(t.colour, 0.35, app.theme.lane),
    }
}
