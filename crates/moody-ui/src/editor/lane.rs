//! The lanes under the notes show velocity or one of the item's controllers each (the
//! design page's `editor`, "the lane shows velocity or a controller", steps 1 to 3): a
//! recording keeps the mod wheel, the pedal and the bend that were played, a .mid brings its
//! own, and here they are seen and changed. An event is a dot whose value holds until the
//! next, so the lane fills under each held value: a pedal reads as blocks, a wheel as a
//! staircase. The pitch bend is drawn from its centre line.
//!
//! A lane's name is a menu (`editor.lane`): Velocity, the controllers the item has events
//! of, those the track's device map names, Pitch bend and Pressure, and Other controller…,
//! which asks in the palette; a kind another lane shows is left out. Add a lane below and
//! Remove lane are in it too, and the border over a lane drags its height. Which lanes a
//! track shows, and how high, is kept with the view.
//!
//! A press takes an event (`⇧` or `⌘` adds it or takes it out) and drags the selected in
//! time and value (`⇧` finer in value, `⌘` off the grid); a band from empty space selects.
//! `⌥` is the pencil: from empty space it writes an event at every grid step it passes, at
//! the pointer's height, over what was there; from an event it deletes what it passes. Each is
//! one of the core's `control.*` actions, previewed while it is dragged.

use super::EditorLayout;
use super::press::EdPress;
use crate::app::App;
use crate::context::Target;
use crate::finer::{FINE, Finer};
use crate::gestures::{CMD, Kind, editor as places};
use crate::menu::MenuItem;
use crate::palette::Choice;
use eframe::egui::{Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::{Control, ControlKind, Item, ItemId, PPQ, Project, TrackId};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The actions that choose what a lane shows, add one and remove one.
pub(crate) const LANE: &str = "editor.lane";
pub(crate) const ADD_LANE: &str = "editor.add_lane";
pub(crate) const REMOVE_LANE: &str = "editor.remove_lane";
pub(crate) const RENAME_LANE: &str = "editor.rename_lane";

/// A lane's height, as velocity's has always been, and how far its border drags it.
pub(super) const LANE_H: f32 = 48.0;
pub(super) const LANE_MIN: f32 = 32.0;
pub(super) const LANE_MAX: f32 = 160.0;
/// The rows of the grid that lanes leave, however many there are.
pub(super) const KEPT_ROWS: f32 = 6.0;

/// How far a dot takes a press, points.
const REACH: f32 = 6.0;
/// The room over the highest value, so that its dot is whole.
const TOP_ROOM: f32 = 6.0;

/// What the lane under the notes shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaneShows {
    #[default]
    Velocity,
    Control(ControlKind),
}

impl LaneShows {
    /// As the action takes it: "velocity", "cc74", "bend", "pressure".
    pub fn arg(self) -> String {
        match self {
            LaneShows::Velocity => "velocity".into(),
            LaneShows::Control(ControlKind::Cc(n)) => format!("cc{n}"),
            LaneShows::Control(ControlKind::PitchBend) => "bend".into(),
            LaneShows::Control(ControlKind::Pressure) => "pressure".into(),
            LaneShows::Control(ControlKind::Program { .. }) => "program".into(),
        }
    }

    /// What `arg` wrote, or a name: "cc74", "74", "bend", "Mod wheel".
    pub fn read(text: &str) -> Option<LaneShows> {
        let text = text.trim().to_lowercase();
        let number = text.strip_prefix("cc").unwrap_or(&text).trim();
        Some(match text.as_str() {
            "velocity" => LaneShows::Velocity,
            "bend" | "pitch bend" => LaneShows::Control(ControlKind::PitchBend),
            "pressure" | "aftertouch" => LaneShows::Control(ControlKind::Pressure),
            "program" | "program change" => LaneShows::Control(ControlKind::Program { bank: None }),
            _ => match number.parse::<u8>() {
                Ok(n) if n <= 127 => LaneShows::Control(ControlKind::Cc(n)),
                _ => {
                    let (n, _) = CC_NAMES.iter().find(|(_, name)| name.to_lowercase() == text)?;
                    LaneShows::Control(ControlKind::Cc(*n))
                }
            },
        })
    }
}

/// The names of the controllers most instruments agree on (General MIDI's).
const CC_NAMES: [(u8, &str); 17] = [
    (0, "Bank select"),
    (1, "Mod wheel"),
    (2, "Breath"),
    (4, "Foot controller"),
    (5, "Portamento time"),
    (7, "Volume"),
    (10, "Pan"),
    (11, "Expression"),
    (64, "Sustain"),
    (65, "Portamento"),
    (66, "Sostenuto"),
    (67, "Soft pedal"),
    (71, "Resonance"),
    (72, "Release"),
    (73, "Attack"),
    (74, "Brightness"),
    (91, "Reverb send"),
];

/// A controller event's value being typed beside its dot: the item, the event's kind and
/// its place among the item's events.
pub(crate) struct ValueTyping {
    pub item: ItemId,
    pub kind: ControlKind,
    pub event: usize,
    pub text: crate::field::TextField,
}

/// The box a value is typed in beside the dot at `at`, inside `lane`.
fn typing_rect(lane: Rect, at: Pos2) -> Rect {
    let size = vec2(48.0, 18.0);
    let x = (at.x + 8.0).min(lane.right() - size.x - 2.0).max(lane.left() + 2.0);
    let y = (at.y - size.y / 2.0).clamp(lane.top() + 1.0, (lane.bottom() - size.y - 1.0).max(lane.top() + 1.0));
    Rect::from_min_size(pos2(x, y), size)
}

/// A lane under the notes as a track keeps it: what it shows and how high it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub shows: LaneShows,
    pub h: f32,
}

impl Default for Lane {
    fn default() -> Self {
        Lane { shows: LaneShows::Velocity, h: LANE_H }
    }
}

/// The kinds a lane added shows first, when the item has no events it does not show.
const ADDED: [ControlKind; 5] =
    [ControlKind::Cc(1), ControlKind::Cc(11), ControlKind::Cc(64), ControlKind::PitchBend, ControlKind::Pressure];

