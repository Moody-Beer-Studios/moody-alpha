//! Choosing among takes (DESIGN §7, "Takes"; SPEC R-5, C-2 to C-8). There is no comp to
//! edit: choosing is cutting items and muting or unmuting them, and a recording lands the
//! same way. These are the operations that do it, on a track, each leaving the track in a
//! state the others accept. They are the one exception to "nothing splits an item unasked",
//! and never lose a recording: every piece trims back out over what was recorded.
//!
//! - `land`: a new item goes on the first lane free where it lies and plays there; what
//!   played is cut at its ends and muted (`displace`).
//! - `activate`: a lane plays over a stretch (the swipe); `choose`: one piece plays over its
//!   own length (the click).
//! - `heal`: cuts a choice left that say nothing go again.
//! - `move_cut`, `set_cut_fade`: the place where two playing pieces meet (`cuts`) is moved,
//!   or made a crossfade.
//! - `glue_around`, `clean_up`.
//! - `flat`, `put_flat`: what a flatten makes one item of, and that item in their place.
//!
//! A piece that plays and reaches less than `Reach::overhang` past the end of a stretch
//! being chosen is a crossfade's overhang: it is trimmed to the end instead of cut, and the
//! newly chosen piece takes that reach over.

use crate::{Content, Fade, FadeShape, Item, ItemId, Lane, LaneId, PPQ, TempoMap, Track};

/// The shortest piece a choice leaves, and the nearest to an edge it cuts.
pub const MIN_PIECE: f64 = 0.01;

/// How many colours lanes are told apart by (`Lane::colour`): one fewer than the window's
/// palette of track colours, which leaves out the one nearest the track's own.
pub const LANE_COLOURS: usize = 5;

/// Within this two edges are the same.
pub const NEAR: f64 = 1e-6;

/// What the operations need to know beyond the track.
pub struct Reach<'a> {
    /// How long the source of an audio item is, seconds: how far it trims out.
    pub secs: &'a dyn Fn(&Item) -> f64,
    pub tempo: &'a TempoMap,
    /// The longest overlap that is a crossfade's and not a piece (the setting
    /// `crossfade_max`).
    pub overhang: f64,
}

/// Where two playing pieces meet: they touch, or overlap in part (a crossfade of `fade`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub at: f64,
    pub left: ItemId,
    pub right: ItemId,
    pub fade: f64,
}

/// How far what `displace` trimmed away hung over the ends of the range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Displaced {
    pub lo: f64,
    pub hi: f64,
}

/// What a flatten makes one item of (C-5): what the chosen items play of the track's audio,
/// or of its MIDI.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    /// What they play, by start, as `Track::played` has it: cut where another piece is
    /// heard, with their crossfades as fades.
    pub pieces: Vec<Item>,
    pub start: f64,
    pub end: f64,
    /// The edges of it: the fade in of the first piece and the fade out of the last, which
    /// the new item takes over, so that they are not in its file and on it as well.
    pub fade_in: Fade,
    pub fade_out: Fade,
    /// What goes: the chosen items that play, and every muted one wholly under the new item.
    pub gone: Vec<ItemId>,
}

fn overlaps(item: &Item, a: f64, b: f64) -> bool {
    item.start < b - NEAR && item.end() > a + NEAR
}

/// Whether the item lies beside `a..b` and reaches only a crossfade's length into it: it
/// ends inside the range, or starts inside it, and does not cover it.
fn reaches_into(item: &Item, a: f64, b: f64, overhang: f64) -> bool {
    let ends_inside = item.start < a - NEAR && item.end() < b - NEAR && item.end() - a <= overhang;
    let starts_inside = item.end() > b + NEAR && item.start > a + NEAR && b - item.start <= overhang;
    ends_inside || starts_inside
}

fn is_click(item: &Item) -> bool {
    matches!(item.content, Content::Click(_))
}

