//! The pointer in the timeline: which zone a press goes to, following drags, letting go,
//! and the cursor. Files dropped on it are `ghost.rs`'s.

use super::{Frame, Pointed, Press, Release, XZone, Zone};
use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::{ALT, CMD};
use crate::kit::pencil::Does;
use eframe::egui::{self, CursorIcon, Pos2};
use moody_model::{AutoOwner, AutoTarget, FadeShape, ItemId};
use serde_json::{Value, json};

/// Something a press may land on: whether it took the press.
type PressZone = fn(&mut App, &Frame, Pos2) -> bool;

/// Where a press goes: to the first of these that takes it, so that where zones overlap
/// the earlier one wins. A new kind of press goes in here, in its place.
const PRESS_ORDER: [PressZone; 19] = [
    // The headers' right edge, from the ruler to the foot: over the foot's last points, the
    // lower edges and the lanes' labels, and never in the lanes.
    App::press_header_edge,
    // The foot of the track list, over the headers it is drawn over.
    App::press_foot,
    // The master's and the monitor's rows, pinned over the tracks: every press under the
    // tracks' area is theirs, so that none reaches a track scrolled beneath.
    App::press_pinned,
    // The ruler: the range's markers and band, the playhead.
    App::press_ruler,
    // The lower edges of the Tempo lane's header and of the tracks' headers.
    App::press_tempo_grip_zone,
    App::press_track_grip,
    // The lower edges of the automation rows and the take rows, over their controls.
    App::press_row_edge,
    // A comment's pin, over the item or the header it is on (`comments.rs`).
    |app: &mut App, f: &Frame, p: Pos2| app.press_comment_pin(p, f.lanes, f.mods),
    App::press_folder,
    // Automation rows, header and lane (`auto.rs`).
    App::press_automation,
    // A take row's header, else a track's.
    App::press_headers,
    // `⇧⌥` draws the range anywhere in the lanes but the automation rows (`range.rs`).
    App::press_range_pencil,
    // Lane rows (`takes.rs`).
    App::press_take_zone,
    // The cut between two pieces in the row of a track with takes, before their edges.
    App::press_cut,
    App::press_crossfade,
    App::press_item,
    // A block of a folder's overview, where no item of the folder's own is (`overview.rs`).
    App::press_block,
    // The `⌥` pencil's empty MIDI item (`notes.rs`).
    App::press_draw_midi,
    App::press_empty,
];

impl App {
    /// A press at `p`, given to the first zone that takes it.
    pub(super) fn press(&mut self, f: &Frame, p: Pos2) {
        self.finer = crate::finer::Finer::new(p, f.mods.shift);
        // The box a row's selected value is typed in keeps a press on it; one elsewhere ends
        // the typing as Return does, and goes on to what it was on.
        if let Some((id, _)) = &self.autos.typing {
            let row = self.auto_rows(f.lanes).into_iter().find(|r| r.lane == *id);
            if row.is_some_and(|row| self.auto_typing_rect(&row).contains(p)) {
                self.press_on(crate::gestures::automation::TYPED);
                self.does(crate::gestures::Kind::Click);
                return;
            }
            self.finish_auto_value(true);
        }
        PRESS_ORDER.iter().any(|zone| zone(self, f, p));
    }

    /// A press on the lower edge of the Tempo lane's header, unless a name is being edited.
    fn press_tempo_grip_zone(&mut self, f: &Frame, p: Pos2) -> bool {
        let on = self.tempo_grip_at(f.lanes, p) && self.rename.is_none();
        if on {
            self.press_tempo_grip(p, f.now);
        }
        on
    }

    fn press_take_zone(&mut self, f: &Frame, p: Pos2) -> bool {
        // `⌘⌥` stretches a take in its row as an item in its own (`#tools`).
        let m = f.mods;
        if m.alt
            && m.command
            && !m.shift
            && !m.ctrl
            && let Some((id, zone)) = self.lane_zone_at(p, f.lanes).or_else(|| self.lane_hit(p, f.lanes))
            && self.session.project().item(id).is_some_and(|found| found.item.source().is_some())
        {
            self.press_stretch(f, p, id, zone);
            return true;
        }
        self.press_takes(p, f.lanes, f.snap, f.mods)
    }

