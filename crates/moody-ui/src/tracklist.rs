//! The track list in the left zone (the design page's `hiding`): the whole tree of tracks,
//! hidden ones included, a place to see what is hidden and click it back. Each row has one
//! eye, the existing hide; the visibility sets are chips at its top. The state and the
//! actions are moody-core's (`visibility.rs`), so the timeline, the mixer and the foot under
//! the headers show the same tracks. `⌃T` and the second button at the top bar's left edge
//! show it in place of the inspector, or close the zone.

use crate::app::App;
use crate::field::{TextField, Typed};
use crate::gestures::Kind;
use crate::gestures::tracklist as places;
use crate::kit::{Icon, State};
use crate::pointer::Part;
use crate::scroll::Axis;
use crate::timeline::EdgeScroll;
use crate::timeline::header::{DropShown, HeaderDrop};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::{SetId, TrackId};
use serde_json::json;
use std::collections::BTreeSet;

pub(crate) const COMMAND: &str = "view.toggle_track_list";

const TITLE_H: f32 = 36.0;
/// A chip is the kit's word button, as high as a panel's.
const CHIP_H: f32 = crate::panel::BUTTON_H;
const CHIP_GAP: f32 = 4.0;
const HEAD_H: f32 = 24.0;
const ROW_H: f32 = 24.0;
/// Room left and right of the chips and rows.
const PAD: f32 = 8.0;
/// How far a track inside a folder is set in, a step a level.
const INDENT: f32 = 14.0;
const EYE: egui::Vec2 = vec2(22.0, 20.0);
const CHIP_FONT: f32 = crate::kit::button::TEXT_BUTTON_FONT;
/// The colour bar before a name: as wide as a header's, and square as it is.
const BAR: egui::Vec2 = vec2(4.0, 14.0);
const FIELD_H: f32 = 24.0;

pub(crate) struct TrackList {
    /// Where the zone was drawn last frame.
    rect: Rect,
    scroll: f32,
    hover: Option<Pos2>,
    /// The button is down since a press in the list: what is under the pointer is pressed.
    down: bool,
    /// How wide each chip's text was drawn, by its text: the layout has no fonts to ask.
    widths: Vec<(String, f32)>,
    /// What the rows are narrowed to: the tracks whose name has it, and the folders above
    /// them. Not kept with the view.
    pub(crate) filter: TextField,
    /// The filter has the window's keys.
    pub(crate) filtering: bool,
    /// A row held since its press, until it is let go: a drag moves its track.
    pub(crate) held: Option<RowHeld>,
    /// The row last clicked plain, and when: a second press soon after renames its track.
    clicked: Option<(TrackId, f64)>,
}

/// A row held since its press.
pub(crate) struct RowHeld {
    track: TrackId,
    at: Pos2,
    moved: bool,
    /// The second press of a double click: let go, it edits the name.
    rename: bool,
    /// Where the tracks would go if let go now.
    drop: Option<HeaderDrop>,
    /// The drag scrolling the list at the zone's top and bottom.
    edge: EdgeScroll,
}

/// How far a held row goes before it is a drag; how soon a second press renames.
const DRAG_START: f32 = 4.0;
const DOUBLE: f64 = 0.5;

impl Default for TrackList {
    fn default() -> Self {
        TrackList {
            rect: Rect::NOTHING,
            scroll: 0.0,
            hover: None,
            down: false,
            widths: Vec::new(),
            filter: TextField::default(),
            filtering: false,
            held: None,
            clicked: None,
        }
    }
}

/// A chip at the top of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackListChip {
    /// Shows all tracks.
    All,
    /// Shows a visibility set.
    Set(SetId),
    /// Saves a set of the selected tracks.
    Save,
}

/// A track's row: its colour, its name set in by its depth, and its eye.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackListRow {
    pub track: TrackId,
    pub rect: Rect,
    pub eye: Rect,
    pub depth: usize,
    /// Whether the track is in sight: neither it nor a folder above it is hidden.
    pub shown: bool,
}

