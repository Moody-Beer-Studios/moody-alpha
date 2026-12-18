//! Gestures on what is in a track's own row: items, crossfades, and the empty lane space
//! a rubber band is drawn in.

use super::stretch::WarpGrab;
use super::zones::Hit;
use super::{Frame, Press, Release, XZone, Zone};
use crate::app::App;
use crate::gestures::{CMD, CTRL, SHIFT};
use crate::gestures::{Kind, Place, lanes, takes};
use eframe::egui::{Pos2, Rect};
use moody_model::{Item, ItemId};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Points of vertical drag per unit of bend.
pub(super) const BEND_POINTS: f32 = 80.0;
/// How far a fade handle must be pulled up or down before that bends the fade, so that
/// a drag that means to set the length does not bend it by accident.
const BEND_AFTER: f32 = 6.0;

/// The bend a fade handle dragged `dy` points down (up is negative) stands for, from the
/// `orig` bend it started with; `None` while the drag has not yet gone far enough up or
/// down. Once it has, it stays on, even if the pointer comes back.
pub(crate) fn fade_bend(bent: &mut bool, dy: f32, orig: f64) -> Option<f64> {
    *bent |= dy.abs() > BEND_AFTER;
    // Counted from where the threshold was passed, so the curve does not jump there.
    let past = dy.signum() * (dy.abs() - BEND_AFTER).max(0.0);
    bent.then(|| (orig + (-past / BEND_POINTS) as f64).clamp(-1.0, 1.0))
}

/// The arguments of a fade action: its length and, once there is one, the bend.
/// The place of the gesture table that a zone of an item is.
pub(super) fn item_place(zone: Zone) -> Place {
    match zone {
        Zone::Body => lanes::ITEM_BODY,
        Zone::TrimL | Zone::TrimR => lanes::ITEM_EDGE,
        Zone::FadeIn | Zone::FadeOut => lanes::FADE,
        Zone::Gain => lanes::GAIN,
    }
}

fn fade_args(seconds: f64, bend: Option<f64>) -> Value {
    let mut args = json!({ "seconds": seconds });
    if let Some(bend) = bend {
        args["bend"] = json!(bend);
    }
    args
}

impl App {
    /// A press on a crossfade.
    pub(super) fn press_crossfade(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some((x, zone)) = f.hits.crossfade else { return false };
        // Both items are selected, which keeps them out of the snap points and
        // is what the crossfade actions work on.
        self.press_on(if zone == XZone::Body { lanes::XFADE_BODY } else { lanes::XFADE_EDGE });
        self.session.view_mut().selection.items = [x.earlier, x.later].into();
        self.press = Press::Crossfade { x, zone, at: p, moved: false };
        true
    }

    /// A press on a cut: the two pieces are selected, which keeps them out of the snap
    /// points and is what the crossfade's shape is set on.
    pub(super) fn press_cut(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(cut) = f.hits.cut else { return false };
        self.press_on(takes::CUT);
        self.session.view_mut().selection.items = [cut.left, cut.right].into();
        self.press = Press::Cut { cut, at: p, moved: false, fade: f.mods.alt };
        true
    }

    /// A drag on a cut as the action it stands for: the cut moves with the pointer, both
    /// pieces trimmed and no audio moved; with `⌥` both reach over it instead, as far as
    /// the pointer has gone from it, which is a crossfade.
    pub(super) fn drag_cut(&mut self, p: Pos2, snap: bool) {
        let pps = self.pps;
        let Press::Cut { cut, at, moved, fade } = &mut self.press else { return };
        // A drag the user cancelled has taken its preview back; it does not start again.
        if *moved && !self.session.previewing() {
            self.press = Press::None;
            return;
        }
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (cut, fade, dt) = (*cut, *fade, (p.x - at.x) as f64 / pps);
        self.does_live(Kind::Drag, CMD);
        let (left, right) = (cut.left.to_string(), cut.right.to_string());
        if fade {
            let seconds = (2.0 * dt.abs()).min(10.0);
            self.preview("lanes.set_cut_fade", json!({ "left": left, "right": right, "seconds": seconds }));
        } else {
            let to = self.place_near(cut.at + dt, snap, &self.snap_points(true, true)).max(0.0);
            self.preview("lanes.move_cut", json!({ "left": left, "right": right, "to": to }));
        }
    }