    /// Follows the pointer while the button is down: each follows only the press it is for.
    pub(super) fn drag(&mut self, f: &Frame, p: Pos2) {
        let (lanes, snap, mods) = (f.lanes, f.snap, f.mods);
        self.apply_drag(p, snap, mods.ctrl);
        self.drag_block(p, snap);
        self.drag_crossfade(p, snap);
        self.drag_cut(p, snap);
        self.drag_range(p, lanes, snap);
        self.drag_draw_midi(p, lanes, snap);
        self.drag_header(p, lanes, &f.rows);
        self.drag_grip(p);
        self.drag_row_edge(p);
        self.drag_auto_value(p, mods.shift);
        self.drag_header_edge(p);
        self.drag_pan(p, mods.shift);
        self.drag_pinned(p, mods.shift);
        self.drag_pinned_grip(p);
        self.drag_switch(f, p);
        self.drag_tempo_grip(p);
        self.drag_takes(p, lanes, snap, mods.ctrl);
        self.drag_band(p, lanes, mods.shift || mods.command);
        self.drag_automation(p, lanes, snap, mods);
        self.drag_stretch(p, snap);
        self.drag_listen(f, p);
    }

    /// Lets go of the press: a click that never became a drag does what a click does, and
    /// what a drag previewed is committed.
    pub(super) fn release(&mut self, f: &Frame) {
        let now = f.now;
        let cycle = self.fade_cycle(now);
        self.release_listen();
        let press = std::mem::replace(&mut self.press, Press::None);
        self.release_automation(&press, f);
        self.release_stretch(&press);
        self.release_pinned(&press);
        match press {
            // A rubber band has selected what it touched as it went.
            Press::Empty { moved: true, .. } => {}
            Press::Empty { at: p, .. } => {
                self.does_live(Kind::Click, CMD);
                let at = self.place_near(self.time_of(f.lanes, p.x), f.snap, &self.snap_points(false, false));
                self.act("select.none", Value::Null);
                self.act("cursor.set", json!({ "seconds": at }));
                self.click_below(f, p);
            }
            Press::DrawMidi { track, from, moved: false, .. } => self.click_draw_midi(track, from),
            // A click on a block of several selected leaves just its items selected.
            Press::Block { folder, zone, items, moved: false, release, at, .. } => {
                self.does_live(Kind::Click, ALT);
                let selection = &mut self.session.view_mut().selection;
                let plain = matches!(release, Release::Only) && !f.mods.alt;
                let level = zone == Zone::Gain;
                match release {
                    Release::Only => selection.items = items.into_iter().collect(),
                    Release::Remove => selection.items.retain(|id| !items.contains(id)),
                    Release::Keep => {}
                }
                // `⌥` on the body cuts all under it, as on an item.
                let body = !matches!(zone, Zone::TrimL | Zone::TrimR | Zone::Gain);
                if body && f.mods.alt && !(f.mods.command || f.mods.shift || f.mods.ctrl) {
                    let t = self.place_near(self.time_of(f.lanes, at.x), f.snap, &self.snap_points(true, true));
                    self.act("item.split_at", json!({ "seconds": t, "exact": !f.snap }));
                }
                // A second plain click soon after the first folds or unfolds the folder; on
                // the level handle it puts the levels back to 0 dB, as on an item.
                match self.block_click.take().filter(|_| plain) {
                    _ if !plain => {}
                    Some((last, at)) if last == folder && now - at < 0.5 && level => {
                        self.does_live(Kind::Double, ALT);
                        self.act("item.set_gain", json!({ "db": 0.0 }))
                    }
                    Some((last, at)) if last == folder && now - at < 0.5 => {
                        self.does_live(Kind::Double, ALT);
                        self.act("track.toggle_folded", json!({ "track": folder.to_string() }))
                    }
                    _ => self.block_click = Some((folder, now)),
                }
            }
            // A handle worked on the items at its edge; the block stays what is selected.
            Press::Block { items, copy, moved: true, .. } => self.end_block_drag(items, copy),
            Press::Range { moved: false, click_clears: true, .. } => {
                self.does(Kind::Click);
                self.act("range.clear", Value::Null)
            }
            Press::Range { moved: false, click_toggles: true, .. } => {
                self.does(Kind::Click);
                self.act("range.toggle", Value::Null)
            }
            // A click on one of several selected headers selects just that one; a drag
            // takes them all, the pressed one being one of them.
            Press::Header { track, moved: false, name, .. } => self.click_header(track, name, now),
            Press::Header { moved: true, drop: None, .. } => self.header_click = None,
            Press::Header { drop: Some(drop), .. } => self.drop_headers(drop),
            // A lane the pan wrote in touch goes back to its curve.
            Press::Pan { track, gain, .. } => {
                let target = if gain.is_some() { AutoTarget::Gain } else { AutoTarget::Pan };
                self.let_go(AutoOwner::Track(track), &target)
            }
            // An `⌥`-click beside the takes of a lane row places the playhead.
            Press::Swipe { moved: false, from, .. } => {
                self.does(Kind::Click);
                self.act("cursor.set", json!({ "seconds": from }));
            }
            // A second click on a crossfade soon after the first cycles its shape.
            Press::Crossfade { x, moved: false, .. } => {
                self.does_live(Kind::Click, ALT);
                self.click_crossfade(x.earlier, None, f.mods.alt, now)
            }
            // As on the crossfade at a cut; a cut without one has no shape.
            Press::Cut { cut, moved: false, .. } if cut.fade > 0.0 => {
                self.does_live(Kind::Click, ALT);
                self.click_crossfade(cut.left, Some(cut.right), f.mods.alt, now)
            }
            // The press selected the two pieces, and that is all a click on it does.
            Press::Cut { moved: false, .. } => self.does(Kind::Click),
            // `⌥` alone, let go where it was pressed: the item is cut there; the later piece
            // stays selected.
            Press::Item { moved: false, cut: Some((at, items)), .. } => {
                self.does(Kind::Click);
                self.session.view_mut().selection.items = items;
                self.act("item.split_at", json!({ "seconds": at, "exact": !f.snap }));
            }
            // A plain click on one of several selected items selects just that one.
            // A double click on the level handle puts the level back to 0 dB, for every
            // selected item as a drag there changes them all; the selection stays.
            Press::Item { id, zone: Zone::Gain, moved: false, release, .. } if !f.mods.alt => {
                self.does_live(Kind::Click, ALT);
                // `⌘` takes one that was selected out again, as on the body.
                if release == Release::Remove {
                    self.session.view_mut().selection.items.remove(&id);
                }
                if self.editor.item_click.second(id, now) {
                    self.does_live(Kind::Double, ALT);
                    if !self.session.view().selection.items.contains(&id) {
                        self.session.view_mut().selection.items = [id].into();
                    }
                    self.act("item.set_gain", json!({ "db": 0.0 }));
                }
                self.editor.focused = false;
            }
            Press::Item { id, moved: false, release, .. } | Press::TakeMove { id, moved: false, release, .. } => {
                // `⌥`-click on a take in its lane chooses it (C-2): it plays over its own
                // length, or, playing already, is glued to the pieces beside it that carry on.
                // (In a track's own row `⌥` alone cuts, above.) A plain double click on a MIDI
                // item opens the Editor on it.
                self.does_live(Kind::Click, ALT);
                if f.mods.alt {
                    if !f.mods.command {
                        self.act("lanes.choose", json!({ "item": id.to_string() }));
                    }
                } else if self.clicked_item(id, now) {
                    self.does_live(Kind::Double, ALT);
                }
                self.editor.focused = false;
                let selection = &mut self.session.view_mut().selection;
                match release {
                    Release::Only => selection.items = [id].into(),
                    Release::Remove => _ = selection.items.remove(&id),
                    Release::Keep => {}
                }
            }
            _ => {}
        }
        if let Some((id, inward, fade)) = cycle {
            self.does_live(Kind::Double, ALT);
            let (len, shape) = (fade.len, fade.shape.next().name());
            let which = if inward { "set_fade_in" } else { "set_fade_out" };
            self.session.view_mut().selection.items = [id].into();
            self.act(&format!("item.{which}"), json!({ "seconds": len, "shape": shape }));
        }
        self.session.commit_preview();
    }

