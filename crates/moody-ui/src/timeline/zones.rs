//! What is under the pointer in the lanes: the smart zones of an item, the
//! crossfades, and what the frame finds there before (`Hits`) and after (`Pointed`) the
//! input.

use super::{Frame, Hits, Pointed, Press};
use crate::app::App;
use eframe::egui::{Pos2, Rect, pos2};
use moody_model::{Crossfade, Cut, ItemId, Track, TrackId};

/// How far from a cut a press still takes hold of it, points: less than an edge's trim
/// zone, which begins beside it in a lane's own row.
pub(super) const CUT_R: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Zone {
    Body,
    TrimL,
    TrimR,
    FadeIn,
    FadeOut,
    Gain,
}

/// Items lower than this have no fade handles: they would be all corner. Trim and gain stay.
pub(super) const FADES_MIN_H: f32 = 24.0;
/// Nor have items narrower than this: the two corners would meet and leave no body in the
/// top band. Their ends trim over their whole height.
pub(super) const FADES_MIN_W: f32 = 48.0;
/// Items narrower than this are body only.
const ZONES_MIN_W: f32 = 24.0;
/// The gain zone needs an item wider than this.
const GAIN_MIN_W: f32 = 60.0;
/// A trim edge's width, at any height.
const TRIM_W: f32 = 6.0;
/// A fade corner's width and height, and the gain zone's height, before `zone_scale`.
const CORNER_W: f32 = 14.0;
const CORNER_H: f32 = 12.0;
const GAIN_H: f32 = 9.0;
/// The row height from which the fade and gain handles are full size, and the least they
/// shrink to.
const FULL_H: f32 = 40.0;
const SCALE_MIN: f32 = 0.6;

/// How much the fade and gain handles shrink on an item of height `h`: not at all from
/// 40 points up, which is what a track's own row has, and to 0.6 on a low take row.
fn zone_scale(h: f32) -> f32 {
    (h / FULL_H).clamp(SCALE_MIN, 1.0)
}

/// Whether an item of this size has fade handles.
fn has_fades(w: f32, h: f32) -> bool {
    w >= FADES_MIN_W && h >= FADES_MIN_H
}

/// Which smart zone of an item a point is in; `x`, `y` are from the item's top-left, `w`
/// is its width and `h` its height. Zones give way when the item is too small: gain first
/// when narrow, fades when low. One test for the rows of tracks and of takes alike.
pub(crate) fn zone_at(x: f32, y: f32, w: f32, h: f32) -> Zone {
    if w < ZONES_MIN_W {
        return Zone::Body;
    }
    let s = zone_scale(h);
    let fades = has_fades(w, h);
    if fades && y < CORNER_H * s && x < CORNER_W * s {
        Zone::FadeIn
    } else if fades && y < CORNER_H * s && x > w - CORNER_W * s {
        Zone::FadeOut
    } else if x < TRIM_W {
        Zone::TrimL
    } else if x > w - TRIM_W {
        Zone::TrimR
    } else if w > GAIN_MIN_W && y < GAIN_H * s && (x - w * 0.5).abs() < w * 0.2 {
        Zone::Gain
    } else {
        Zone::Body
    }
}

/// How far from a fade's handle a press still takes hold of it, points.
pub(super) const HANDLE_R: f32 = 6.0;

/// `zone_at`, with the handles of the fades an item has: `fade_in` and `fade_out` are their
/// lengths in points. A handle sits at the top, where its fade ends, and takes hold of
/// the fade before the trim and gain zones do; the corner still does when a fade has no
/// length, or the handle is somewhere else.
pub(crate) fn zone_with_fades(x: f32, y: f32, w: f32, h: f32, fade_in: f32, fade_out: f32) -> Zone {
    if has_fades(w, h) && y < CORNER_H * zone_scale(h) {
        if fade_in > 0.0 && (x - fade_in).abs() <= HANDLE_R {
            return Zone::FadeIn;
        }
        if fade_out > 0.0 && (x - (w - fade_out)).abs() <= HANDLE_R {
            return Zone::FadeOut;
        }
    }
    zone_at(x, y, w, h)
}