/// Whether `next` holds what `item` holds, carried on from where it stops: the two halves
/// of a split, audio or MIDI.
pub fn carries_on(item: &Item, next: &Item, tempo: &TempoMap) -> bool {
    let content = match (&item.content, &next.content) {
        (Content::Audio { .. }, Content::Audio { .. }) => item.runs_into(next),
        (Content::Midi(a), Content::Midi(b)) => {
            // The same notes counted from the same place, to well within a tick.
            let ticks = (b.origin_beat(next.start, tempo) - a.origin_beat(item.start, tempo)) * PPQ as f64;
            // Two copies of one clip, each counted from its own start, repeat: they do not carry on.
            let apart = ticks.round() as i64;
            let same = || std::sync::Arc::ptr_eq(&a.clip, &b.clip) || a.clip == b.clip;
            (ticks - ticks.round()).abs() < 1e-3 && if apart == 0 { same() } else { *a.clip == b.clip.shifted(apart) }
        }
        _ => false,
    };
    content && (item.end() - next.start).abs() < NEAR
}

/// Whether `next` carries on where `item` stops, with nothing to tell them apart: then the
/// cut between them says nothing and can go.
pub fn seamless(item: &Item, next: &Item, tempo: &TempoMap) -> bool {
    carries_on(item, next, tempo)
        && item.mute == next.mute
        && item.gain_db == next.gain_db
        && item.name == next.name
        && item.colour == next.colour
        && item.timebase == next.timebase
        && item.fade_out.len == 0.0
        && next.fade_in.len == 0.0
}

fn sort(items: &mut [Item]) {
    items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
}

impl Track {
    fn find(&self, id: ItemId) -> Option<&Item> {
        self.items().find(|i| i.id == id)
    }

    fn find_mut(&mut self, id: ItemId) -> Option<&mut Item> {
        self.lanes.iter_mut().flat_map(|l| l.items.iter_mut()).find(|i| i.id == id)
    }

    /// Moves an edge of an item, as far as its source reaches; the content stays in place.
    fn trim(&mut self, id: ItemId, start: Option<f64>, end: Option<f64>, reach: &Reach) {
        let Some(item) = self.find_mut(id) else { return };
        *item = item.trimmed((reach.secs)(item), start.unwrap_or(item.start), end.unwrap_or(item.end()));
    }

    fn tidy(&mut self) {
        self.lanes.iter_mut().for_each(|l| sort(&mut l.items));
    }

    /// Where neighbouring pieces of what plays meet.
    pub fn cuts(&self) -> Vec<Cut> {
        let mut order: Vec<&Item> = self.items().filter(|i| !i.mute && !is_click(i)).collect();
        order.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        order
            .windows(2)
            .filter(|w| w[1].start <= w[0].end() + NEAR && w[1].start > w[0].start + NEAR && w[1].end() > w[0].end() + NEAR)
            .map(|w| {
                let fade = (w[0].end() - w[1].start).max(0.0);
                Cut { at: w[1].start + fade / 2.0, left: w[0].id, right: w[1].id, fade }
            })
            .collect()
    }

    /// The first lane with nothing between `a` and `b`, or a new one at the bottom.
    fn free_lane(&mut self, a: f64, b: f64) -> usize {
        if let Some(n) = self.lanes.iter().position(|l| !l.items.iter().any(|i| overlaps(i, a, b))) {
            return n;
        }
        self.add_lane()
    }

    /// A new lane at the bottom, named after its place.
    pub fn add_lane(&mut self) -> usize {
        let mut n = self.lanes.len() + 1;
        while self.lanes.iter().any(|l| l.name == format!("Take {n}")) {
            n += 1;
        }
        self.lanes.push(Lane { colour: Some(self.free_colour()), ..Lane::new(format!("Take {n}")) });
        self.lanes.len() - 1
    }

    /// The colour lane `index` is drawn in, as a place in the palette of lane colours.
    pub fn lane_colour(&self, index: usize) -> usize {
        self.lanes.get(index).and_then(|l| l.colour).map_or(index % LANE_COLOURS, usize::from)
    }

    /// A colour for a new lane: the first that no lane of the track has, or the one after
    /// the last lane's when all are taken, so that neighbours differ.
    pub fn free_colour(&self) -> u8 {
        let taken: Vec<usize> = (0..self.lanes.len()).map(|n| self.lane_colour(n)).collect();
        let free = (0..LANE_COLOURS).find(|c| !taken.contains(c));
        free.unwrap_or_else(|| (taken.last().copied().unwrap_or(0) + 1) % LANE_COLOURS) as u8
    }