/// What a controller is called where it has no name of its own, and its number under it
/// when the name is not the number: ("Mod wheel", "CC 1"), ("CC 20", "").
fn kind_names(kind: ControlKind) -> (String, String) {
    match kind {
        ControlKind::Cc(n) => match CC_NAMES.iter().find(|(m, _)| *m == n) {
            Some((_, name)) => (name.to_string(), format!("CC {n}")),
            None => (format!("CC {n}"), String::new()),
        },
        ControlKind::PitchBend => ("Pitch bend".into(), String::new()),
        ControlKind::Pressure => ("Pressure".into(), String::new()),
        ControlKind::Program { .. } => ("Program".into(), String::new()),
    }
}

/// The lanes as the view keeps them: per track, what each shows and how high. A track
/// that is gone, or a lane that cannot be read, is left out.
pub(crate) fn lanes_from_view(kept: &BTreeMap<TrackId, Vec<(String, f64)>>, project: &Project) -> HashMap<TrackId, Vec<Lane>> {
    let lane =
        |(shows, h): &(String, f64)| Some(Lane { shows: LaneShows::read(shows)?, h: (*h as f32).clamp(LANE_MIN, LANE_MAX) });
    let lanes = |list: &Vec<(String, f64)>| Some(list.iter().filter_map(lane).collect::<Vec<_>>()).filter(|l| !l.is_empty());
    kept.iter().filter(|(id, _)| project.track(**id).is_some()).filter_map(|(id, list)| Some((*id, lanes(list)?))).collect()
}

pub(crate) fn lanes_for_view(lanes: &HashMap<TrackId, Vec<Lane>>, project: &Project) -> BTreeMap<TrackId, Vec<(String, f64)>> {
    let kept = |list: &Vec<Lane>| list.iter().map(|l| (l.shows.arg(), l.h as f64)).collect();
    lanes.iter().filter(|(id, _)| project.track(**id).is_some()).map(|(id, list)| (*id, kept(list))).collect()
}

/// A lane under the notes as laid out, top to bottom: what it shows, its name left of it
/// (a menu), where it is, the border over it that drags its height, and its controller.
#[derive(Clone, Debug)]
pub struct EditorLane {
    pub shows: LaneShows,
    pub label: Rect,
    pub rect: Rect,
    pub border: Rect,
    pub control: ControlLane,
}

impl EditorLane {
    /// The height in the lane of `value` of a controller whose values go to `most`.
    pub fn y_of(&self, value: u16, most: u16) -> f32 {
        let lane = self.rect;
        lane.bottom() - (lane.height() - TOP_ROOM) * value as f32 / most.max(1) as f32
    }

    /// The value of a controller whose values go to `most` at height `y`.
    fn value_at(&self, y: f32, most: u16) -> u16 {
        let lane = self.rect;
        let v = (lane.bottom() - y) / (lane.height() - TOP_ROOM) * most as f32;
        v.round().clamp(0.0, most as f32) as u16
    }

    /// The box its name is typed in: wider than the name's place, over the lane, so that a
    /// name is seen whole.
    pub fn name_field(&self) -> Rect {
        Rect::from_min_size(self.label.min, vec2(self.label.width() + 110.0, 18.0))
    }

    /// The dot of event `n` of the item, when the lane shows its kind.
    pub fn event(&self, n: usize) -> Option<Pos2> {
        self.control.events.iter().find(|(i, ..)| *i == n).map(|(_, p, _)| *p)
    }
}

/// A lane's controller as laid out: its name and its events.
#[derive(Clone, Debug, Default)]
pub struct ControlLane {
    pub kind: Option<ControlKind>,
    /// Its name and the controller's number under it, as the lane's name shows them.
    pub name: String,
    pub number: String,
    /// The events of that kind heard in the item, by their place among its events, where
    /// each dot is and its value, in time order; some may be out of sight.
    pub events: Vec<(usize, Pos2, u16)>,
    /// While one channel is shown, the other channels' events of the kind, each a line of
    /// its own drawn thin and grey behind: the dots of one channel, in time order.
    pub others: Vec<Vec<Pos2>>,
    /// Where the item ends: the last value holds to there.
    pub end_x: f32,
    /// The track's automation row for the controller has points too: both are sent.
    pub also: bool,
}

impl EditorLayout {
    /// The lane that shows `kind`, when one does.
    pub fn lane_of(&self, kind: ControlKind) -> Option<&EditorLane> {
        self.lanes.iter().find(|l| l.shows == LaneShows::Control(kind))
    }
}

/// The events whose dots lie in `band`.
fn events_in(events: &[(usize, Pos2, u16)], band: Rect) -> impl Iterator<Item = usize> + '_ {
    events.iter().filter(move |(_, at, _)| band.contains(*at)).map(|(n, ..)| *n)
}

fn csv<T: ToString>(values: impl IntoIterator<Item = T>) -> String {
    values.into_iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}

impl App {
    /// The lanes under the notes for the track of `item`: velocity alone until chosen.
    pub(crate) fn editor_lanes(&self, item: ItemId) -> Vec<Lane> {
        let track = self.session.project().item(item).map(|p| p.track.id);
        track.and_then(|t| self.editor.lanes.get(&t).cloned()).filter(|l| !l.is_empty()).unwrap_or_else(|| vec![Lane::default()])
    }

    /// Keeps `lanes` for the track of `item`; velocity alone is what every track has.
    fn set_editor_lanes(&mut self, item: ItemId, lanes: Vec<Lane>) {
        let Some(track) = self.session.project().item(item).map(|p| p.track.id) else { return };
        match lanes[..] {
            [Lane { shows: LaneShows::Velocity, h }] if h == LANE_H => _ = self.editor.lanes.remove(&track),
            _ => _ = self.editor.lanes.insert(track, lanes),
        }
    }

    /// What the lane is called: the name typed for the controller on the track, else the
    /// track's device map's, else its usual one; and the number under it.
    fn control_names(&self, item: ItemId, kind: ControlKind) -> (String, String) {
        let (name, number) = kind_names(kind);
        let placed = self.session.project().item(item);
        let own = placed.and_then(|p| p.track.props.control_names.get(&LaneShows::Control(kind).arg()).cloned());
        let map = placed.and_then(|p| p.track.props.device_map.clone());
        let named = own.or_else(|| {
            map.and_then(|id| self.device_maps.list.iter().find(|m| m.id == id))
                .and_then(|m| m.controllers.iter().find(|c| c.control == kind))
                .map(|c| c.name.clone())
        });
        match named {
            Some(named) if number.is_empty() => (named, name),
            Some(named) => (named, number),
            None => (name, number),
        }
    }