/// Where a zone is on an item drawn in `r`, as `zone_at` finds it: what lights up under
/// the pointer.
pub(crate) fn zone_rect(zone: Zone, r: Rect) -> Option<Rect> {
    let (x0, x1, y0, y1, w) = (r.left(), r.right(), r.top(), r.bottom(), r.width());
    let s = zone_scale(r.height());
    match zone {
        Zone::Body => None,
        Zone::TrimL => Some(Rect::from_min_max(pos2(x0, y0), pos2(x0 + TRIM_W, y1))),
        Zone::TrimR => Some(Rect::from_min_max(pos2(x1 - TRIM_W, y0), pos2(x1, y1))),
        Zone::FadeIn => Some(Rect::from_min_max(pos2(x0, y0), pos2(x0 + CORNER_W * s, y0 + CORNER_H * s))),
        Zone::FadeOut => Some(Rect::from_min_max(pos2(x1 - CORNER_W * s, y0), pos2(x1, y0 + CORNER_H * s))),
        Zone::Gain => Some(Rect::from_min_max(pos2(x0 + w * 0.3, y0), pos2(x0 + w * 0.7, y0 + GAIN_H * s))),
    }
}

/// Where on a crossfade a press landed: an edge trims one item, the body slides both.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum XZone {
    /// The start of the later item.
    EdgeL,
    /// The end of the earlier item.
    EdgeR,
    Body,
}

/// The crossfades of a track with one lane that are heard, which are the ones shown and
/// worked: an overlap with a muted item is no crossfade.
pub(super) fn shown_crossfades(track: &Track) -> Vec<Crossfade> {
    let muted = |id: ItemId| track.lanes[0].items.iter().any(|i| i.id == id && i.mute);
    track.lanes[0].crossfades().into_iter().filter(|x| !muted(x.earlier) && !muted(x.later)).collect()
}

pub(super) struct Hit {
    pub(super) item: ItemId,
    pub(super) zone: Zone,
    /// The track whose own row it is in, when that track has takes: the row stands for all
    /// of them, so a split there cuts every take.
    pub(super) takes: Option<TrackId>,
}