    /// A click on the empty space under the last track, in the lanes or the headers: the
    /// second of a double click adds a track at the bottom of the list.
    pub(super) fn click_below(&mut self, f: &Frame, p: Pos2) {
        if self.row_at_y(f.lanes, p.y) < f.rows.len() {
            return self.below_click.forget();
        }
        if self.below_click.second((), f.now) {
            self.does(Kind::Double);
            self.session.view_mut().selection.tracks.clear();
            self.act("track.add", Value::Null);
        }
    }

    /// A click on the crossfade after the item `earlier`: a second one soon after the
    /// first cycles its shape. Both items are selected, which is what the action works on.
    /// With `⌥` the second click takes the crossfade away instead: at a cut (`right`) the
    /// pieces meet on it again, between two items of a lane the overlap goes.
    fn click_crossfade(&mut self, earlier: ItemId, right: Option<ItemId>, alt: bool, now: f64) {
        match self.crossfade_click.take() {
            Some((last, at)) if alt && last == earlier && now - at < 0.5 => {
                self.does_live(Kind::Double, ALT);
                match right {
                    Some(right) => self.act(
                        "lanes.set_cut_fade",
                        json!({ "left": earlier.to_string(), "right": right.to_string(), "seconds": 0.0 }),
                    ),
                    None => self.act("crossfade.set_length", json!({ "seconds": 0.0 })),
                }
            }
            Some((last, at)) if last == earlier && now - at < 0.5 => {
                self.does_live(Kind::Double, ALT);
                let shape = self.session.project().item(earlier).map(|found| found.item.fade_out.shape);
                // Two shapes for a crossfade; one that came from an item's fade goes to equal-power.
                let next = if shape == Some(FadeShape::EqualPower) { "linear" } else { "equal_power" };
                self.act("crossfade.set_shape", json!({ "shape": next }));
            }
            _ => self.crossfade_click = Some((earlier, now)),
        }
    }