    /// The controller of `lane` and its events in `item` as it lies (before a drag, when
    /// `item` is the one at rest).
    pub(super) fn control_lane(&self, layout: &EditorLayout, lane: &EditorLane, item: &Item) -> ControlLane {
        let LaneShows::Control(kind) = lane.shows else { return ControlLane::default() };
        let (name, number) = self.control_names(item.id, kind);
        let placed = self.session.project().item(item.id);
        let target = moody_model::AutoTarget::of_control(kind);
        let also = placed.and_then(|p| p.track.automation.of(&target)).is_some_and(|row| !row.points.is_empty());
        let end_x = layout.x_of(item.end());
        let mut out = ControlLane { kind: Some(kind), name, number, events: Vec::new(), others: Vec::new(), end_x, also };
        let Some(midi) = item.midi() else { return out };
        let tempo = self.tempo();
        let window = midi.window(item.start, item.end(), &tempo);
        let most = Control::max(kind);
        let shown = self.editor_channel(item.id);
        let mut others: BTreeMap<u8, Vec<Pos2>> = BTreeMap::new();
        for (n, c) in midi.clip.controls.iter().enumerate() {
            if moody_core::of_kind(c.kind, kind) && moody_model::Midi::starts_in(c.at, window) {
                let x = layout.x_of(midi.secs_of(item.start, c.at as f64, &tempo));
                let at = pos2(x, lane.y_of(c.value, most));
                match shown {
                    Some(ch) if c.ch != ch => others.entry(c.ch).or_default().push(at),
                    _ => out.events.push((n, at, c.value)),
                }
            }
        }
        if self.editor.channel_ghosts {
            out.others = others.into_values().collect();
        }
        out
    }

    /// The beats from the start of `item` to `secs`.
    fn beat_in(&self, item: &Item, secs: f64) -> f64 {
        let tempo = self.tempo();
        let Some(midi) = item.midi() else { return 0.0 };
        (midi.tick_at(item.start, secs, &tempo) - midi.tick_at(item.start, item.start, &tempo)) / PPQ as f64
    }

    fn selected_events(&self, item: ItemId) -> BTreeSet<usize> {
        self.session.view().selection.controls.iter().filter(|(i, _)| *i == item).map(|(_, n)| *n).collect()
    }

    /// Selects `events` of `item`, and no notes.
    fn select_events(&mut self, item: ItemId, events: impl IntoIterator<Item = usize>) {
        let selection = &mut self.session.view_mut().selection;
        selection.controls = events.into_iter().map(|n| (item, n)).collect();
        selection.notes.clear();
    }

    /// The press on a lane's name: its menu, on the press.
    pub(super) fn press_lane_name(&mut self, layout: &EditorLayout, n: usize) {
        self.did(places::LANE_NAME, Kind::Click);
        let r = layout.lanes[n].label;
        self.open_context_on(pos2(r.left(), r.top() + 18.0), Target::EditorLane(n));
    }

    /// A press on the border over lane `n`: a drag of its height.
    pub(super) fn press_lane_border(&mut self, p: Pos2, layout: &EditorLayout, n: usize) {
        self.press_on(places::LANE_BORDER);
        let Some(item) = layout.item else { return };
        let was = self.editor_lanes(item).get(n).map_or(LANE_H, |l| l.h);
        let from = layout.lanes[n].rect.height();
        // The grid keeps its rows: the lane takes no more than they leave.
        let most = from + layout.notes.height() - KEPT_ROWS * layout.row_h;
        self.editor.press = EdPress::LaneHeight { lane: n, at: p.y, from, was, most, moved: false };
    }

    /// The drag of a lane's border: the lane is as high as the pointer is above its foot.
    pub(super) fn drag_lane_border(&mut self, p: Pos2, layout: &EditorLayout) {
        let EdPress::LaneHeight { lane, at, from, most, moved, .. } = &mut self.editor.press else { return };
        let started = !*moved && (p.y - *at).abs() > 2.0;
        *moved |= started;
        if !*moved {
            return;
        }
        let (n, h) = (*lane, (*from + *at - p.y).clamp(LANE_MIN, most.clamp(LANE_MIN, LANE_MAX)).round());
        if started {
            self.does(Kind::Drag);
        }
        let Some(item) = layout.item else { return };
        let mut lanes = self.editor_lanes(item);
        if let Some(lane) = lanes.get_mut(n) {
            lane.h = h;
        }
        self.set_editor_lanes(item, lanes);
        self.editor.label = Some(format!("{h:.0} points"));
    }

    /// Escape while a lane's border is held: the height it had.
    pub(super) fn lane_border_back(&mut self, press: &EdPress) {
        let (EdPress::LaneHeight { lane, was, .. }, Some(item)) = (press, self.editor_item()) else { return };
        let mut lanes = self.editor_lanes(item);
        if let Some(l) = lanes.get_mut(*lane) {
            l.h = *was;
        }
        self.set_editor_lanes(item, lanes);
    }

    /// A right press in lane `ln`: on a controller event, it is selected alone when it was
    /// not and the events' menu opens. The velocity lane and a lane's empty space have none.
    pub(super) fn right_on_control(&mut self, p: Pos2, layout: &EditorLayout, ln: usize, item: ItemId) {
        let lane = &layout.lanes[ln];
        let (rect, lane) = (lane.rect, &lane.control);
        if lane.kind.is_none() {
            return;
        }
        let near = lane.events.iter().filter(|(_, at, _)| (*at - p).length() <= REACH && rect.contains(*at));
        let Some((n, ..)) = near.min_by(|a, b| (a.1 - p).length().total_cmp(&(b.1 - p).length())).copied() else { return };
        self.did(places::CONTROL_EVENT, Kind::Right);
        if !self.selected_events(item).contains(&n) {
            self.select_events(item, [n]);
        }
        self.open_context_on(p, crate::context::Target::ControlEvents);
    }