    /// Where the lanes hold more than one piece, by start: there is something else to
    /// choose there than what plays. The overlap of two playing pieces that crossfade does
    /// not count, nor do clicks.
    pub fn stacked(&self) -> Vec<(f64, f64)> {
        let cuts = self.cuts();
        let fades: Vec<(f64, f64)> =
            cuts.iter().filter(|c| c.fade > NEAR).map(|c| (c.at - c.fade / 2.0, c.at + c.fade / 2.0)).collect();
        let mut edges: Vec<(f64, i32)> =
            self.items().filter(|i| !is_click(i)).flat_map(|i| [(i.start, 1), (i.end(), -1)]).collect();
        edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut out: Vec<(f64, f64)> = Vec::new();
        let (mut depth, mut from) = (0, 0.0);
        for (t, step) in edges {
            // Two deep inside a crossfade are the two pieces of it.
            let crossfade = depth == 2 && fades.iter().any(|(a, b)| from >= a - NEAR && t <= b + NEAR);
            if depth >= 2 && t - from > NEAR && !crossfade {
                match out.last_mut().filter(|last| from - last.1 <= NEAR) {
                    Some(last) => last.1 = t,
                    None => out.push((from, t)),
                }
            }
            depth += step;
            from = t;
        }
        out
    }

    /// Cuts one item at `t`, when `t` is far enough inside it; the right half's id.
    pub fn split(&mut self, id: ItemId, t: f64) -> Option<ItemId> {
        let lane = self.lane_of(id)?;
        let items = &mut self.lanes[lane].items;
        let n = items.iter().position(|i| i.id == id)?;
        if t <= items[n].start + MIN_PIECE || t >= items[n].end() - MIN_PIECE {
            return None;
        }
        let (left, right) = items[n].split_at(t);
        let made = right.id;
        items[n] = left;
        items.push(right);
        sort(items);
        Some(made)
    }

    /// Mutes what plays between `c` and `d`, but the items in `keep`: a piece that lies
    /// across an end is cut there, and one that only hangs over an end a little (a
    /// crossfade's overhang) is trimmed to the end instead. A piece beside the range that
    /// only reaches a little into it (its neighbour's side of a crossfade) is left alone.
    pub fn displace(&mut self, c: f64, d: f64, keep: &[ItemId], reach: &Reach) -> Displaced {
        let over = reach.overhang.max(0.0);
        let mut found = Displaced { lo: c, hi: d };
        let hit = |i: &&Item| {
            !i.mute
                && !is_click(i)
                && !keep.contains(&i.id)
                && i.start < d - MIN_PIECE
                && i.end() > c + MIN_PIECE
                && !reaches_into(i, c, d, over)
        };
        let ids: Vec<ItemId> = self.items().filter(hit).map(|i| i.id).collect();
        for mut id in ids {
            let (start, end) = self.find(id).map(|i| (i.start, i.end())).expect("it was just found");
            // A cut that cannot be made (the range is too short) leaves the piece playing.
            if start < c - NEAR {
                if c - start <= over {
                    found.lo = found.lo.min(start);
                    self.trim(id, Some(c), None, reach);
                } else {
                    match self.split(id, c) {
                        Some(right) => id = right,
                        None => continue,
                    }
                }
            }
            if end > d + NEAR {
                if end - d <= over {
                    found.hi = found.hi.max(end);
                    self.trim(id, None, Some(d), reach);
                } else if self.split(id, d).is_none() {
                    continue;
                }
            }
            self.find_mut(id).expect("it is on the track").mute = true;
        }
        found
    }

