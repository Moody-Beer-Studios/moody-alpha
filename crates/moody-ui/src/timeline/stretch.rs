//! Stretching (D-10, design page `#tools`): `⌘⌥` on an audio item is the stretch's press.
//! An edge dragged stretches the whole item, its ratio written beside the pointer (`⌃` on an
//! edge does that too); a click adds a warp marker there (on a transient when transients are
//! shown and one is near), a drag on a marker takes the audio under it along while its
//! neighbours stay, a drag in the body where there is no marker adds one there and drags it,
//! and a click on a marker, let go where it was, removes it. A marker's foot is taken hold
//! of without `⌘`, and `⌥` alone there removes it at once. Each
//! gesture is one action, one undo step. The markers are drawn whenever an item has them,
//! as lines in the accent colour with a handle at the foot: unlike transients, which are
//! thin, in the text colour, with a notch at the top.

use super::draw::Paint;
use super::{Frame, Press, Zone};
use crate::app::App;
use crate::gestures::CMD;
use crate::gestures::{Kind, lanes};
use eframe::egui::{Color32, FontId, Mesh, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::{Item, ItemId};
use serde_json::json;

/// How near a marker a press takes hold of it, points.
const GRAB: f32 = 4.0;

/// What a stretch's press took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WarpGrab {
    /// The warp marker that was at this time; `click_removes` when it was a `⌘⌥`-press,
    /// which takes it away if let go where it was.
    Marker { at: f64, click_removes: bool },
    /// The item's left edge (`true`) or right edge.
    Edge(bool),
    /// The body, at this time, where there is no marker.
    Body(f64),
}

impl App {
    /// The warp markers of `item` as times on the timeline.
    pub(crate) fn warp_markers(item: &Item) -> Vec<f64> {
        moody_core::warp::markers(item).into_iter().map(|(t, _)| t).collect()
    }