    /// A second click soon after the first on a fade's handle, or on the corner of
    /// something that has a fade there, cycles the shape of that fade: the fade to cycle,
    /// when this release is that second click.
    fn fade_cycle(&mut self, now: f64) -> Option<(ItemId, bool, moody_model::Fade)> {
        let fade_click = match &self.press {
            Press::Item { id, zone: zone @ (Zone::FadeIn | Zone::FadeOut), moved: false, orig, cut: None, .. } => {
                let inward = *zone == Zone::FadeIn;
                Some((*id, inward, if inward { orig.fade_in } else { orig.fade_out }))
            }
            _ => None,
        };
        match (fade_click.filter(|(_, _, fade)| fade.len > 0.0), self.fade_click.take()) {
            (Some(click), Some((target, inward, at))) if (target, inward) == (click.0, click.1) && now - at < 0.5 => Some(click),
            (Some((target, inward, _)), _) => {
                self.fade_click = Some((target, inward, now));
                None
            }
            (None, _) => None,
        }
    }

    /// What a press with `⌥` (or `⌃` on an item) would do where the pointer rests, for the
    /// badge beside it (`kit::pencil`): as the press handlers decide it (`#tools`).
    pub(super) fn pencil_at(&self, f: &Frame) -> Option<Does> {
        let (m, p) = (f.mods, f.over?);
        if !matches!(self.press, Press::None) || !f.lanes.contains(p) {
            return None;
        }
        // `⌃` alone on an item: an audio item's edge stretches, a body slips (a take's in its
        // row too).
        if m.ctrl && !(m.alt || m.shift || m.mac_cmd) {
            if self.auto_row_at(f.lanes, p).is_some() {
                return None;
            }
            if let Some((_, zone)) = self.lane_hit(p, f.lanes) {
                return (zone == Zone::Body).then_some(Does::Slip);
            }
            let hit = f.hits.item.as_ref()?;
            let audio = self.session.project().item(hit.item).is_some_and(|found| found.item.source().is_some());
            return match hit.zone {
                Zone::TrimL | Zone::TrimR => audio.then_some(Does::Stretch),
                Zone::Body => Some(Does::Slip),
                _ => None,
            };
        }
        if !m.alt || m.ctrl {
            return None;
        }
        if let Some(row) = self.auto_row_at(f.lanes, p) {
            let on_point = self.auto_point_at(&row, p).is_some();
            return match (m.shift, m.command) {
                (false, false) if on_point => Some(Does::Erase),
                (false, false) if self.auto_segment_at(&row, p).is_none() => Some(Does::Draw),
                _ => None,
            };
        }
        if m.shift {
            return Some(Does::Range);
        }
        if self.lane_hit(p, f.lanes).is_some() || self.lane_zone_at(p, f.lanes).is_some() {
            return None;
        }
        if let Some(hit) = &f.hits.item {
            let audio = self.session.project().item(hit.item).is_some_and(|found| found.item.source().is_some());
            return match m.command {
                true => audio.then_some(Does::Stretch),
                false => Some(Does::Cut),
            };
        }
        let own_row = self.spot(p.y - f.lanes.top() + self.scroll_y).is_some_and(|spot| spot.lane.is_none());
        let midi = f.track_at(self, p).and_then(|t| self.session.project().track(t)).is_some_and(moody_model::Track::takes_midi);
        (own_row && midi).then_some(Does::Draw)
    }