    /// A press in lane `n` while it shows a controller.
    pub(super) fn press_control(&mut self, p: Pos2, layout: &EditorLayout, ln: usize, item: &Item, mods: Modifiers, now: f64) {
        let lane = &layout.lanes[ln];
        let (rect, lane) = (lane.rect, &lane.control);
        let Some(kind) = lane.kind else { return };
        let near = lane.events.iter().filter(|(_, at, _)| (*at - p).length() <= REACH && rect.contains(*at));
        let hit = near.min_by(|a, b| (a.1 - p).length().total_cmp(&(b.1 - p).length())).copied();
        let place = if hit.is_some() { places::CONTROL_EVENT } else { places::CONTROL_LANE };
        let id = item.id;
        // `⌥` alone on an event is the pencil taking it away; elsewhere it draws.
        if mods.alt && hit.is_some() && !mods.shift && !mods.command {
            self.did(place, Kind::Click);
            self.editor.press = EdPress::ControlErase { lane: ln, which: Vec::new(), last: None };
            return self.drag_control_erase(p, layout);
        }
        if mods.alt && hit.is_none() {
            self.did(place, Kind::Click);
            self.select_events(id, []);
            self.editor.press = EdPress::ControlDraw { lane: ln, drawn: BTreeMap::new(), last: None };
            return self.drag_control_draw(p, layout, item, kind);
        }
        self.press_on(place);
        let selected = self.selected_events(id);
        let plain = !(mods.shift || mods.command || mods.alt || mods.ctrl);
        match hit {
            Some((n, ..)) if plain && self.editor.control_click.second((id, n), now) => {
                self.does(Kind::Double);
                self.select_events(id, [n]);
                return self.start_value_typing(id, kind, n);
            }
            Some(_) => self.editor.lane_click.forget(),
            None if plain && self.editor.lane_click.second((id, ln), now) => {
                self.does(Kind::Double);
                return self.add_held_event(p, layout, &layout.lanes[ln], item, kind, self.snaps(mods.command));
            }
            None => self.editor.control_click.forget(),
        }
        let Some((n, at, value)) = hit else {
            let add = mods.shift || mods.command;
            self.editor.press =
                EdPress::ControlBand { lane: ln, at: p, base: if add { selected } else { BTreeSet::new() }, add, moved: false };
            return;
        };
        if mods.shift || mods.command {
            self.does(Kind::Click);
            let mut events = selected;
            if !events.remove(&n) {
                events.insert(n);
            }
            return self.select_events(id, events);
        }
        let only = selected.contains(&n) && selected.len() > 1;
        if !selected.contains(&n) {
            self.select_events(id, [n]);
        }
        let which: Vec<usize> = if only { selected.into_iter().collect() } else { vec![n] };
        let secs = layout.time_at(at.x);
        self.editor.press = EdPress::ControlMove {
            lane: ln,
            at: p,
            grabbed: (n, secs, value),
            which,
            finer: Finer::new(p, mods.shift),
            moved: false,
            only,
        };
    }

    /// The drag of a press that `press_control` took.
    pub(super) fn drag_control(&mut self, p: Pos2, layout: &EditorLayout, mods: Modifiers) {
        let Some(id) = layout.item else { return };
        let Some(item) = self.editor_rest_item(id) else { return };
        let Some(lane) = self.editor.press.lane().and_then(|n| layout.lanes.get(n)) else { return };
        let Some(kind) = lane.control.kind else { return };
        let (rect, dots) = (lane.rect, lane.control.events.clone());
        match &mut self.editor.press {
            EdPress::ControlDraw { .. } => self.drag_control_draw(p, layout, &item, kind),
            EdPress::ControlErase { .. } => self.drag_control_erase(p, layout),
            EdPress::ControlBand { at, base, add, moved, .. } => {
                let started = !*moved && (p - *at).length() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let band = Rect::from_two_pos(*at, p);
                let mut events: BTreeSet<usize> = if *add { base.clone() } else { BTreeSet::new() };
                events.extend(events_in(&dots, band));
                if started {
                    self.does(Kind::Drag);
                    self.editor.lane_click.forget();
                }
                self.select_events(id, events);
            }
            EdPress::ControlMove { at, grabbed, which, finer, moved, .. } => {
                let started = !*moved && (p - *at).length() > 3.0;
                *moved |= started;
                if !*moved {
                    return;
                }
                let (at, (_, secs, value), which) = (*at, *grabbed, which.clone());
                let dy = finer.moved(p, mods.shift, FINE).y;
                if started {
                    self.does_live(Kind::Drag, CMD);
                    self.editor.control_click.forget();
                }
                let most = Control::max(kind);
                let to = self.editor_place(layout, layout.x_of(secs) + p.x - at.x, self.snaps(mods.command));
                let to = to.clamp(item.start, item.end() - 1e-6);
                let beats = self.beat_in(&item, to) - self.beat_in(&item, secs);
                let by = (-dy / (rect.height() - TOP_ROOM) * most as f32).round() as i64;
                let now = (value as i64 + by).clamp(0, most as i64);
                let (name, _) = self.control_names(id, kind);
                self.editor.label = Some(format!("{name} {now} · {}", self.editor_position(to)));
                let args = json!({ "item": id.to_string(), "events": csv(&which), "beats": beats, "by": by });
                self.editor_preview("control.move", args);
            }
            _ => {}
        }
    }