    /// The pieces of one lane between `a` and `b` become what plays there: the lane is cut
    /// at the ends of each stretch it has something in, those pieces are unmuted, and what
    /// played there on other lanes is displaced. With `grid`, every other lane is cut at
    /// the ends too (the swipe), so that a click on any lane's piece then switches the same
    /// stretch. With `glue`, the cuts the choice left without a meaning go (`heal`).
    /// Returns the pieces that now play there.
    pub fn activate(&mut self, lane: LaneId, a: f64, b: f64, grid: bool, glue: bool, reach: &Reach) -> Vec<ItemId> {
        let Some(li) = self.lanes.iter().position(|l| l.id == lane) else { return Vec::new() };
        let over = reach.overhang.max(0.0);
        // A piece of the lane that only reaches a crossfade's length into the range is the
        // neighbour's side of that crossfade, as in `displace`: cut there, its sliver would
        // play inside the chosen piece.
        let reaches_in = |i: &Item| reaches_into(i, a, b, over);
        // Only where the lane has something: a choice never makes silence.
        let mut stretches: Vec<(f64, f64)> = self.lanes[li]
            .items
            .iter()
            .filter(|i| !is_click(i) && overlaps(i, a, b) && !reaches_in(i))
            .map(|i| (i.start.max(a), i.end().min(b)))
            .collect();
        stretches.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for s in stretches {
            match merged.last_mut() {
                Some(last) if s.0 <= last.1 + NEAR => last.1 = last.1.max(s.1),
                _ => merged.push(s),
            }
        }
        let mut made = Vec::new();
        for (c, d) in merged {
            if d - c < 4.0 * MIN_PIECE {
                continue;
            }
            for t in [c, d] {
                let across: Vec<ItemId> = self.lanes[li].items.iter().filter(|i| !reaches_in(i)).map(|i| i.id).collect();
                for id in across {
                    self.split(id, t);
                }
            }
            let inside = |i: &&Item| !is_click(i) && i.start >= c - MIN_PIECE && i.end() <= d + MIN_PIECE;
            let ids: Vec<ItemId> = self.lanes[li].items.iter().filter(inside).map(|i| i.id).collect();
            let found = self.displace(c, d, &ids, reach);
            for id in &ids {
                let item = self.find_mut(*id).expect("it is on the lane");
                item.mute = false;
                let (start, end) = (item.start, item.end());
                // The crossfades of what played here before are taken over.
                if found.lo < c && (start - c).abs() < NEAR {
                    self.trim(*id, Some(found.lo), None, reach);
                }
                if found.hi > d && (end - d).abs() < NEAR {
                    self.trim(*id, None, Some(found.hi), reach);
                }
            }
            if grid {
                // Every other lane is cut at the ends, but for the sides of crossfades there.
                for t in [c, d] {
                    let across: Vec<ItemId> = self
                        .items()
                        .filter(|i| !is_click(i) && !ids.contains(&i.id) && !reaches_into(i, c, d, over))
                        .map(|i| i.id)
                        .collect();
                    for id in across {
                        self.split(id, t);
                    }
                }
            }
            if glue {
                self.heal(c, d, reach);
            }
            made.extend(self.lanes[li].items.iter().filter(|i| !i.mute && overlaps(i, c, d)).map(|i| i.id));
        }
        self.tidy();
        made
    }

    /// The piece plays, as itself: what played where it lies is displaced and a crossfade
    /// there taken over, as for a recording. Nothing on its own lane is cut, so a neighbour
    /// that overlaps it (its side of a crossfade) keeps playing as it did.
    pub fn choose(&mut self, id: ItemId, reach: &Reach) {
        self.unmute(&[id], reach);
    }

    /// As `choose`, for several pieces at once, which leave each other alone: what was
    /// selected is what plays.
    pub fn unmute(&mut self, ids: &[ItemId], reach: &Reach) {
        for id in ids {
            let Some((start, end)) = self.find(*id).map(|i| (i.start, i.end())) else { continue };
            let found = self.displace(start, end, ids, reach);
            self.find_mut(*id).expect("it was just found").mute = false;
            if found.lo < start {
                self.trim(*id, Some(found.lo), None, reach);
            }
            if found.hi > end {
                self.trim(*id, None, Some(found.hi), reach);
            }
        }
        self.tidy();
    }

    /// Takes out the cuts that a choice between `a` and `b` left without a meaning. Inside
    /// the range: on each lane, where the two pieces carry on and differ in nothing. At
    /// the range's ends: only when that holds on every lane cut there, so that the ends of
    /// a swipe stay cut on all lanes for as long as one lane changes at them.
    pub fn heal(&mut self, a: f64, b: f64, reach: &Reach) {
        self.heal_but(a, b, None, reach);
    }