    /// A press on an item: it selects it and may become a drag; `⌥` alone cuts it there
    /// on a click (`#tools`).
    pub(super) fn press_item(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(hit) = &f.hits.item else { return false };
        // A counterpart in an edit group is shown selected, and acts so (D-7).
        let selected = self.session.group_selection().items.contains(&hit.item);
        let only = |app: &mut App| app.session.view_mut().selection.items = [hit.item].into();
        let raw = f.mods;
        let audio = self.session.project().item(hit.item).is_some_and(|found| found.item.source().is_some());
        // A warp marker's handle, at its foot, is taken hold of: dragged, or with `⌥`
        // removed. `⌘⌥` on an audio item adds a marker, drags one, or (on one) removes
        // it; on an edge it stretches (`#tools`). Each says what it took hold of itself:
        // a marker is not the item's zone.
        let foot = self.session.project().item(hit.item).and_then(|found| self.marker_foot(f.lanes, found.item, p));
        // `⌘` alone on a foot is a drag that is not snapped.
        let bare = !raw.shift && !raw.ctrl;
        let stretch = bare && raw.alt && raw.command;
        if audio && ((foot.is_some() && bare) || stretch) {
            self.press_stretch(f, p, hit.item, hit.zone);
            return true;
        }
        self.press_on(item_place(hit.zone));
        // Named, the place may take REAPER's keys as Moody's (`gestures::reaper`).
        let mods = self.hand.mods();
        let edge = matches!(hit.zone, Zone::TrimL | Zone::TrimR);
        if mods.shift {
            self.does(Kind::Click);
        }
        // `⌃` on an edge of an audio item stretches it from there.
        if edge && audio && mods.ctrl && !mods.mac_cmd {
            only(self);
            if let Some(found) = self.session.project().item(hit.item) {
                let grab = WarpGrab::Edge(hit.zone == Zone::TrimL);
                self.press = Press::Warp { id: hit.item, at: p, orig: Box::new(found.item.clone()), grab, moved: false };
            }
            return true;
        }
        if mods.shift {
            let items = &mut self.session.view_mut().selection.items;
            if !items.remove(&hit.item) {
                items.insert(hit.item);
            }
            return true;
        }
        let release = match (mods.command, selected) {
            (true, true) => Release::Remove,
            (true, false) => {
                self.session.view_mut().selection.items.insert(hit.item);
                Release::Keep
            }
            (false, selected) => {
                if !selected {
                    only(self);
                }
                Release::Only
            }
        };
        // `⌥` alone: a click cuts the item there; a drag copies.
        let alone = mods.alt && !mods.command && !mods.ctrl;
        let cut = alone.then(|| self.split_aim(f, hit, p));
        if let Some(found) = self.session.project().item(hit.item) {
            self.press = Press::Item {
                id: hit.item,
                zone: hit.zone,
                at: p,
                orig: Box::new(found.item.clone()),
                moved: false,
                copy: mods.alt && hit.zone == Zone::Body,
                cut,
                bent: false,
                release,
            };
        }
        true
    }

    /// Where an `⌥`-click asks to cut, pressed at `p` on `hit`, and what it cuts there: the
    /// item, or in the own row of a track with takes every take, at one point.
    pub(super) fn split_aim(&self, f: &Frame, hit: &Hit, p: Pos2) -> (f64, BTreeSet<ItemId>) {
        let at = self.place_near(self.time_of(f.lanes, p.x), f.snap, &self.snap_points(true, true));
        let takes = hit.takes.and_then(|id| self.session.project().track(id));
        let items = match takes {
            Some(track) => track.items().filter(|i| i.can_split_at(at)).map(|i| i.id).collect(),
            None => [hit.item].into(),
        };
        (at, items)
    }

    /// Where an `⌥`-click at `p` would cut, as the split itself finds it: on the grid, then
    /// just before a nearby attack unless exact.
    pub(super) fn split_preview(&self, f: &Frame, p: Pos2) -> Option<f64> {
        let m = f.mods;
        let alone = m.alt && !m.command && !m.shift && !m.ctrl;
        let hit = f.hits.item.as_ref().filter(|_| alone && matches!(self.press, Press::None))?;
        // On a warp marker's foot `⌥` removes the marker instead.
        let found = self.session.project().item(hit.item)?;
        if found.item.source().is_some() && self.marker_foot(f.lanes, found.item, p).is_some() {
            return None;
        }
        let (at, items) = self.split_aim(f, hit, p);
        self.session.split_lands(&items, at, !f.snap)
    }

    /// A press on empty lane space: a click, or the start of a rubber band.
    pub(super) fn press_empty(&mut self, f: &Frame, p: Pos2) -> bool {
        if !f.lanes.contains(p) {
            return false;
        }
        self.press_on(lanes::EMPTY);
        let base = self.session.view().selection.items.clone();
        self.press = Press::Empty { at: p, moved: false, base };
        true
    }

    /// A drag on a crossfade as the action that sets it: the edges trim one item each,
    /// the body moves both together and no audio moves.
    pub(super) fn drag_crossfade(&mut self, p: Pos2, snap: bool) {
        let pps = self.pps;
        let Press::Crossfade { x, zone, at, moved } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (x, zone, dt) = (*x, *zone, (p.x - at.x) as f64 / pps);
        self.does_live(Kind::Drag, CMD);
        let points = self.snap_points(true, true);
        let (start, end) = match zone {
            XZone::EdgeL => (self.place_near(x.start + dt, snap, &points).min(x.end), x.end),
            XZone::EdgeR => (x.start, self.place_near(x.end + dt, snap, &points).max(x.start)),
            XZone::Body => {
                let by = self.place_near(x.start + dt, snap, &points) - x.start;
                (x.start + by, x.end + by)
            }
        };
        self.preview("crossfade.set", json!({ "earlier": x.earlier.to_string(), "start": start, "end": end }));
    }