/// Where the parts of the track list are, scrolled as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackListLayout {
    /// The whole zone.
    pub rect: Rect,
    /// "Tracks" and how many there are and are hidden.
    pub title: Rect,
    /// The chips with the text each says.
    pub chips: Vec<(TrackListChip, String, Rect)>,
    /// The field that narrows the rows to the tracks whose name has what is typed.
    pub filter: Rect,
    /// The line over the global lanes, and a row for each with its eye, shown or not.
    pub lanes_heading: Rect,
    pub lanes: Vec<(crate::lanes::GlobalLane, Rect, Rect)>,
    /// The line over the rows: "Track", and the eye's column.
    pub heading: Rect,
    /// A row for every track of the project, in the order of the tree; while the filter
    /// has text, for those whose name has it and the folders above them.
    pub rows: Vec<TrackListRow>,
    /// Under them the master and the monitor by their ids (`visibility::ENDS`), each with its
    /// eye, shown or not; the filter narrows them as it does the tracks.
    pub ends: Vec<(&'static str, Rect, Rect)>,
    /// Where what it shows ends, unscrolled: more than the zone's height when it scrolls.
    pub height: f32,
}

impl App {
    /// The chips and what each says: All, a chip per set (the one last shown says when what
    /// is shown has changed since), and + to save one.
    fn track_list_chips(&self) -> Vec<(TrackListChip, String)> {
        let project = self.session.project();
        let status = self.session.view().set_status(project);
        let mut chips = vec![(TrackListChip::All, "All".to_string())];
        for set in &project.props.sets {
            let changed = status.is_some_and(|(shown, same)| shown.id == set.id && !same);
            let text = if changed { format!("{} · changed", set.name) } else { set.name.clone() };
            chips.push((TrackListChip::Set(set.id), text));
        }
        chips.push((TrackListChip::Save, "+".to_string()));
        chips
    }

    /// Whether a chip is lit: All while no set is chosen and nothing is hidden, a set while
    /// it is the one last shown.
    fn chip_lit(&self, chip: TrackListChip) -> bool {
        let project = self.session.project();
        let view = self.session.view();
        match chip {
            TrackListChip::All => {
                view.set_status(project).is_none() && view.hidden_tracks(project).is_empty() && view.hidden_ends() == 0
            }
            TrackListChip::Set(id) => view.set_status(project).is_some_and(|(set, _)| set.id == id),
            TrackListChip::Save => false,
        }
    }