    /// As `heal`, leaving the item `new` as it is: an item that has just come is never
    /// made one with what was there, whatever it holds.
    fn heal_but(&mut self, a: f64, b: f64, new: Option<ItemId>, reach: &Reach) {
        let joins = |lane: &Lane| -> Vec<(ItemId, ItemId, f64, bool)> {
            let mut order: Vec<&Item> = lane.items.iter().collect();
            order.sort_by(|x, y| x.start.total_cmp(&y.start));
            order
                .windows(2)
                .filter(|w| (w[0].end() - w[1].start).abs() < NEAR && Some(w[0].id) != new && Some(w[1].id) != new)
                .map(|w| (w[0].id, w[1].id, w[1].start, seamless(w[0], w[1], reach.tempo)))
                .collect()
        };
        let all: Vec<(ItemId, ItemId, f64, bool)> = self.lanes.iter().flat_map(joins).collect();
        let at_end = |t: f64| (t - a).abs() < NEAR || (t - b).abs() < NEAR;
        let end_free = |end: f64| all.iter().filter(|j| (j.2 - end).abs() < NEAR).all(|j| j.3);
        let (free_a, free_b) = (end_free(a), end_free(b));
        // From the right, so that a piece glued to its left neighbour has its own right one already.
        for (left, right, t, seamless) in all.into_iter().rev() {
            let inside = t > a + NEAR && t < b - NEAR;
            let at = if (t - a).abs() < NEAR { free_a } else { free_b };
            if seamless && (inside || (at_end(t) && at)) {
                self.glue(left, right);
            }
        }
    }

    /// Two pieces of a lane that carry on become one. The caller knows that they do.
    fn glue(&mut self, left: ItemId, right: ItemId) {
        let Some(lane) = self.lane_of(right) else { return };
        let items = &mut self.lanes[lane].items;
        let Some(n) = items.iter().position(|i| i.id == right) else { return };
        if !items.iter().any(|i| i.id == left) {
            return;
        }
        let r = items.remove(n);
        let l = items.iter_mut().find(|i| i.id == left).expect("it was just found");
        l.len = r.end() - l.start;
        l.fade_out = r.fade_out;
        // A reversed item plays from the end of its stretch: the whole starts where the right half did.
        if let (true, Content::Audio { offset, .. }, Some(from)) = (l.reversed, &mut l.content, r.offset()) {
            *offset = from;
        }
    }

    /// Puts a new item on the first lane free where it lies, and makes it what plays there
    /// (R-5): what played is cut at its ends and muted.
    pub fn land(&mut self, item: Item, reach: &Reach) -> ItemId {
        let (id, start, end) = (item.id, item.start, item.end());
        let lane = self.free_lane(start, end);
        self.lanes[lane].items.push(Item { mute: false, ..item });
        self.settle_here(id, &[], true, reach);
        id
    }

    /// An item of the track that was put where something plays lands there as a recording
    /// does: it goes to the first lane free there when its own is not, and what it covers
    /// is cut and muted. An overlap of at most `Reach::overhang` with a neighbour is left:
    /// a crossfade. The items of `keep` (what was moved with it) are left alone.
    pub fn land_again(&mut self, id: ItemId, keep: &[ItemId], reach: &Reach) {
        let Some(lane) = self.lane_of(id) else { return };
        let item = self.find(id).expect("it was just found").clone();
        let over = reach.overhang.max(0.0);
        let covers = |i: &Item| i.id != id && !keep.contains(&i.id) && !is_click(i) && overlaps(i, item.start, item.end());
        let more_than_a_crossfade = |i: &Item| !reaches_into(i, item.start, item.end(), over);
        if item.mute || is_click(&item) || !self.items().any(|i| !i.mute && covers(i) && more_than_a_crossfade(i)) {
            return;
        }
        if self.lanes[lane].items.iter().any(|i| covers(i) && more_than_a_crossfade(i)) {
            self.lanes[lane].items.retain(|i| i.id != id);
            let to = self.free_lane(item.start, item.end());
            self.lanes[to].items.push(item);
        }
        self.play_here(id, keep, reach);
    }