    /// Drawing: an event at every grid step the pointer has passed, at its height there.
    fn drag_control_draw(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, kind: ControlKind) {
        let tempo = self.tempo();
        let step = self.editor_grid();
        let EdPress::ControlDraw { lane, drawn, last } = &mut self.editor.press else { return };
        let Some(lane) = layout.lanes.get(*lane) else { return };
        let most = Control::max(kind);
        let x = p.x.clamp(lane.rect.left(), lane.rect.right());
        let beat = tempo.beat_at(layout.time_at(x));
        let k = (beat / step + 1e-9).floor() as i64;
        let value = lane.value_at(p.y, most);
        // A quick stroke skips steps: those between take the heights in between.
        let (from_k, from_v) = last.unwrap_or((k, value));
        let (lo, hi) = (from_k.min(k), from_k.max(k));
        for at in lo..=hi {
            let f = if hi == lo { 1.0 } else { (at - from_k) as f32 / (k - from_k) as f32 };
            drawn.insert(at, (from_v as f32 + (value as f32 - from_v as f32) * f).round() as u16);
        }
        *last = Some((k, value));
        let (first, last_beat) = (tempo.beat_at(item.start), tempo.beat_at(item.end()));
        let inside: Vec<(f64, u16)> = drawn
            .iter()
            .map(|(k, v)| (*k as f64 * step, *v))
            .filter(|(b, _)| *b >= first - 1e-9 && *b < last_beat - 1e-9)
            .map(|(b, v)| (b - first, v))
            .collect();
        if inside.len() > 1 {
            self.editor_drags();
        }
        let Some(&(_, now)) = inside.iter().find(|(b, _)| ((b + first) / step).round() as i64 == k).or(inside.last()) else {
            return;
        };
        let (name, _) = self.control_names(item.id, kind);
        self.editor.label = Some(format!("{name} {now}"));
        let args = json!({
            "item": item.id.to_string(),
            "kind": LaneShows::Control(kind).arg(),
            "beats": csv(inside.iter().map(|(b, _)| format!("{b}"))),
            "values": csv(inside.iter().map(|(_, v)| *v)),
            "channel": self.writing_channel(item.id),
        });
        self.editor_preview("control.draw", args);
    }

    /// Erasing: every event the pointer passes within reach of.
    fn drag_control_erase(&mut self, p: Pos2, layout: &EditorLayout) {
        let Some(id) = layout.item else { return };
        // The events as before the press: their places are what the action names.
        let Some(item) = self.editor_rest_item(id) else { return };
        let Some(laid) = self.editor.press.lane().and_then(|n| layout.lanes.get(n)) else { return };
        let lane = self.control_lane(layout, laid, &item);
        let EdPress::ControlErase { which, last, .. } = &mut self.editor.press else { return };
        // Along the way from where the pointer was last: a quick stroke passes dots between.
        let from = last.replace(p).unwrap_or(p);
        let off = |at: Pos2| {
            let d = p - from;
            let t = if d.length_sq() > 0.0 { ((at - from).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (from + d * t - at).length()
        };
        let near = lane.events.iter().filter(|(_, at, _)| off(*at) <= REACH || (at.x - p.x).abs() <= 2.0);
        let mut added = false;
        for (n, ..) in near {
            if !which.contains(n) {
                which.push(*n);
                added = true;
            }
        }
        if !added {
            return;
        }
        let (events, which) = (csv(which.iter()), which.clone());
        if which.len() > 1 {
            self.editor_drags();
        }
        // The action is there for a selection: the events erased are it, so that it holds
        // with none selected before the press.
        self.select_events(id, which);
        self.editor_preview("control.delete", json!({ "item": id.to_string(), "events": events }));
    }

    /// Letting go of a press that `press_control` took and that never moved.
    pub(super) fn release_control(&mut self, press: &EdPress, id: ItemId) {
        match press {
            EdPress::ControlMove { moved: false, grabbed: (n, ..), only, .. } => {
                self.does(Kind::Click);
                // A click on one of several selected selects it alone.
                if *only {
                    self.select_events(id, [*n]);
                }
            }
            EdPress::ControlBand { moved: false, add, .. } => {
                self.does(Kind::Click);
                if !add {
                    self.select_events(id, []);
                }
            }
            _ => {}
        }
    }

    /// The kinds of controller the item has events of, with how many, in order.
    fn kinds_in(item: &Item) -> Vec<(ControlKind, usize)> {
        let mut kinds: Vec<(ControlKind, usize)> = Vec::new();
        for c in item.midi().map(|m| m.clip.controls.as_slice()).unwrap_or_default() {
            // A program of any bank is shown in the one program lane.
            let kind = match c.kind {
                ControlKind::Program { .. } => ControlKind::Program { bank: None },
                kind => kind,
            };
            match kinds.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((kind, 1)),
            }
        }
        kinds.sort_by_key(|(k, _)| *k);
        kinds
    }

    /// The lines of lane `n`'s menu: the one it shows ticked, those the item has events of
    /// marked with a dot and how many, none that another lane shows; then adding a lane
    /// below and removing this one.
    pub(crate) fn editor_lane_lines(&self, n: usize) -> Vec<(MenuItem, Value)> {
        let Some(item) = self.editor_item().and_then(|id| self.session.project().item(id)).map(|p| p.item.clone()) else {
            return Vec::new();
        };
        let lanes = self.editor_lanes(item.id);
        let Some(shown) = lanes.get(n).map(|l| l.shows) else { return Vec::new() };
        let elsewhere = |shows: LaneShows| lanes.iter().enumerate().any(|(i, l)| i != n && l.shows == shows);
        let mut kinds = Self::kinds_in(&item);
        let map = self.session.project().item(item.id).and_then(|p| p.track.props.device_map.clone());
        let named = map.and_then(|id| self.device_maps.list.iter().find(|m| m.id == id).cloned());
        for c in named.iter().flat_map(|m| m.controllers.iter()) {
            if !matches!(c.control, ControlKind::Program { .. }) && kinds.iter().all(|(k, _)| *k != c.control) {
                kinds.push((c.control, 0));
            }
        }
        for kind in [ControlKind::PitchBend, ControlKind::Pressure, ControlKind::Program { bank: None }] {
            if kinds.iter().all(|(k, _)| *k != kind) {
                kinds.push((kind, 0));
            }
        }
        if let LaneShows::Control(kind) = shown
            && kinds.iter().all(|(k, _)| *k != kind)
        {
            kinds.insert(0, (kind, 0));
        }
        let lane = n + 1;
        let tick = |on: bool, title: &str| if on { format!("✓ {title}") } else { title.to_string() };
        let line = |id: &'static str, title: String, shortcut: Option<String>, enabled: bool, args: Value| {
            (MenuItem::Action { id, title, shortcut, enabled }, args)
        };
        let mut lines = Vec::new();
        if !elsewhere(LaneShows::Velocity) {
            let on = shown == LaneShows::Velocity;
            lines.push(line(LANE, tick(on, "Velocity"), None, true, json!({ "shows": "velocity", "lane": lane })));
        }
        for (kind, count) in kinds {
            let shows = LaneShows::Control(kind);
            if elsewhere(shows) {
                continue;
            }
            let (name, number) = self.control_names(item.id, kind);
            let says = match count {
                0 => number,
                n => format!("{number} ● {n}").trim().to_string(),
            };
            let args = json!({ "shows": shows.arg(), "lane": lane });
            lines.push(line(LANE, tick(shown == shows, &name), Some(says).filter(|s| !s.is_empty()), true, args));
        }
        lines.push((MenuItem::Separator, Value::Null));
        lines.push(line(LANE, "Other controller…".into(), None, true, json!({ "lane": lane })));
        lines.push((MenuItem::Separator, Value::Null));
        if let LaneShows::Control(kind) = shown {
            let args = json!({ "item": item.id.to_string(), "kind": shown.arg() });
            let has = item.midi().is_some_and(|m| m.clip.controls.iter().any(|c| moody_core::of_kind(c.kind, kind)));
            lines.push(line("control.to_automation", "Controller to track automation".into(), None, has, args));
        }
        lines.push(line(ADD_LANE, "Add a lane below".into(), None, true, json!({ "lane": lane })));
        let named = shown != LaneShows::Velocity;
        lines.push(line(RENAME_LANE, "Rename…".into(), None, named, json!({ "lane": lane })));
        lines.push(line(REMOVE_LANE, "Remove lane".into(), None, lanes.len() > 1, json!({ "lane": lane })));
        lines
    }