    /// The cursor for what is held, or else for what the pointer is over.
    pub(super) fn set_cursor(&self, ctx: &egui::Context, f: &Frame, z: &Pointed) {
        let (lanes, over) = (f.lanes, f.over);
        // Over the body of an item in a lane row a drag would choose it for the comp: the
        // pointing hand. The open hand once it is lifted, or while `⌥` or `⌃` would copy or
        // slip it.
        let on_take = matches!(self.press, Press::None)
            && over.and_then(|p| self.lane_hit(p, lanes)).is_some_and(|(_, zone)| zone == Zone::Body);
        let moves = f.mods.alt || (f.mods.ctrl && !f.mods.mac_cmd);
        let lifted = matches!(self.press, Press::TakeMove { moved: true, .. } | Press::TakeMove { copy: true, .. });
        let take_grab = lifted || (moves && (on_take || matches!(self.press, Press::TakeMove { .. })));
        let take_choose = !take_grab && (on_take || matches!(self.press, Press::TakeMove { .. }));
        let grip = matches!(self.press, Press::Grip { .. } | Press::TempoGrip { .. } | Press::RowEdge { .. } | Press::PinGrip(_))
            || (matches!(self.press, Press::None) && f.below.is_some_and(|p| self.on_pinned_grip(p)))
            || (matches!(self.press, Press::None)
                && over.is_some_and(|p| {
                    self.grip_at(lanes, p).is_some() || self.tempo_grip_at(lanes, p) || self.row_edge_at(lanes, p).is_some()
                }));
        // An automation row's value bar is dragged sideways.
        let bar = matches!(self.press, Press::AutoValue { .. })
            || (matches!(self.press, Press::None)
                && over
                    .filter(|p| p.x < lanes.left())
                    .and_then(|p| {
                        self.auto_row_at(lanes, p).filter(|r| !r.frozen && r.bar.expand2(egui::vec2(0.0, 4.0)).contains(p))
                    })
                    .is_some());
        let edge = matches!(self.press, Press::HeaderEdge { .. })
            || (matches!(self.press, Press::None) && over.or(f.below).is_some_and(|p| self.edge_at(lanes, p)));
        let pan = matches!(self.press, Press::Pan { gain: None, .. })
            || (matches!(self.press, Press::None) && over.is_some_and(|p| self.pan_at(f, p).is_some()));
        // The level is dragged sideways, its thin meter up and down; its clip mark is clicked.
        let level = match self.press {
            Press::Pan { gain: Some(drag), .. } => Some(drag.up),
            Press::None => over.and_then(|p| self.level_at(f, p).filter(|h| !h.clip.contains(p))).map(|h| h.thin()),
            _ => None,
        };
        // A pinned level is dragged as a track's: sideways, or up and down on the thin meter.
        let level = level.or(match self.press {
            Press::PinLevel(held) => Some(held.drag.up),
            Press::None => f.below.and_then(|p| self.pinned_level_at(p)),
            _ => None,
        });
        // On an automation lane: a point to grab, or what goes up and down: the curve that
        // `⌥` bends, the line a plain drag lifts, a handle of the box round the selected points.
        let auto = over.filter(|p| lanes.contains(*p) && matches!(self.press, Press::None)).and_then(|p| {
            let row = self.auto_row_at(lanes, p)?;
            if self.auto_handle_at(&row, p).is_some() {
                return Some((false, true));
            }
            let point = self.auto_point_at(&row, p).is_some();
            let vertical = match f.mods.alt {
                true => self.auto_segment_at(&row, p).is_some(),
                false => !point && !row.frozen && self.auto_line_at(&row, p).is_some(),
            };
            Some((point, vertical))
        });
        if edge {
            ctx.set_cursor_icon(CursorIcon::ResizeColumn);
        } else if matches!(self.press, Press::AutoPoints { moved: true, .. }) {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if matches!(self.press, Press::AutoBend { .. } | Press::AutoLift { .. } | Press::AutoShape { .. })
            || matches!(auto, Some((false, true)))
        {
            // `⌥` on the curve between two points bends it; plain, the line lifts.
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        } else if matches!(auto, Some((true, _))) {
            ctx.set_cursor_icon(CursorIcon::Grab);
        } else if grip || pan || level == Some(true) {
            // The pan is a knob, which turns up as well as right.
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        } else if level == Some(false) || bar {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if let Some(zone) = z.x_zone {
            ctx.set_cursor_icon(if zone == XZone::Body { CursorIcon::Grab } else { CursorIcon::ResizeHorizontal });
        } else if z.cut.is_some() {
            // A cut is moved sideways, as an edge is.
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if take_grab {
            ctx.set_cursor_icon(CursorIcon::Grab);
        } else if take_choose || matches!(self.press, Press::Swipe { .. }) {
            // The pointing hand, wherever a swipe can begin.
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        } else if over.is_some_and(|p| self.stretch_grip(f, p)) {
            // An edge or a warp marker a press would take hold of: before the item's zone, as
            // a marker's foot lies in its body.
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if let Some(zone) = z.active_zone {
            ctx.set_cursor_icon(match zone {
                Zone::Body => CursorIcon::Grab,
                Zone::TrimL | Zone::TrimR => CursorIcon::ResizeHorizontal,
                Zone::FadeIn | Zone::FadeOut => CursorIcon::Crosshair,
                Zone::Gain => CursorIcon::ResizeVertical,
            });
        } else if over.is_some_and(|p| self.marker_at(p, lanes).is_some())
            || (matches!(self.press, Press::Range { click_clears: false, .. }) && over.is_some_and(|p| p.y < lanes.top()))
        {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }
}