    /// The item plays where it lies, on the lane it is on: what played there is displaced
    /// for it, but the items of `keep`; a crossfade there is taken over, and the cuts that
    /// left without a meaning go.
    pub fn play_here(&mut self, id: ItemId, keep: &[ItemId], reach: &Reach) {
        self.settle_here(id, keep, false, reach);
    }

    /// `play_here`; with `new`, for an item that was not on the track before.
    fn settle_here(&mut self, id: ItemId, keep: &[ItemId], new: bool, reach: &Reach) {
        let Some((start, end)) = self.find(id).map(|i| (i.start, i.end())) else { return };
        let keep: Vec<ItemId> = keep.iter().copied().chain([id]).collect();
        let found = self.displace(start, end, &keep, reach);
        self.find_mut(id).expect("it was just found").mute = false;
        if found.lo < start {
            self.trim(id, Some(found.lo), None, reach);
        }
        if found.hi > end {
            self.trim(id, None, Some(found.hi), reach);
        }
        self.heal_but(start, end, new.then_some(id), reach);
        self.tidy();
    }

    /// Moves a cut to `to`: the end of the piece before it and the start of the piece after
    /// it, as far as both recordings reach, and with them the edges of the muted pieces
    /// that were cut at the same place.
    pub fn move_cut(&mut self, left: ItemId, right: ItemId, to: f64, reach: &Reach) {
        let (Some(l), Some(r)) = (self.find(left).cloned(), self.find(right).cloned()) else { return };
        let at = (r.start + l.end()) / 2.0;
        let want = (to - at).min(r.len - MIN_PIECE).max(MIN_PIECE - l.len);
        let by_left = l.trimmed((reach.secs)(&l), l.start, l.end() + want).end() - l.end();
        let by_right = r.trimmed((reach.secs)(&r), r.start + want, r.end()).start - r.start;
        let d = if want >= 0.0 { by_left.min(by_right).max(0.0) } else { by_left.max(by_right).min(0.0) };
        let (from, till) = (r.start - NEAR, l.end() + NEAR);
        let edges: Vec<(ItemId, bool, f64, f64)> = self.items().map(|i| (i.id, i.mute, i.start, i.end())).collect();
        for (id, mute, start, end) in edges {
            // The muted pieces that begin or end at the cut follow it.
            let follows = mute && id != left && id != right;
            if id == right || (follows && start >= from && start <= till) {
                self.trim(id, Some(start + d), None, reach);
            } else if id == left || (follows && end >= from && end <= till) {
                self.trim(id, None, Some(end + d), reach);
            }
        }
        self.tidy();
    }

    /// The crossfade at a cut: both pieces reach `fade / 2` past it, as far as they can.
    /// A crossfade made here is equal-power.
    pub fn set_cut_fade(&mut self, left: ItemId, right: ItemId, fade: f64, reach: &Reach) {
        let (Some(l), Some(r)) = (self.find(left), self.find(right)) else { return };
        let at = (r.start + l.end()) / 2.0;
        let half = (fade / 2.0).clamp(0.0, (l.len.min(r.len) / 2.0 - MIN_PIECE).max(0.0));
        self.trim(left, None, Some(at + half), reach);
        self.trim(right, Some(at - half), None, reach);
        if half > 0.0 {
            self.find_mut(left).expect("it was just found").fade_out.shape = FadeShape::EqualPower;
            self.find_mut(right).expect("it was just found").fade_in.shape = FadeShape::EqualPower;
        }
        self.tidy();
    }

    /// A piece that plays is glued to its neighbours on its lane that play too and carry on
    /// from it with nothing to tell them apart. Returns whether anything was glued.
    pub fn glue_around(&mut self, id: ItemId, reach: &Reach) -> bool {
        let Some(lane) = self.lane_of(id) else { return false };
        let mut glued = false;
        let mut id = id;
        loop {
            let items = &self.lanes[lane].items;
            let Some(it) = items.iter().find(|i| i.id == id) else { return glued };
            let plays = |i: &&Item| !i.mute && !it.mute;
            let left = items.iter().filter(plays).find(|l| seamless(l, it, reach.tempo)).map(|l| l.id);
            let right = items.iter().filter(plays).find(|r| seamless(it, r, reach.tempo)).map(|r| r.id);
            match (left, right) {
                (Some(l), _) => {
                    self.glue(l, id);
                    id = l;
                }
                (None, Some(r)) => self.glue(id, r),
                (None, None) => return glued,
            }
            glued = true;
        }
    }