    /// The lane an action names, counted from 1 at the top; 0 is the last, and none the
    /// `first` or the last. None, with a message, when there is no such lane.
    fn lane_named(&mut self, args: &Value, lanes: &[Lane], first: bool) -> Option<usize> {
        let n = args.get("lane").and_then(Value::as_f64).unwrap_or(if first { 1.0 } else { 0.0 });
        if n == 0.0 {
            return Some(lanes.len() - 1);
        }
        match n.fract() == 0.0 && n >= 1.0 && n as usize <= lanes.len() {
            true => Some(n as usize - 1),
            false => {
                self.message = format!("there is no lane {n}: the Editor has {}", lanes.len());
                None
            }
        }
    }

    /// What `shows` is called in a message: "velocity", "the mod wheel".
    fn shows_said(&self, item: ItemId, shows: LaneShows) -> String {
        match shows {
            LaneShows::Velocity => "velocity".into(),
            LaneShows::Control(kind) => format!("the {}", self.control_names(item, kind).0.to_lowercase()),
        }
    }

    /// `editor.lane`, `editor.add_lane` and `editor.remove_lane`: the Editor's lanes for
    /// its track.
    pub(crate) fn lane_command(&mut self, id: &str, args: &Value) {
        let Some(item) = self.editor_item() else {
            self.message = "the Editor has no MIDI item to show a lane of".into();
            return;
        };
        let mut lanes = self.editor_lanes(item);
        let Some(n) = self.lane_named(args, &lanes, id == LANE || id == RENAME_LANE) else { return };
        if id == RENAME_LANE {
            return self.rename_lane(item, lanes[n].shows);
        }
        let text = args.get("shows").and_then(Value::as_str).unwrap_or_default();
        let asked = match text {
            "" if id == ADD_LANE => None,
            _ if id == REMOVE_LANE => None,
            _ => match LaneShows::read(text) {
                Some(shows) => Some(shows),
                None => {
                    self.message =
                        format!("“{text}” is not something a lane shows: velocity, cc0 to cc127, bend, pressure or program");
                    return;
                }
            },
        };
        if let Some(shows) = asked
            && let Some(other) = lanes.iter().enumerate().position(|(i, l)| l.shows == shows && (i != n || id == ADD_LANE))
        {
            self.message = format!("lane {} shows {} already", other + 1, self.shows_said(item, shows));
            return;
        }
        match id {
            ADD_LANE => {
                let layout = self.editor_layout();
                // A lane takes its height from the grid, which keeps six rows.
                if layout.is_some_and(|l| l.notes.height() - LANE_H - super::GAP < KEPT_ROWS * l.row_h) {
                    self.message = "No room for another lane: the grid keeps six rows. Make the Editor taller".into();
                    return;
                }
                let shows = asked.unwrap_or_else(|| self.lane_to_add(item, &lanes));
                lanes.insert(n + 1, Lane { shows, h: LANE_H });
                self.message = format!("Added a lane for {}", self.shows_said(item, shows));
            }
            REMOVE_LANE => {
                if lanes.len() < 2 {
                    self.message = "The last lane stays: choose what it shows".into();
                    return;
                }
                let gone = lanes.remove(n);
                let said = self.shows_said(item, gone.shows);
                self.message = match gone.shows {
                    LaneShows::Velocity => format!("Removed the lane for {said}"),
                    LaneShows::Control(_) => format!("Removed the lane for {said}: its events stay in the item"),
                };
            }
            _ => {
                let Some(shows) = asked else { return };
                lanes[n].shows = shows;
                self.message = format!("The lane shows {}", self.shows_said(item, shows));
            }
        }
        self.set_editor_lanes(item, lanes);
    }

    /// Starts typing a name for the controller lane `shows` on the Editor's track, in place.
    fn rename_lane(&mut self, item: ItemId, shows: LaneShows) {
        let LaneShows::Control(kind) = shows else {
            self.message = "Velocity has no other name".into();
            return;
        };
        let Some(track) = self.session.project().item(item).map(|p| p.track.id) else { return };
        let (name, _) = self.control_names(item, kind);
        let text = crate::field::TextField::selected(name);
        self.rename = Some(crate::app::Rename { track, text, lane: None, control: Some(kind), drum: None });
        self.message =
            "Type a name for this controller on the track: Enter keeps it, an empty name gives the usual one back".into();
    }

    /// A press in the Editor while a lane's name is typed: in the name it is the text's,
    /// anywhere else it keeps the name and goes on. Whether the press was the name's.
    pub(super) fn press_lane_rename(&mut self, p: Pos2, layout: &EditorLayout) -> bool {
        let Some(rename) = &self.rename else { return false };
        let Some(kind) = rename.control else { return false };
        if layout.lane_of(kind).is_some_and(|l| l.name_field().contains(p)) {
            self.press_on(places::LANE_FIELD);
            return true;
        }
        self.finish_rename(true);
        false
    }