    /// Where the track list's parts are; none while it is not shown.
    pub fn track_list_layout(&self) -> Option<TrackListLayout> {
        if self.inspector.shows != Some(crate::inspector::Left::Tracks) {
            return None;
        }
        let rect = self.track_list.rect;
        let top = rect.top() - self.track_list.scroll;
        let title = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), TITLE_H));
        // The chips run on as words do, onto a new line where one would not fit.
        let width = |text: &str| {
            let drawn = self.track_list.widths.iter().find(|(t, _)| t == text).map(|(_, w)| *w);
            drawn.unwrap_or(text.chars().count() as f32 * 6.5) + 16.0
        };
        let (left, right) = (rect.left() + PAD, rect.right() - PAD);
        let (mut x, mut y) = (left, title.bottom());
        let mut chips = Vec::new();
        for (chip, text) in self.track_list_chips() {
            let w = width(&text).min(right - left);
            if x > left && x + w > right {
                (x, y) = (left, y + CHIP_H + CHIP_GAP);
            }
            chips.push((chip, text, Rect::from_min_size(pos2(x, y), vec2(w, CHIP_H))));
            x += w + CHIP_GAP;
        }
        let filter = Rect::from_min_max(pos2(left, y + CHIP_H + PAD), pos2(right, y + CHIP_H + PAD + FIELD_H));
        let lanes_heading = Rect::from_min_size(pos2(rect.left(), filter.bottom() + PAD), vec2(rect.width(), HEAD_H));
        let lane_row = |n: usize| {
            Rect::from_min_size(pos2(rect.left(), lanes_heading.bottom() + n as f32 * ROW_H), vec2(rect.width(), ROW_H))
        };
        let eye_of = |row: Rect| Rect::from_center_size(pos2(right - EYE.x * 0.5, row.center().y), EYE);
        let lanes: Vec<_> = (crate::lanes::GlobalLane::ALL.into_iter().enumerate())
            .map(|(n, lane)| (lane, lane_row(n), eye_of(lane_row(n))))
            .collect();
        let heading = Rect::from_min_size(pos2(rect.left(), lane_row(lanes.len()).top()), vec2(rect.width(), HEAD_H));
        let project = self.session.project();
        let out: BTreeSet<TrackId> = self.session.view().hidden_tracks(project).iter().map(|t| t.id).collect();
        let mut y = heading.bottom();
        let mut rows = Vec::new();
        let flat = project.tracks_flat();
        let kept = filtered(&flat, self.track_list.filter.text());
        for (track, depth) in flat.into_iter().zip(kept).filter(|(_, kept)| *kept).map(|(t, _)| t) {
            let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW_H));
            let eye = Rect::from_center_size(pos2(right - EYE.x * 0.5, row.center().y), EYE);
            rows.push(TrackListRow { track: track.id, rect: row, eye, depth, shown: !out.contains(&track.id) });
            y += ROW_H;
        }
        let typed = self.track_list.filter.text().trim().to_lowercase();
        let mut ends = Vec::new();
        for (id, _) in crate::visibility::ENDS.into_iter().filter(|(id, _)| id.contains(&typed)) {
            let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW_H));
            ends.push((id, row, eye_of(row)));
            y += ROW_H;
        }
        // Room to say that nothing has the filter's text.
        if rows.is_empty() && ends.is_empty() && !self.track_list.filter.is_empty() {
            y += ROW_H;
        }
        Some(TrackListLayout { rect, title, chips, filter, lanes_heading, lanes, heading, rows, ends, height: y + PAD - top })
    }

    /// The left zone, while the track list is shown: takes its pointer and draws it.
    pub(crate) fn track_list_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        self.track_list.rect = rect;
        let pointer = self.pointer_in(Part::Left, rect);
        (self.track_list.hover, self.track_list.down) = (pointer.over, pointer.down);
        let painter = ui.painter();
        self.track_list.widths = (self.track_list_chips().into_iter())
            .map(|(_, text)| {
                let w = painter.layout_no_wrap(text.clone(), FontId::proportional(CHIP_FONT), self.theme.text).size().x;
                (text, w)
            })
            .collect();
        let wheel = crate::scroll::wheel(&self.turned(&pointer)).y;
        if wheel != 0.0 {
            self.did(places::ANYWHERE, Kind::Wheel);
            let most = self.track_list_layout().map_or(0.0, |l| (l.height - rect.height()).max(0.0));
            self.track_list.scroll = (self.track_list.scroll - wheel).clamp(0.0, most);
        }
        // What it shows may have shrunk under the scroll: tracks deleted, a set less.
        let most = self.track_list_layout().map_or(0.0, |l| (l.height - rect.height()).max(0.0));
        self.track_list.scroll = self.track_list.scroll.min(most);
        self.scroll_held_row(ui, &pointer, most);
        let Some(layout) = self.track_list_layout() else { return };
        // A press anywhere but in the filter leaves it, keeping what was typed.
        if pointer.pressed && self.track_list.filtering && !pointer.press().is_some_and(|p| layout.filter.contains(p)) {
            self.track_list.filtering = false;
        }
        if let Some(held) = self.track_list.held.take() {
            self.hold_row(held, &pointer, &layout);
        } else if let Some(p) = pointer.over.filter(|_| pointer.secondary) {
            self.right_on_row(&layout, p);
        }
        if let Some(p) = pointer.press() {
            self.track_list_press(&layout, p, pointer.mods, pointer.now);
        }
        // Drawn as the press left it: a hidden track's row says so at once.
        let Some(layout) = self.track_list_layout() else { return };
        self.draw_track_list(ui, &layout);
    }

    /// A row dragged near or past the zone's top or bottom scrolls the list that way, as a
    /// header's drag does the timeline: down as far as `most`, up to the first row and not on
    /// to the chips above it.
    fn scroll_held_row(&mut self, ui: &egui::Ui, pointer: &crate::pointer::Pointer, most: f32) {
        let Some(layout) = self.track_list_layout() else { return };
        let list = &mut self.track_list;
        let Some(held) = list.held.as_mut().filter(|held| held.moved && pointer.down) else { return };
        let (least, scroll) = ((layout.heading.top() - layout.title.top()).min(most), list.scroll);
        let open =
            |v: egui::Vec2| vec2(0.0, if (v.y < 0.0 && scroll > least) || (v.y > 0.0 && scroll < most) { v.y } else { 0.0 });
        let Some((v, dt)) = held.edge.step(layout.rect, pointer.hover, pointer.now, false, true, open) else { return };
        // It goes on while the pointer rests there, with no events to wake it.
        ui.ctx().request_repaint();
        list.scroll = (scroll + v.y * dt).clamp(least.min(scroll), most);
    }

    /// A held row, each frame until it is let go: dragged, its track (or all the selected
    /// tracks, when it is one of them) goes where the header's drag would put them.
    fn hold_row(&mut self, mut held: RowHeld, pointer: &crate::pointer::Pointer, layout: &TrackListLayout) {
        let p = pointer.hover.unwrap_or(held.at);
        held.moved |= (p - held.at).length() > DRAG_START;
        if held.moved {
            // Past the zone's top or bottom is the row in sight there, not one scrolled away.
            let p = pos2(p.x, p.y.clamp(layout.rect.top(), layout.rect.bottom()));
            let rows: Vec<(TrackId, usize)> = layout.rows.iter().map(|row| (row.track, row.depth)).collect();
            let at = layout.rows.iter().position(|row| p.y < row.rect.bottom()).map(|n| {
                let r = layout.rows[n].rect;
                (n, ((p.y - r.top()) / r.height()).clamp(0.0, 1.0))
            });
            // Above the first row is before it.
            let at = if layout.rows.first().is_some_and(|row| p.y < row.rect.top()) { Some((0, 0.0)) } else { at };
            let dragged = self.dragged_tracks(held.track);
            // A folder's tracks are listed under it, folded or not.
            held.drop = self.track_drop(&rows, at, &dragged, &|_| true);
        }
        if pointer.down {
            self.track_list.held = Some(held);
            return;
        }
        if pointer.released && held.rename && !held.moved {
            // At the release, so that the press that started it does not end it.
            let track = held.track;
            let text = self.session.project().track(track).map(|t| t.props.name.clone());
            self.rename = text.map(|text| crate::app::Rename {
                track,
                text: TextField::selected(text),
                lane: None,
                control: None,
                drum: None,
            });
        } else if pointer.released && held.moved {
            self.does(Kind::Drag);
            if let Some(drop) = held.drop {
                let parent = drop.parent.map(|id| id.to_string()).unwrap_or_default();
                self.act("track.move_to", json!({ "parent": parent, "index": drop.index }));
            }
        }
    }

    /// A right press on a shown row: the track's menu, as on its header, the track selected
    /// alone first when it was not selected.
    fn right_on_row(&mut self, layout: &TrackListLayout, p: Pos2) {
        if let Some((id, _, _)) = layout.ends.iter().find(|(_, row, eye)| row.contains(p) && !eye.contains(p)) {
            self.did(places::END_ROW, Kind::Right);
            let target = if *id == "monitor" { crate::context::Target::Monitor } else { crate::context::Target::Master };
            return self.open_context_on(p, target);
        }
        let Some(row) = layout.rows.iter().find(|row| row.rect.contains(p) && !row.eye.contains(p) && row.shown) else { return };
        self.did(places::ROW, Kind::Right);
        if !self.session.view().selection.tracks.contains(&row.track) {
            self.session.view_mut().selection.tracks = [row.track].into();
            self.track_anchor = Some(row.track);
        }
        self.open_context_on(p, crate::context::Target::TrackHeader);
    }

    fn track_list_press(&mut self, layout: &TrackListLayout, p: Pos2, mods: egui::Modifiers, now: f64) {
        if let Some(row) = layout.rows.iter().find(|row| row.eye.contains(p)) {
            self.did(places::EYE, Kind::Click);
            self.act("track.toggle_hidden", json!({ "track": row.track.to_string(), "only": mods.alt }));
        } else if let Some((chip, _, _)) = layout.chips.iter().find(|(_, _, r)| r.contains(p)) {
            match chip {
                TrackListChip::All => {
                    self.did(places::ALL, Kind::Click);
                    // Already all: nothing to do, and nothing to say.
                    if self.session.enabled("track.show_all") {
                        self.act("track.show_all", json!({}));
                    }
                }
                TrackListChip::Set(id) => {
                    self.did(places::SET, Kind::Click);
                    self.act("set.recall", json!({ "set": id.to_string() }));
                }
                TrackListChip::Save => {
                    self.did(places::SAVE, Kind::Click);
                    match self.session.enabled("set.save") {
                        true => self.act("set.save", json!({})),
                        false => self.message = "select the tracks to save as a set".into(),
                    }
                }
            }
        } else if let Some((lane, _, _)) = layout.lanes.iter().find(|(_, _, eye)| eye.contains(p)) {
            self.did(places::LANE_EYE, Kind::Click);
            self.toggle_lane(*lane);
        } else if let Some((id, _, _)) = layout.ends.iter().find(|(_, _, eye)| eye.contains(p)) {
            self.did(places::END_EYE, Kind::Click);
            self.act("track.toggle_hidden", json!({ "track": id, "only": false }));
        } else if layout.ends.iter().any(|(_, row, _)| row.contains(p)) {
            self.press_on(places::END_ROW);
        } else if layout.filter.contains(p) {
            self.did(places::FILTER, Kind::Click);
            self.track_list.filtering = true;
        } else if let Some(n) = layout.rows.iter().position(|row| row.rect.contains(p)) {
            self.press_row(layout, n, p, mods, now);
        } else {
            self.press_on(places::REST);
        }
    }

    /// A press on a row but its eye selects its track as a press on its header does: alone,
    /// toggled with `⌘`, or from the anchor with `⇧`. A hidden track is not selected: what is
    /// out of sight never is.
    fn press_row(&mut self, layout: &TrackListLayout, n: usize, p: Pos2, mods: egui::Modifiers, now: f64) {
        let row = &layout.rows[n];
        if !row.shown {
            return self.press_on(places::HIDDEN_ROW);
        }
        let track = row.track;
        // A second plain press on the same row soon after the first edits its name.
        let plain = !mods.command && !mods.shift && !mods.alt;
        if self.track_list.clicked.take().is_some_and(|(last, at)| plain && last == track && now - at < DOUBLE) {
            self.did(places::ROW, Kind::Double);
            self.track_list.held =
                Some(RowHeld { track, at: p, moved: false, rename: true, drop: None, edge: EdgeScroll::pressed_at(p) });
            return;
        }
        self.did(places::ROW, Kind::Click);
        if plain {
            self.track_list.clicked = Some((track, now));
        }
        self.track_list.held =
            Some(RowHeld { track, at: p, moved: false, rename: false, drop: None, edge: EdgeScroll::pressed_at(p) });
        if mods.command {
            let tracks = &mut self.session.view_mut().selection.tracks;
            if !tracks.remove(&track) {
                tracks.insert(track);
            }
            self.track_anchor = Some(track);
        } else if mods.shift {
            // The shown rows from the anchor to this one, in the list's order.
            let shown: Vec<TrackId> = layout.rows.iter().filter(|r| r.shown).map(|r| r.track).collect();
            let at = shown.iter().position(|id| *id == track).unwrap_or(0);
            let from = self.track_anchor.and_then(|a| shown.iter().position(|id| *id == a)).unwrap_or(at);
            self.session.view_mut().selection.tracks.extend(&shown[from.min(at)..=from.max(at)]);
        } else {
            self.session.view_mut().selection.tracks = [track].into();
            self.track_anchor = Some(track);
        }
        // What was selected here is brought into sight in the timeline: its own row and the
        // rows under it. A track inside a folded folder has no row there, and the folder
        // stays folded.
        if self.session.view().selection.tracks.contains(&track)
            && let Some(row) = self.track_rows().into_iter().find(|row| row.track == track)
        {
            self.reveal_row(row.top, row.total());
        }
    }

    /// While the filter has the keys, all typing goes to it and no key binding runs:
    /// Return leaves it keeping the text, Escape empties it and leaves it.
    pub(crate) fn track_list_filter_input(&mut self, events: &[egui::Event]) {
        for event in events {
            match self.track_list.filter.feed(event) {
                Typed::Edited => self.track_list.scroll = 0.0,
                Typed::Enter => self.track_list.filtering = false,
                Typed::Escape => {
                    self.track_list.filter = TextField::default();
                    self.track_list.filtering = false;
                }
                Typed::Nothing => {}
            }
        }
    }

    /// What the track list's filter holds, and whether it has the keys.
    pub fn track_list_filter(&self) -> (&str, bool) {
        (self.track_list.filter.text(), self.track_list.filtering)
    }

    fn draw_track_list(&self, ui: &egui::Ui, layout: &TrackListLayout) {
        let t = &self.theme;
        let rect = layout.rect;
        ui.painter().rect_filled(rect, 0.0, t.panel);
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, t.line));
        let painter = crate::scroll::view(ui.painter(), rect.with_max_x(rect.right() - 1.0), Axis::Down);
        let over = |r: Rect| self.track_list.hover.is_some_and(|p| r.contains(p));
        // The title: what it is, and how many tracks there are and are hidden.
        let project = self.session.project();
        let mid = layout.title.center().y;
        painter.text(pos2(rect.left() + 10.0, mid), Align2::LEFT_CENTER, "Tracks", FontId::proportional(14.0), t.text);
        // Of all tracks, whatever the filter leaves.
        let hidden = self.session.view().hidden_tracks(project).len();
        let count = match (project.tracks_flat().len(), hidden) {
            (1, 0) => "1 track".to_string(),
            (n, 0) => format!("{n} tracks"),
            (n, h) => format!("{n} tracks · {h} hidden"),
        };
        painter.text(pos2(rect.right() - 10.0, mid), Align2::RIGHT_CENTER, count, FontId::proportional(11.0), t.faint);
        // The chips: the kit's word buttons, the one last shown lit. A row held is no press
        // on what it is dragged over.
        let down = self.track_list.down && self.track_list.held.is_none();
        let state = |r: Rect| State::at(r, self.track_list.hover, down);
        for (chip, text, r) in &layout.chips {
            crate::kit::button::text(&painter, t, *r, text, state(*r), self.chip_lit(*chip));
        }
        // The filter: a dim line under the pointer, the accent's and a caret while it has
        // the keys.
        let (field, typing) = (layout.filter, self.track_list.filtering);
        let at = pos2(field.left() + 8.0, field.center().y);
        let clip = painter.with_clip_rect(rect);
        let filter = (&self.track_list.filter, typing);
        let text = (at, FontId::proportional(12.0));
        crate::kit::value::filter_at(&clip, t, field, crate::kit::value::LIST_R, filter, state(field), "Filter tracks", text);
        // The headings, over the global lanes and over the tracks with the eye's column.
        let small = FontId::proportional(10.0);
        let eye_x = rect.right() - PAD - EYE.x * 0.5;
        for (head, says) in [(layout.lanes_heading, "GLOBAL LANES"), (layout.heading, "TRACK")] {
            painter.hline(head.x_range(), head.top(), Stroke::new(1.0, t.line));
            painter.text(pos2(head.left() + 10.0, head.center().y), Align2::LEFT_CENTER, says, small.clone(), t.faint);
            Icon::Eye.draw(&painter, pos2(eye_x, head.center().y), 12.0, t.faint);
        }
        let head = layout.heading;
        // The global lanes: a quiet bar where a track has its colour, faint while hidden.
        let shown_lanes = self.shown_lanes();
        for (lane, row, eye) in &layout.lanes {
            let shown = shown_lanes.has(*lane);
            let bar = Rect::from_center_size(pos2(row.left() + 12.0, row.center().y), BAR);
            painter.rect_filled(bar, 0.0, if shown { t.dim } else { t.line });
            let ink = if shown { t.text } else { t.faint };
            let at = pos2(bar.right() + 8.0, row.center().y);
            painter.text(at, Align2::LEFT_CENTER, lane.title(), FontId::proportional(12.0), ink);
            crate::kit::button::eye(&painter, t, *eye, 14.0, shown, State::hovered(*eye, self.track_list.hover));
        }
        // The rows: the colour, the name set in by its depth, faint when out of sight, the eye.
        let flat = project.tracks_flat();
        for row in &layout.rows {
            let Some((n, (track, _))) = flat.iter().copied().enumerate().find(|(_, (tr, _))| tr.id == row.track) else {
                continue;
            };
            // Lit as its header is while selected; only what is in sight can be.
            if self.session.view().selection.tracks.contains(&row.track) {
                painter.rect_filled(row.rect, 0.0, t.selected);
            } else if over(row.rect) {
                painter.rect_filled(row.rect, 0.0, t.button);
            }
            let colour = t.track_colour(&flat, n);
            let x = row.rect.left() + 10.0 + INDENT * row.depth as f32;
            let bar = Rect::from_center_size(pos2(x + 2.0, row.rect.center().y), BAR);
            let colour = egui::Color32::from_rgb(colour[0], colour[1], colour[2]);
            painter.rect_filled(bar, 0.0, if row.shown { colour } else { colour.gamma_multiply(0.4) });
            let ink = if row.shown { t.text } else { t.faint };
            let room = row.eye.left() - 6.0 - (bar.right() + 8.0);
            let renaming = self
                .rename
                .as_ref()
                .filter(|r| r.track == row.track && r.lane.is_none() && r.control.is_none() && r.drum.is_none());
            if let Some(rename) = renaming {
                // Typed here and in its header alike: one name, two places to see it.
                let field = Rect::from_min_size(pos2(bar.right() + 4.0, row.rect.center().y - 9.0), vec2(room + 4.0, 18.0));
                let at = pos2(field.left() + 4.0, field.center().y);
                crate::kit::value::typing(&painter, t, field, &rename.text, at, FontId::proportional(12.0));
            } else {
                let name = crate::scroll::fitted(&painter, &track.props.name, FontId::proportional(12.0), ink, room);
                painter.galley(pos2(bar.right() + 8.0, row.rect.center().y - name.size().y * 0.5), name, ink);
            }
            crate::kit::button::eye(&painter, t, row.eye, 14.0, row.shown, State::hovered(row.eye, self.track_list.hover));
        }
        // The master and the monitor, a quiet bar where a track has its colour.
        for (id, row, eye) in &layout.ends {
            let shown = !self.end_hidden(id);
            if over(*row) {
                painter.rect_filled(*row, 0.0, t.button);
            }
            let bar = Rect::from_center_size(pos2(row.left() + 12.0, row.center().y), BAR);
            painter.rect_filled(bar, 0.0, if shown { t.dim } else { t.line });
            let name = crate::visibility::ENDS.iter().find(|(end, _)| end == id).map_or("", |(_, name)| name);
            let ink = if shown { t.text } else { t.faint };
            painter.text(pos2(bar.right() + 8.0, row.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.0), ink);
            crate::kit::button::eye(&painter, t, *eye, 14.0, shown, State::hovered(*eye, self.track_list.hover));
        }
        // Where a dragged row would go: a line between rows, set in to its depth, or the
        // folder it would go into, outlined.
        match self.track_list.held.as_ref().and_then(|held| held.drop.as_ref()).map(|drop| &drop.shown) {
            Some(DropShown::Onto(id)) => {
                if let Some(row) = layout.rows.iter().find(|row| row.track == *id) {
                    painter.rect_stroke(row.rect.shrink(1.0), 3.0, Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
                }
            }
            Some(DropShown::Line { row, below, depth }) => {
                if let Some(row_rect) = layout.rows.get(*row).map(|r| r.rect) {
                    let y = if *below { row_rect.bottom() } else { row_rect.top() };
                    let x0 = row_rect.left() + 6.0 + INDENT * *depth as f32;
                    painter.hline(x0..=row_rect.right() - 4.0, y, Stroke::new(2.0, t.accent));
                }
            }
            None => {}
        }
        if layout.rows.is_empty() && layout.ends.is_empty() && !self.track_list.filter.is_empty() {
            let at = pos2(rect.left() + 10.0, head.bottom() + ROW_H * 0.5);
            let says = format!("No track's name has “{}”", self.track_list.filter.text());
            let galley = crate::scroll::fitted(&painter, &says, FontId::proportional(12.0), t.faint, rect.width() - 20.0);
            painter.galley(pos2(at.x, at.y - galley.size().y * 0.5), galley, t.faint);
        }
        let bottom = layout.title.top() + layout.height;
        painter.hline(rect.x_range(), bottom, Stroke::new(1.0, t.line));
    }
}

/// Which of the tracks in the tree's order (`flat`, with their depths) a filter keeps: those
/// whose name has it, whatever the case, and the folders above them, so the tree still reads.
fn filtered(flat: &[(&moody_model::Track, usize)], filter: &str) -> Vec<bool> {
    let filter = filter.trim().to_lowercase();
    if filter.is_empty() {
        return vec![true; flat.len()];
    }
    let mut kept = vec![false; flat.len()];
    // The folders above the track at hand, by index.
    let mut above: Vec<usize> = Vec::new();
    for (n, (track, depth)) in flat.iter().enumerate() {
        above.truncate(*depth);
        if track.props.name.to_lowercase().contains(&filter) {
            kept[n] = true;
            for folder in &above {
                kept[*folder] = true;
            }
        }
        above.push(n);
    }
    kept
}