    /// What does not play is deleted, what plays moves up to the first lane it fits on, and
    /// lanes left empty go; the first lane stays, so that the track has one.
    pub fn clean_up(&mut self) {
        let mut items: Vec<Item> = self.lanes.iter_mut().flat_map(|l| l.items.drain(..)).filter(|i| !i.mute).collect();
        sort(&mut items);
        for item in items {
            let lane = self.free_lane(item.start, item.end());
            self.lanes[lane].items.push(item);
        }
        let first = self.lanes[0].id;
        self.lanes.retain(|l| l.id == first || !l.items.is_empty());
    }

    /// What the items `ids` play of the track's audio, or with `midi` of its MIDI, for a
    /// flatten; none when nothing of them is heard.
    pub fn flat(&self, ids: &[ItemId], midi: bool) -> Option<Flat> {
        let kind = |i: &Item| if midi { i.is_midi() } else { matches!(i.content, Content::Audio { .. }) };
        let pieces: Vec<Item> =
            self.played(None).into_iter().map(|p| p.item).filter(|i| kind(i) && ids.contains(&i.id)).collect();
        let first = pieces.first()?;
        let last = pieces.iter().max_by(|a, b| a.end().total_cmp(&b.end()))?;
        let (start, end) = (first.start, last.end());
        let (fade_in, fade_out) = (first.fade_in, last.fade_out);
        let under = |i: &Item| i.mute && i.start >= start - NEAR && i.end() <= end + NEAR;
        let gone = self.items().filter(|i| kind(i) && ((!i.mute && ids.contains(&i.id)) || under(i))).map(|i| i.id).collect();
        Some(Flat { pieces, start, end, fade_in, fade_out, gone })
    }

    /// Puts `item`, which holds what `flat` played, in its place: what `flat` says goes,
    /// goes, with the lanes that leaves empty, and the item lies over the same stretch on
    /// the first lane free there, with the edges the pieces had. It lands on nothing:
    /// when something else plays among the pieces, so that the item would not be heard as
    /// they were, or the rest not as it was, the track is left alone and this is false.
    pub fn put_flat(&mut self, flat: &Flat, item: Item) -> bool {
        let mut after = self.clone();
        for lane in &mut after.lanes {
            lane.items.retain(|i| !flat.gone.contains(&i.id));
        }
        let mut item = Item { start: flat.start, len: flat.end - flat.start, mute: false, ..item };
        if !item.is_midi() {
            (item.fade_in, item.fade_out) = (flat.fade_in, flat.fade_out);
        }
        let id = item.id;
        let lane = after.free_lane(flat.start, flat.end);
        after.lanes[lane].items.push(item);
        after.lanes.retain(|l| !l.items.is_empty());
        after.tidy();
        let rest = |track: &Track, but: &dyn Fn(ItemId) -> bool| -> Vec<Item> {
            track.played(None).into_iter().map(|p| p.item).filter(|i| !but(i.id)).collect()
        };
        let same = |a: Fade, b: Fade| (a.len - b.len).abs() < NEAR && (a.len < NEAR || (a.shape == b.shape && a.bend == b.bend));
        let heard: Vec<Item> = after.played(None).into_iter().map(|p| p.item).filter(|i| i.id == id).collect();
        let whole = |i: &Item| (i.start - flat.start).abs() < NEAR && (i.end() - flat.end).abs() < NEAR;
        let as_it_was = |i: &Item| i.is_midi() || (same(i.fade_in, flat.fade_in) && same(i.fade_out, flat.fade_out));
        let fits = matches!(&heard[..], [one] if whole(one) && as_it_was(one))
            && rest(self, &|i| flat.gone.contains(&i)) == rest(&after, &|i| i == id);
        if fits {
            *self = after;
        }
        fits
    }
}