    /// Starts typing the value of event `n` of `item`.
    fn start_value_typing(&mut self, item: ItemId, kind: ControlKind, n: usize) {
        let value = self.session.project().item(item).and_then(|p| p.item.midi()?.clip.controls.get(n).map(|c| c.value));
        let Some(value) = value else { return };
        let text = crate::field::TextField::selected(value.to_string());
        self.editor.typing = Some(ValueTyping { item, kind, event: n, text });
    }

    /// Where the value being typed is, as laid out.
    fn value_typing_rect(&self, layout: &EditorLayout) -> Option<Rect> {
        let typing = self.editor.typing.as_ref()?;
        let lane = layout.lane_of(typing.kind).filter(|_| layout.item == Some(typing.item))?;
        Some(typing_rect(lane.rect, lane.event(typing.event)?))
    }

    /// A press in the Editor while a value is typed: in its box it is the text's, anywhere
    /// else it sets the value and goes on. Whether the press was the box's.
    pub(super) fn press_value_typing(&mut self, p: Pos2, layout: &EditorLayout) -> bool {
        if self.editor.typing.is_none() {
            return false;
        }
        if self.value_typing_rect(layout).is_some_and(|r| r.contains(p)) {
            self.press_on(places::LANE_FIELD);
            return true;
        }
        self.finish_value_typing(true);
        false
    }

    /// While a value is typed, all typing goes to it.
    pub(crate) fn control_value_input(&mut self, events: &[eframe::egui::Event]) {
        for event in events {
            let Some(typing) = &mut self.editor.typing else { return };
            match typing.text.feed(event) {
                crate::field::Typed::Enter => self.finish_value_typing(true),
                crate::field::Typed::Escape => self.finish_value_typing(false),
                _ => {}
            }
        }
    }

    /// Ends the typing of a value, setting it when `keep` and it changed.
    pub(super) fn finish_value_typing(&mut self, keep: bool) {
        let Some(typing) = self.editor.typing.take() else { return };
        if !keep {
            return;
        }
        let most = Control::max(typing.kind);
        let text = typing.text.text().trim();
        let Some(value) = text.parse::<f64>().ok().filter(|v| v.fract() == 0.0 && (0.0..=most as f64).contains(v)) else {
            self.message = format!("“{text}” is not a value: a whole number from 0 to {most}");
            return;
        };
        let now = self
            .session
            .project()
            .item(typing.item)
            .and_then(|p| p.item.midi()?.clip.controls.get(typing.event).map(|c| c.value));
        if now.is_some_and(|now| now as f64 != value) {
            let args = json!({ "item": typing.item.to_string(), "events": typing.event.to_string(), "value": value });
            self.act("control.set_value", args);
        }
    }

    /// The double click off the events: an event at the grid step under the pointer, at
    /// the value held there.
    fn add_held_event(&mut self, p: Pos2, layout: &EditorLayout, lane: &EditorLane, item: &Item, kind: ControlKind, snap: bool) {
        let secs = self.editor_place(layout, p.x, snap).clamp(item.start, item.end() - 1e-6);
        let x = layout.x_of(secs);
        let events = &lane.control.events;
        let held = events.iter().rev().find(|(_, at, _)| at.x <= x + 0.01).or(events.first()).map(|(_, _, v)| *v);
        let value = held.unwrap_or_else(|| lane.value_at(p.y, Control::max(kind)));
        let args = json!({
            "item": item.id.to_string(), "kind": LaneShows::Control(kind).arg(), "beat": self.beat_in(item, secs), "value": value,
            "channel": self.writing_channel(item.id),
        });
        self.act("control.add", args);
    }

    /// The box of the value being typed, over the lane.
    pub(super) fn draw_value_typing(&self, painter: &eframe::egui::Painter, layout: &EditorLayout) {
        let (Some(typing), Some(r)) = (&self.editor.typing, self.value_typing_rect(layout)) else { return };
        let at = pos2(r.left() + 4.0, r.center().y);
        crate::kit::value::typing(painter, &self.theme, r, &typing.text, at, eframe::egui::FontId::proportional(10.0));
    }

    /// What a lane added shows: a controller the item has events of that no lane shows,
    /// else the first of the usual ones, else the first controller not shown.
    fn lane_to_add(&self, item: ItemId, lanes: &[Lane]) -> LaneShows {
        let shown = |kind: ControlKind| lanes.iter().any(|l| l.shows == LaneShows::Control(kind));
        let has = self.session.project().item(item).map(|p| Self::kinds_in(p.item)).unwrap_or_default();
        let kinds = has.into_iter().map(|(k, _)| k).chain(ADDED).chain((0..=127).map(ControlKind::Cc));
        kinds.into_iter().find(|k| !shown(*k)).map_or(LaneShows::Velocity, LaneShows::Control)
    }

