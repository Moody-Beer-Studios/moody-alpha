//! The arrow keys over a selection (`select.step`): the selection goes to the item, or the
//! automation point, beside the one selected; with nothing to step from, ← and → step the
//! playhead as `cursor.step` does.

use super::*;
use moody_model::{AutoId, ItemId};
use std::collections::BTreeSet;

/// Which way an arrow goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// A track's own row of items as the window shows it: its items by start, and its height
/// in the lanes.
struct NavRow {
    track: moody_model::TrackId,
    items: Vec<(ItemId, f64, f64)>,
    top: f32,
    h: f32,
}

impl App {
    /// `select.step`: the selection to the item or point beside it, `to` left, right, up or
    /// down; with `add` the one beside is added. Points go first, as Backspace takes them first.
    pub(super) fn step_selection(&mut self, args: &Value) {
        let way = match args.get("to").and_then(Value::as_str).unwrap_or("right") {
            "left" => Way::Left,
            "right" => Way::Right,
            "up" => Way::Up,
            "down" => Way::Down,
            other => return self.message = format!("select.step goes left, right, up or down, not \"{other}\""),
        };
        let add = args.get("add").and_then(Value::as_bool).unwrap_or(false);
        if self.step_points(way, add) || self.step_items(way, add) {
            return;
        }
        // Nothing selected to step from: the playhead, as the arrows did before.
        let steps = match way {
            Way::Left => -1,
            Way::Right => 1,
            Way::Up | Way::Down => return,
        };
        self.run_command(crate::commands::STEP, json!({ "steps": steps, "extend": add }));
    }

    /// The selected points of each lane shown to the point before or after them. Whether
    /// any point was selected (an arrow up or down leaves them as they are).
    fn step_points(&mut self, way: Way, add: bool) -> bool {
        let shown: Vec<AutoId> = self.track_rows().into_iter().flat_map(|r| r.autos).collect();
        let lanes: Vec<AutoId> = self.autos.points.keys().copied().filter(|lane| shown.contains(lane)).collect();
        let picked: Vec<(AutoId, BTreeSet<usize>)> =
            lanes.into_iter().map(|lane| (lane, self.auto_selected(lane))).filter(|(_, p)| !p.is_empty()).collect();
        if picked.is_empty() {
            return false;
        }
        let mut reveal: Option<f64> = None;
        for (lane, mut points) in picked {
            let Some((_, auto)) = self.auto_lane(lane) else { continue };
            let len = auto.points.len();
            let next = match way {
                Way::Left => points.first().and_then(|n| n.checked_sub(1)),
                Way::Right => points.last().map(|n| n + 1).filter(|n| *n < len),
                Way::Up | Way::Down => None,
            };
            let Some(next) = next else { continue };
            let t = auto.points[next].t;
            reveal = Some(match (reveal, way) {
                (Some(r), Way::Left) => r.min(t),
                (Some(r), _) => r.max(t),
                (None, _) => t,
            });
            if !add {
                points.clear();
            }
            points.insert(next);
            self.autos.points.insert(lane, points);
        }
        if let Some(t) = reveal {
            self.reveal_span(t, t, None);
        }
        true
    }

    /// The rows of items, top to bottom: each shown track's own row as it is drawn. A
    /// track with takes is stepped through by what plays (`Track::played`) and what lies
    /// muted and dim where nothing does (`Track::beneath`, so `M` can bring it back), its
    /// take lanes never: the rows under it are takes to choose from, not a place to walk.
    fn nav_rows(&self) -> Vec<NavRow> {
        let project = self.session.project();
        let mut out = Vec::new();
        for row in self.track_rows() {
            let Some(track) = project.track(row.track) else { continue };
            let span = |i: &moody_model::Item| (i.id, i.start, i.end());
            let mut items: Vec<(ItemId, f64, f64)> = match track.has_takes() {
                true => {
                    let alone = self.alone_on(track);
                    track.played(alone).iter().chain(&track.beneath(alone)).map(|piece| span(&piece.item)).collect()
                }
                false => track.items().map(span).collect(),
            };
            items.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            out.push(NavRow { track: row.track, items, top: row.top, h: row.h });
        }
        out
    }