    /// Turns the drag so far into the action it stands for, and previews that.
    pub(super) fn apply_drag(&mut self, p: Pos2, snap: bool, slip: bool) {
        let (pps, lanes) = (self.pps, self.lanes);
        let Press::Item { zone, at, orig, moved, copy, bent, .. } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (zone, orig, copy) = (*zone, orig.clone(), *copy);
        let dt = (p.x - at.x) as f64 / pps;
        let dy = p.y - at.y;
        let press_y = at.y;
        let bend = fade_bend(bent, dy, if zone == Zone::FadeIn { orig.fade_in.bend } else { orig.fade_out.bend });
        self.does_live(Kind::Drag, CMD | CTRL);
        match zone {
            Zone::Body if slip => self.preview("item.slip_by", json!({ "seconds": dt })),
            Zone::Body => {
                let start = self.moved_start(&orig, dt, snap);
                // Rows are of different heights: the row the pointer is in, from the one it was
                // pressed in.
                let tracks = self.row_at_y(lanes, p.y) as f32 - self.row_at_y(lanes, press_y) as f32;
                let id = if copy { "item.duplicate_to" } else { "item.move_by" };
                self.preview(id, json!({ "seconds": start - orig.start, "tracks": tracks }));
            }
            Zone::TrimL => {
                let points = [self.snap_points(true, true), self.shown_transients(&orig)].concat();
                let start = self.place_near(orig.start + dt, snap, &points);
                self.preview("item.trim_by", json!({ "start": start - orig.start }));
            }
            Zone::TrimR => {
                let points = [self.snap_points(true, true), self.shown_transients(&orig)].concat();
                let end = self.place_near(orig.end() + dt, snap, &points);
                self.preview("item.trim_by", json!({ "end": end - orig.end() }));
            }
            Zone::FadeIn => self.preview("item.set_fade_in", fade_args((orig.fade_in.len + dt).max(0.0), bend)),
            Zone::FadeOut => self.preview("item.set_fade_out", fade_args((orig.fade_out.len - dt).max(0.0), bend)),
            // A tenth of a decibel per point, and every selected piece by as much (DESIGN §7).
            Zone::Gain => {
                let db = (orig.gain_db - dy as f64 * 0.1).clamp(-60.0, 24.0) - orig.gain_db;
                self.preview("item.adjust_gain", json!({ "db": db }));
            }
        }
    }

    /// What the rubber band `band` touches, in lanes at `lanes`: the items of tracks' own
    /// rows (with takes, those of every take there, shown or not) and of the lane rows shown
    /// under them.
    fn touched(&self, band: Rect, lanes: Rect) -> BTreeSet<ItemId> {
        let time = |x: f32| self.time_of(lanes, x);
        let (t0, t1) = (time(band.left()), time(band.right()));
        let (y0, y1) = (band.top() - lanes.top() + self.scroll_y, band.bottom() - lanes.top() + self.scroll_y);
        let over = |a: f32, len: f32| a < y1 && a + len > y0;
        let across = |i: &Item| i.start < t1 && i.end() > t0;
        let mut items = BTreeSet::new();
        for row in self.track_rows() {
            let Some(track) = self.session.project().track(row.track) else { continue };
            if over(row.top, row.h) {
                // With takes, the own row stands for all of them: what lies there in every lane.
                items.extend(track.items().filter(|i| across(i)).map(|i| i.id));
            }
            for (n, id) in row.lanes.iter().enumerate() {
                let Some(lane) = track.lane(*id) else { continue };
                if over(row.lane_top(n), row.lane_h(n)) {
                    items.extend(lane.items.iter().filter(|i| across(i)).map(|i| i.id));
                }
            }
        }
        items
    }

    /// Follows a drag from empty space: the band grows with the
    /// pointer and what it touches is selected, in addition to what was selected at the
    /// press when `add`.
    pub(super) fn drag_band(&mut self, p: Pos2, lanes: Rect, add: bool) {
        let Press::Empty { at, moved, base } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        // The anchor keeps its place in time and row when the view scrolls, also out of sight;
        // the pointer's end is where it is in the lanes.
        let (band, base) = (Rect::from_two_pos(*at, p.clamp(lanes.min, lanes.max)), base.clone());
        self.does_live(Kind::Drag, SHIFT | CMD);
        let mut items = self.touched(band, lanes);
        // A band with no item in it takes the automation points it holds instead.
        self.autos.points = if items.is_empty() { self.auto_points_in(band, lanes) } else { Default::default() };
        if add {
            items.extend(base);
        }
        self.session.view_mut().selection.items = items;
    }
}