    /// The marker of `item` within `GRAB` points of `x` on screen, as a time.
    fn marker_near(&self, lanes: Rect, item: &Item, x: f32) -> Option<f64> {
        let near = Self::warp_markers(item).into_iter().map(|t| (t, (self.x_of(lanes, t) - x).abs()));
        near.filter(|(_, d)| *d <= GRAB).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(t, _)| t)
    }

    /// The marker of `item` whose handle, the square at its foot, is under `p`, as a time:
    /// what a press without `⌘` takes hold of (`#tools`). Within `GRAB` points sideways and the
    /// lowest `FOOT` points of the row.
    pub(super) fn marker_foot(&self, lanes: Rect, item: &Item, p: Pos2) -> Option<f64> {
        const FOOT: f32 = 10.0;
        let y = p.y - lanes.top() + self.scroll_y;
        let spot = self.spot(y).filter(|spot| spot.lane.is_none())?;
        let row = self.track_rows().get(spot.row).map(|r| r.top + r.h)?;
        (y >= row - FOOT).then(|| self.marker_near(lanes, item, p.x)).flatten()
    }

    /// A stretch's press on an item.
    pub(super) fn press_stretch(&mut self, f: &Frame, p: Pos2, id: ItemId, zone: Zone) {
        let Some(item) = self.session.project().item(id).map(|found| found.item.clone()) else { return };
        if item.source().is_none() {
            self.message = "only audio is stretched".into();
            return;
        }
        let marker = self.marker_near(f.lanes, &item, p.x);
        // `⌘⌥` is Moody's own stretch, not a drag REAPER's keys would turn into a copy or a slip.
        let stretch = f.mods.alt && f.mods.command;
        match (marker, stretch) {
            (Some(_), _) => self.press_on(lanes::WARP_MARKER),
            (None, true) => self.press_on_as_pressed(super::items::item_place(zone)),
            (None, false) => self.press_on(super::items::item_place(zone)),
        }
        let selection = &mut self.session.view_mut().selection;
        selection.items = [id].into();
        let grab = match (marker, zone) {
            // `⌥` alone on its foot takes it away at once; `⌘⌥` takes hold of it, so that it
            // can be dragged, and removes it only when let go where it was.
            (Some(t), _) if f.mods.alt && !stretch => {
                self.does(Kind::Click);
                self.act("item.remove_warp_marker", json!({ "item": id.to_string(), "at": t }));
                return;
            }
            (Some(t), _) => WarpGrab::Marker { at: t, click_removes: stretch },
            (None, Zone::TrimL) => WarpGrab::Edge(true),
            (None, Zone::TrimR) => WarpGrab::Edge(false),
            (None, _) => {
                // On a transient when they are shown and one is near: that is where a
                // marker is wanted.
                let t = self.time_of(f.lanes, p.x);
                WarpGrab::Body(self.magnet(t, &self.shown_transients(&item)).unwrap_or(t))
            }
        };
        self.press = Press::Warp { id, at: p, orig: Box::new(item), grab, moved: false };
    }

    /// Follows a stretch's drag, as a preview.
    pub(super) fn drag_stretch(&mut self, p: Pos2, snap: bool) {
        let pps = self.pps;
        let Press::Warp { id, at, orig, grab, moved } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (id, orig, grab, dt) = (id.to_string(), orig.clone(), *grab, (p.x - at.x) as f64 / pps);
        match grab {
            // Taken hold of with `⌘⌥`: it stays that drag when `⌘` is let go to snap it.
            WarpGrab::Marker { click_removes: true, .. } => self.does(Kind::Drag),
            _ => self.does_live(Kind::Drag, CMD),
        }
        let points = self.snap_points(true, true);
        match grab {
            WarpGrab::Marker { at: from, .. } | WarpGrab::Body(from) => {
                let to = self.place_near(from + dt, snap, &points);
                self.preview("item.move_warp_marker", json!({ "item": id, "from": from, "to": to }));
            }
            WarpGrab::Edge(left) => {
                let (start, end) = match left {
                    true => (self.place_near(orig.start + dt, snap, &points).min(orig.end() - 0.01), orig.end()),
                    false => (orig.start, self.place_near(orig.end() + dt, snap, &points).max(orig.start + 0.01)),
                };
                self.preview("item.stretch_to", json!({ "item": id, "start": start, "end": end }));
            }
        }
    }

    /// Lets go of a stretch's press that never became a drag: a click in the
    /// body adds a marker there, a `⌘⌥`-click on one removes it.
    pub(super) fn release_stretch(&mut self, press: &Press) {
        match press {
            Press::Warp { id, grab: WarpGrab::Body(t), moved: false, .. } => {
                self.does(Kind::Click);
                self.act("item.add_warp_marker", json!({ "item": id.to_string(), "at": t }));
            }
            Press::Warp { id, grab: WarpGrab::Marker { at, click_removes: true }, moved: false, .. } => {
                self.does(Kind::Click);
                self.act("item.remove_warp_marker", json!({ "item": id.to_string(), "at": at }));
            }
            _ => {}
        }
    }

    /// Whether a press at `p` would take hold of a warp marker (by its foot, or anywhere
    /// down it with `⌘⌥`), or is holding a marker or an edge.
    pub(super) fn stretch_grip(&self, f: &Frame, p: Pos2) -> bool {
        let m = f.mods;
        if matches!(self.press, Press::None)
            && let Some(hit) = &f.hits.item
            && let Some(found) = self.session.project().item(hit.item)
            && found.item.source().is_some()
            && !m.shift
            && !m.ctrl
        {
            return match (m.alt, m.command) {
                (false, _) => self.marker_foot(f.lanes, found.item, p).is_some(),
                (true, true) => self.marker_near(f.lanes, found.item, p.x).is_some(),
                (true, false) => false,
            };
        }
        matches!(self.press, Press::Warp { .. })
    }

    /// The warp markers of an item drawn in `r`, into the frame's mesh over its waveform:
    /// a line in `ink` the height of the item with a small square at its foot. Only those
    /// in `span`, the part of the item on screen.
    pub(super) fn draw_warp_markers(&self, mesh: &mut Mesh, item: &Item, r: Rect, span: (f32, f32), ink: Color32) {
        for t in Self::warp_markers(item) {
            let x = ((r.left() + ((t - item.start) * self.pps) as f32) * 2.0).round() * 0.5;
            if x < span.0 || x > span.1 {
                continue;
            }
            let line = Rect::from_min_max(pos2(x - 0.75, r.top() + 1.0), pos2(x + 0.75, r.bottom()));
            mesh.add_colored_rect(line, ink);
            mesh.add_colored_rect(Rect::from_center_size(pos2(x, r.bottom() - 3.5), vec2(6.0, 6.0)), ink);
        }
    }

    /// While an edge is stretched: the item's ratio to what it plays,
    /// beside the pointer ("×1.50").
    pub(super) fn draw_stretch_ratio(&self, d: &Paint) {
        let Press::Warp { id, grab: WarpGrab::Edge(_), moved: true, .. } = &self.press else { return };
        let (Some(found), Some(p)) = (self.session.project().item(*id), d.f.hover) else { return };
        let ratio = moody_core::warp::stretch_of(found.item);
        let text = format!("×{ratio:.2}");
        let galley = d.lane_clip.layout_no_wrap(text, FontId::proportional(11.0), self.theme.text);
        let at = pos2(p.x + 12.0, p.y - galley.size().y - 6.0);
        let backing = Rect::from_min_size(at, galley.size()).expand2(vec2(4.0, 2.0));
        d.lane_clip.rect_filled(backing, 3.0, self.theme.panel);
        d.lane_clip.rect_stroke(backing, 3.0, Stroke::new(1.0, self.theme.accent), eframe::egui::StrokeKind::Inside);
        d.lane_clip.galley(at, galley, self.theme.text);
    }
}