    /// The selection to the item beside the selected one furthest that way. Whether an item
    /// shown was selected.
    fn step_items(&mut self, way: Way, add: bool) -> bool {
        let selected = self.session.view().selection.items.clone();
        let rows = self.nav_rows();
        // Each selected item on a shown track: its row, its span, and its place in the row
        // when the row shows it (a take that does not play is stepped from by its span).
        let project = self.session.project();
        let mut at: Vec<(usize, f64, f64, Option<usize>)> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let shown: Vec<(usize, &(ItemId, f64, f64))> =
                row.items.iter().enumerate().filter(|(_, i)| selected.contains(&i.0)).collect();
            at.extend(shown.iter().map(|(n, i)| (r, i.1, i.2, Some(*n))));
            let Some(track) = project.track(row.track) else { continue };
            let unseen = track.items().filter(|i| selected.contains(&i.id) && !shown.iter().any(|(_, s)| s.0 == i.id));
            at.extend(unseen.map(|i| (r, i.start, i.end(), None)));
        }
        let from = match way {
            Way::Left => at.iter().min_by(|a, b| a.1.total_cmp(&b.1)),
            Way::Right => at.iter().max_by(|a, b| a.1.total_cmp(&b.1)),
            Way::Up => at.iter().min_by_key(|a| a.0),
            Way::Down => at.iter().max_by_key(|a| a.0),
        };
        let Some(&(r, s, e, n)) = from else { return false };
        let row = &rows[r].items;
        let to = match (way, n) {
            (Way::Left, Some(n)) => n.checked_sub(1).map(|n| (r, n)),
            (Way::Right, Some(n)) => (n + 1 < row.len()).then_some((r, n + 1)),
            (Way::Left, None) => row.iter().rposition(|i| i.1 < s).map(|n| (r, n)),
            (Way::Right, None) => row.iter().position(|i| i.1 > s).map(|n| (r, n)),
            (Way::Up | Way::Down, _) => {
                let others: Box<dyn Iterator<Item = usize>> =
                    if way == Way::Up { Box::new((0..r).rev()) } else { Box::new(r + 1..rows.len()) };
                // The nearest row with an item, and of its items the one most over this
                // one, else the nearest to it.
                others.filter(|o| !rows[*o].items.is_empty()).map(|o| (o, beside(&rows[o].items, s, e))).next()
            }
        };
        // At the end of the row the selection stays.
        let Some((r, n)) = to else { return true };
        let (id, s, e) = rows[r].items[n];
        let (top, h) = (rows[r].top, rows[r].h);
        let items = &mut self.session.view_mut().selection.items;
        if !add {
            items.clear();
        }
        items.insert(id);
        self.reveal_span(s, e, Some((top, h)));
        true
    }

    /// Scrolls the timeline so that `start` to `end`, and the row from `top` `h` high, are
    /// in sight, moving as little as it can.
    fn reveal_span(&mut self, start: f64, end: f64, row: Option<(f32, f32)>) {
        let margin = 0.05 * self.view_dur;
        let left = self.scroll_t;
        let mut to = left;
        if end > left + self.view_dur - margin {
            to = end - self.view_dur + margin;
        }
        to = to.min(start - margin).max(0.0);
        if (to - left).abs() > 1e-9 {
            self.scroll_t = to;
            // Following the playhead would take the view straight back.
            self.follow = false;
        }
        if let Some((top, h)) = row {
            self.reveal_row(top, h);
        }
    }

    /// Scrolls the timeline up or down so that the row from `top`, `h` high, is in sight
    /// above the track list's foot, moving as little as it can: not at all when it is, and
    /// to the row's top when it is taller than the room.
    pub(crate) fn reveal_row(&mut self, top: f32, h: f32) {
        let room = self.view_h - self.foot_rect().map_or(0.0, |foot| foot.height());
        if top + h > self.scroll_y + room {
            self.scroll_y = top + h - room;
        }
        self.scroll_y = self.scroll_y.min(top).max(0.0);
    }
}

/// Of `items` (by start), the place of the one most over `start` to `end`, else of the one
/// nearest to it: a negative overlap is the gap between them, so the largest wins either way.
fn beside(items: &[(ItemId, f64, f64)], start: f64, end: f64) -> usize {
    let over = |&(_, s, e): &(ItemId, f64, f64)| e.min(end) - s.max(start);
    let mut best = 0;
    for (n, item) in items.iter().enumerate() {
        if over(item) > over(&items[best]) {
            best = n;
        }
    }
    best
}