impl App {
    /// The item of a track's own row under `p`.
    pub(crate) fn item_hit(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)]) -> Option<ItemId> {
        self.hit(lanes, p, rows).map(|hit| hit.item)
    }

    fn hit(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)]) -> Option<Hit> {
        if !lanes.contains(p) {
            return None;
        }
        let y = p.y - lanes.top() + self.scroll_y;
        // Items are worked on in a track's own row. With takes, that row shows what
        // plays, and the item under the pointer is the one a piece that plays there is of.
        let row = self.spot(y).filter(|spot| spot.lane.is_none())?.row;
        let track = self.session.project().track(rows.get(row)?.0)?;
        let (top, h) = self.track_rows().get(row).map(|r| (r.top, r.h))?;
        // A folder's own items begin under the strip of its overview.
        let drop = super::overview::own_drop(track);
        let (top, h) = (top + drop, h - drop);
        if y < top {
            return None;
        }
        let t = self.time_of(lanes, p.x);
        // What the row draws is what a press finds: a lane heard alone, all of it.
        let alone = self.alone_on(track);
        let item = match track.has_takes() {
            true => {
                let piece = track.played(alone).into_iter().rfind(|p| t >= p.item.start && t < p.item.end());
                let Some(piece) = piece else {
                    // A muted piece shown dim where nothing plays: its edges there may not
                    // be its own, so only its body is taken.
                    let dim = track.beneath(alone).into_iter().find(|p| t >= p.item.start && t < p.item.end())?;
                    return Some(Hit { item: dim.item.id, zone: Zone::Body, takes: Some(track.id) });
                };
                track.items().find(|it| it.id == piece.item.id)?
            }
            // The last one drawn is on top.
            false => track.lanes[0].items.iter().rfind(|it| t >= it.start && t < it.end())?,
        };
        let x = ((t - item.start) * self.pps) as f32;
        let (fade_in, fade_out) = ((item.fade_in.len * self.pps) as f32, (item.fade_out.len * self.pps) as f32);
        let zone = zone_with_fades(x, y - top - 2.0, (item.len * self.pps) as f32, h - 5.0, fade_in, fade_out);
        Some(Hit { item: item.id, zone, takes: track.has_takes().then_some(track.id) })
    }

    /// The crossfade under `p`, and where on it: the overlap of two items on the lane of a
    /// track without takes. It takes precedence over the items' own zones.
    pub(crate) fn crossfade_at(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)]) -> Option<(Crossfade, XZone)> {
        if !lanes.contains(p) {
            return None;
        }
        let row = self.spot(p.y - lanes.top() + self.scroll_y).filter(|spot| spot.lane.is_none())?.row;
        let track = self.session.project().track(rows.get(row)?.0).filter(|track| !track.has_takes())?;
        let x = |t: f64| self.x_of(lanes, t);
        shown_crossfades(track).into_iter().find_map(|c| {
            let (x0, x1) = (x(c.start), x(c.end).max(x(c.start) + 2.0));
            if p.x < x0 - 3.0 || p.x > x1 + 3.0 {
                return None;
            }
            let (near0, near1) = ((p.x - x0).abs(), (p.x - x1).abs());
            let zone = match (near0 <= 3.0 && near0 <= near1, near1 <= 3.0) {
                (true, _) => XZone::EdgeL,
                (_, true) => XZone::EdgeR,
                _ => XZone::Body,
            };
            Some((c, zone))
        })
    }

    /// The cut under `p` in the own row of a track with takes (DESIGN §7): the line where
    /// two pieces that play meet, or anywhere on their crossfade.
    pub(crate) fn cut_at(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)]) -> Option<Cut> {
        if !lanes.contains(p) {
            return None;
        }
        let row = self.spot(p.y - lanes.top() + self.scroll_y).filter(|spot| spot.lane.is_none())?.row;
        let track = self.session.project().track(rows.get(row)?.0).filter(|track| track.has_takes())?;
        let off = |c: &Cut| {
            let (x, half) = (self.x_of(lanes, c.at), (c.fade * 0.5 * self.pps) as f32);
            ((p.x - x).abs() - half).max(0.0)
        };
        // A lane heard alone draws no cuts, so none is taken.
        if self.alone_on(track).is_some() {
            return None;
        }
        let cuts = track.cuts();
        let nearest = cuts.iter().min_by(|a, b| off(a).total_cmp(&off(b)))?;
        (off(nearest) <= CUT_R).then_some(*nearest)
    }

    /// What is under the pointer before the press, which the press, the cursor and the
    /// drawing all read. A crossfade and a cut already win over the item here.
    pub(super) fn hits(&self, f: &Frame) -> Hits {
        let (lanes, rows, over) = (f.lanes, &f.rows, f.over);
        let xhit = over.and_then(|p| self.crossfade_at(lanes, p, rows));
        let cut = over.and_then(|p| self.cut_at(lanes, p, rows));
        let hit = over.and_then(|p| self.hit(lanes, p, rows)).filter(|_| xhit.is_none() && cut.is_none());
        Hits { crossfade: xhit, cut, item: hit }
    }

    /// What the pointer is on once the input has been handled.
    pub(super) fn pointed(&self, f: &Frame) -> Pointed {
        let x_zone = match &self.press {
            Press::Crossfade { zone, .. } => Some(*zone),
            _ => f.hits.crossfade.map(|(_, zone)| zone),
        };
        let dragged_zone = match &self.press {
            Press::Item { zone, .. } => Some(*zone),
            _ => None,
        };
        // A selected block of a folder's overview has an item's handles.
        let block_zone = match &self.press {
            Press::Block { zone, .. } => Some(*zone),
            Press::None if f.hits.item.is_none() && f.hits.crossfade.is_none() => {
                f.over.and_then(|p| self.block_at(f.lanes, p)).map(|(.., zone)| zone)
            }
            _ => None,
        };
        let cut = match &self.press {
            Press::Cut { cut, .. } => Some(*cut),
            Press::None => f.hits.cut,
            _ => None,
        };
        // A swipe cuts the lanes under the pointer as it goes: those edges are not held.
        let swiping = matches!(self.press, Press::Swipe { .. });
        let lane_zone = f.over.filter(|_| !swiping).and_then(|p| self.lane_zone_at(p, f.lanes));
        let lane_edge = lane_zone.map(|(_, zone)| zone);
        let active_zone = dragged_zone.or(f.hits.item.as_ref().map(|h| h.zone)).or(lane_edge).or(block_zone);
        Pointed { x_zone, cut, dragged_zone, lane_zone, active_zone }
    }
}