    /// What the palette offers for `editor.lane`: velocity, the controllers the item has
    /// events of, then all 128 and the bend and the pressure.
    pub(crate) fn lane_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        if (id, param) != (LANE, "shows") {
            return None;
        }
        let item = self.editor_item();
        let has: BTreeSet<ControlKind> = item
            .and_then(|id| self.session.project().item(id))
            .and_then(|p| p.item.midi().map(|m| m.clip.controls.iter().map(|c| c.kind).collect()))
            .unwrap_or_default();
        let mut kinds: Vec<ControlKind> = (0..=127).map(ControlKind::Cc).collect();
        kinds.extend([ControlKind::PitchBend, ControlKind::Pressure, ControlKind::Program { bank: None }]);
        kinds.sort_by_key(|k| !has.contains(k));
        let mut out = vec![Choice::new("Velocity", "velocity")];
        for kind in kinds {
            let (name, number) = match item {
                Some(item) => self.control_names(item, kind),
                None => kind_names(kind),
            };
            let note = if has.contains(&kind) { format!("{number} ● in this item").trim().to_string() } else { number };
            out.push(Choice::new(name, LaneShows::Control(kind).arg()).noted(&note));
        }
        Some(out)
    }

    /// A key of the Editor while events, not notes, are selected: `⌫` deletes them, `⌘X`
    /// `⌘C` cut and copy them, and `⌥↑` `⌥↓` change their values; `⌘V` pastes events when
    /// they were copied last. None when the key is the notes'.
    pub(crate) fn control_key(&self, id: &str, args: &Value) -> Option<(String, Value)> {
        let item = self.editor_item()?;
        // What was copied last is pasted: events, when they were.
        if id == "note.paste" && self.session.control_clip().is_some() {
            return Some(("control.paste".into(), json!({ "item": item.to_string() })));
        }
        let view = self.session.view();
        if view.selection.controls.iter().all(|(i, _)| *i != item) || view.selection.notes.iter().any(|(i, _)| *i == item) {
            return None;
        }
        let item = item.to_string();
        match id {
            "note.delete" => Some(("control.delete".into(), json!({ "item": item }))),
            "note.cut" => Some(("control.cut".into(), json!({ "item": item }))),
            "note.copy" => Some(("control.copy".into(), json!({ "item": item }))),
            "note.adjust_velocity" => {
                let by = args.get("by").and_then(Value::as_f64).unwrap_or(0.0);
                Some(("control.set_value".into(), json!({ "item": item, "by": by })))
            }
            _ => None,
        }
    }

    /// What program event `n` of `item` changes to: as the track's device map names it,
    /// else as the timeline's program rows do ("12 (bank 1)").
    fn program_name(&self, item: &Item, n: usize) -> String {
        let Some(c) = item.midi().and_then(|m| m.clip.controls.get(n)) else { return String::new() };
        let ControlKind::Program { bank } = c.kind else { return String::new() };
        let v = moody_model::midi::program_value(bank, c.value as u8);
        let track = self.session.project().item(item.id).map(|p| p.track.id);
        let map = track.and_then(|t| self.device_map_of(t));
        map.and_then(|m| m.label(&moody_model::AutoTarget::Program, v)).unwrap_or_else(|| moody_model::devicemap::program_text(v))
    }

    /// The program lane: a block from each change to the next, with the program's name in
    /// it; its dot, at the program's number, is what the tools take.
    fn draw_program_blocks(&self, clip: &eframe::egui::Painter, laid: &EditorLane, item: &Item) {
        let t = &self.theme;
        let lane = laid.rect;
        let control = &laid.control;
        let font = eframe::egui::FontId::proportional(10.0);
        for (i, (n, at, _)) in control.events.iter().enumerate() {
            let next = control.events.get(i + 1).map_or(control.end_x, |(_, p, _)| p.x);
            let block = Rect::from_min_max(pos2(at.x, lane.top() + 2.0), pos2(next.max(at.x + 1.0), lane.bottom() - 1.0));
            clip.rect_filled(block, 2.0, t.accent.gamma_multiply(0.16 + 0.12 * (i % 2) as f32));
            clip.line_segment([pos2(at.x, block.top()), pos2(at.x, block.bottom())], Stroke::new(1.5, t.accent));
            let room = block.shrink2(vec2(4.0, 0.0));
            if room.width() > 8.0 {
                let galley = crate::scroll::fitted(clip, self.program_name(item, *n), font.clone(), t.text, room.width() - 6.0);
                clip.with_clip_rect(room.intersect(clip.clip_rect())).galley(
                    pos2(room.left() + 6.0, block.top() + 3.0),
                    galley,
                    t.text,
                );
            }
        }
    }

    /// A lane while it shows a controller: a dot an event, its value held as a step to the
    /// next, filled to the foot (to the centre line for the bend).
    pub(super) fn draw_control_lane(&self, painter: &eframe::egui::Painter, laid: &EditorLane, item: &Item) {
        let t = &self.theme;
        let lane = laid.rect;
        let control = &laid.control;
        let Some(kind) = control.kind else { return };
        let most = Control::max(kind);
        let clip = painter.with_clip_rect(lane);
        let base = match kind {
            ControlKind::PitchBend => laid.y_of(8192, most),
            _ => lane.bottom(),
        };
        if kind == ControlKind::PitchBend {
            clip.line_segment([pos2(lane.left(), base), pos2(lane.right(), base)], Stroke::new(1.0, t.faint.gamma_multiply(0.5)));
        }
        let selected = self.selected_events(item.id);
        // The other channels' events: a thin grey step line each, behind.
        for line in &control.others {
            for (i, at) in line.iter().enumerate() {
                let next = line.get(i + 1).map_or(control.end_x, |p| p.x);
                let grey = Stroke::new(1.0, t.faint.gamma_multiply(0.7));
                clip.line_segment([*at, pos2(next, at.y)], grey);
                if let Some(to) = line.get(i + 1) {
                    clip.line_segment([pos2(next, at.y), *to], grey);
                }
            }
        }
        if let ControlKind::Program { .. } = kind {
            self.draw_program_blocks(&clip, laid, item);
        }
        for (i, (_, at, _)) in control.events.iter().enumerate().filter(|_| !matches!(kind, ControlKind::Program { .. })) {
            let next = control.events.get(i + 1).map_or(control.end_x, |(_, p, _)| p.x);
            let w = (next - at.x).max(1.0);
            let fill = Rect::from_min_max(pos2(at.x, at.y.min(base)), pos2(at.x + w, at.y.max(base)));
            clip.rect_filled(fill, 0.0, t.accent.gamma_multiply(0.22));
            clip.rect_filled(Rect::from_min_size(pos2(at.x, at.y - 1.0), vec2(w, 2.0)), 0.0, t.accent.gamma_multiply(0.9));
        }
        for (n, at, _) in &control.events {
            match selected.contains(n) {
                true => clip.circle_filled(*at, 3.5, t.text),
                false => clip.circle_filled(*at, 2.5, t.accent),
            };
        }
        if control.also {
            let font = eframe::egui::FontId::proportional(9.0);
            let at = pos2(lane.right() - 6.0, lane.top() + 2.0);
            clip.text(at, eframe::egui::Align2::RIGHT_TOP, "also automated on the track", font, t.dim);
        }
        if control.events.is_empty() {
            let says = format!("No {} in this item: an ⌥-drag draws it", control.name.to_lowercase());
            let font = eframe::egui::FontId::proportional(10.0);
            let galley = crate::scroll::fitted(painter, says, font, t.faint, lane.width() - 20.0);
            clip.galley(pos2(lane.left() + 10.0, lane.center().y - galley.size().y / 2.0), galley, t.faint);
        }
    }
}
