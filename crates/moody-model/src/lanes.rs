//! What a track plays (DESIGN §7, "Takes"; SPEC C-5). There is no comp: a track has lanes,
//! every item says for itself whether it plays (its mute), and what is heard is the items
//! of all lanes that play, as if they lay on one row (`Track::played`). The engine, the
//! render, the window and the export all read it here.
//!
//! On that row the item that started last is heard. Where it runs past the end of the one
//! before, the two crossfade over the overlap (D-3); where it lies wholly inside another,
//! it is heard for its length and the outer one comes back after it. Nothing fills a gap.
//! MIDI is cut where audio crossfades (`played.rs`); clicks take no part.

use crate::{Content, Fade, FadeShape, Item, ItemId, Lane, LaneId, Track};
use std::collections::BTreeSet;

/// The fade at the edge of a stretch that is being recorded over (`Track::played_silent`).
pub const PUNCH_FADE: Fade = Fade { len: 0.02, shape: FadeShape::EqualPower, bend: 0.0 };

/// How early a note may start before a hard cut and still be played from it (DESIGN §10).
pub(crate) const PICKUP: f64 = 0.02;

/// Part of an item as it is heard: the same item (and id), whole or with a later start or
/// an earlier end where another piece is heard instead, and a crossfade as its fade.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub lane: LaneId,
    pub item: Item,
}

/// A piece while the row is worked out.
#[derive(Clone, Debug)]
pub(crate) struct Rowed {
    pub lane: LaneId,
    pub item: Item,
    /// MIDI, where the piece before it was cut for it: notes of its item from here on are
    /// picked up at its start.
    pub pick: Option<f64>,
    /// MIDI, where the piece after it takes over: its notes from here on are not started.
    pub drop: Option<f64>,
    /// MIDI: it carries on from the piece before it, so nothing is cut between them
    /// (`Track::played_midi` says so).
    pub carried: bool,
    fixed_in: bool,
    fixed_out: bool,
}

/// `item` showing only `start..end` of the timeline, with no fade at an edge that was cut.
fn clipped(item: &Item, start: f64, end: f64) -> Item {
    let mut piece = item.clone();
    if start <= item.start + OVERLAP_MIN && end >= item.end() - OVERLAP_MIN {
        return piece;
    }
    let (start, end) = (start.max(item.start), end.min(item.end()));
    piece.cut_source(item, start, end);
    (piece.start, piece.len) = (start, end - start);
    if start > item.start + OVERLAP_MIN {
        piece.fade_in.len = 0.0;
    }
    if end < item.end() - OVERLAP_MIN {
        piece.fade_out.len = 0.0;
    }
    piece.fit_fades();
    piece
}

/// A stretch in which one of the row's items is the one heard.
struct Run {
    item: usize,
    start: f64,
    end: f64,
}

/// The stretches of `items` (in order: a later one is heard over an earlier one) in which
/// each is the one heard, by time.
fn runs(items: &[(LaneId, &Item)]) -> Vec<Run> {
    // Ends before starts, so that items that meet do not overlap.
    let mut events: Vec<(f64, bool, usize)> =
        items.iter().enumerate().flat_map(|(n, (_, i))| [(i.start, true, n), (i.end(), false, n)]).collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut open: BTreeSet<usize> = BTreeSet::new();
    let mut out: Vec<Run> = Vec::new();
    let mut heard: Option<(usize, f64)> = None;
    for (at, starts, n) in events {
        if starts {
            open.insert(n);
        } else {
            open.remove(&n);
        }
        let top = open.last().copied();
        if top == heard.map(|(item, _)| item) {
            continue;
        }
        if let Some((item, start)) = heard.filter(|(_, start)| at - start > OVERLAP_MIN) {
            match out.last_mut().filter(|last| last.item == item && start - last.end <= OVERLAP_MIN) {
                Some(last) => last.end = at,
                None => out.push(Run { item, start, end: at }),
            }
        }
        heard = top.map(|item| (item, at));
    }
    out
}

/// What `items` play as if they lay on one row (see the module), by start.
pub(crate) fn row(items: Vec<(LaneId, &Item)>) -> Vec<Rowed> {
    let whole = |lane: LaneId, item: &Item| Rowed {
        lane,
        item: Item { mute: false, ..item.clone() },
        pick: None,
        drop: None,
        carried: false,
        fixed_in: false,
        fixed_out: false,
    };
    let mut out: Vec<Rowed> = Vec::with_capacity(items.len());
    for midi in [false, true] {
        let mut kind: Vec<(LaneId, &Item)> = items
            .iter()
            .filter(|(_, i)| match i.content {
                Content::Audio { .. } => !midi,
                Content::Midi(_) => midi,
                Content::Click(_) => false,
            })
            .copied()
            .collect();
        // Of two that start together the shorter is the one inside the other.
        kind.sort_by(|(_, a), (_, b)| a.start.total_cmp(&b.start).then(b.end().total_cmp(&a.end())).then(a.id.cmp(&b.id)));
        let mut runs = runs(&kind);
        // For the run that follows straight on another: how long the two crossfade, and
        // where the notes of the incoming one are picked up from.
        let mut joins: Vec<Option<(f64, f64)>> = vec![None; runs.len()];
        for n in 1..runs.len() {
            let (a_end, b_start, b_end) = (runs[n - 1].end, runs[n].start, runs[n].end);
            let ((a_lane, a_item), (b_lane, b_item)) = (kind[runs[n - 1].item], kind[runs[n].item]);
            if b_start - a_end > OVERLAP_MIN {
                continue;
            }
            let begins = (b_start - b_item.start).abs() <= OVERLAP_MIN;
            let over = a_item.end() - b_start;
            let crossfades = begins && over > OVERLAP_MIN && b_item.end() > a_item.end() + OVERLAP_MIN;
            match (midi, crossfades) {
                (false, true) => {
                    runs[n - 1].end = a_item.end();
                    joins[n] = Some((over, b_start));
                }
                // Notes do not crossfade: the cut is in the middle of the overlap.
                (true, true) => {
                    let at = (b_start + a_item.end()) * 0.5;
                    if at < b_end - OVERLAP_MIN {
                        (runs[n - 1].end, runs[n].start) = (at, at);
                    }
                    // Between takes a short overlap leaves the window a hard cut has.
                    let from = if a_lane != b_lane { b_start.min(runs[n].start - PICKUP) } else { b_start };
                    joins[n] = Some((0.0, from));
                }
                (true, false) if a_lane != b_lane => joins[n] = Some((0.0, b_start - PICKUP)),
                _ => {}
            }
        }
        for (n, run) in runs.iter().enumerate() {
            let (lane, item) = kind[run.item];
            let mut piece = whole(lane, item);
            piece.item = clipped(&piece.item, run.start, run.end);
            if let Some((over, from)) = joins[n] {
                (piece.pick, piece.fixed_in) = (midi.then_some(from), over > 0.0);
                if over > 0.0 {
                    piece.item.fade_in.len = over;
                }
            }
            if let Some((over, from)) = joins.get(n + 1).copied().flatten() {
                (piece.drop, piece.fixed_out) = (midi.then_some(from), over > 0.0);
                if over > 0.0 {
                    piece.item.fade_out.len = over;
                }
            }
            out.push(piece);
        }
    }
    out.extend(items.iter().filter(|(_, i)| matches!(i.content, Content::Click(_))).map(|(lane, item)| whole(*lane, item)));
    // Where the other fade of a piece would run into its crossfade it is shortened.
    for piece in &mut out {
        let item = &mut piece.item;
        match (piece.fixed_in, piece.fixed_out) {
            (true, false) => {
                item.fade_in.len = item.fade_in.len.min(item.len);
                item.fade_out.len = item.fade_out.len.min((item.len - item.fade_in.len).max(0.0));
            }
            (false, true) => {
                item.fade_out.len = item.fade_out.len.min(item.len);
                item.fade_in.len = item.fade_in.len.min((item.len - item.fade_out.len).max(0.0));
            }
            (true, true) => {
                let both = item.fade_in.len + item.fade_out.len;
                if both > item.len {
                    item.fade_in.len *= item.len / both;
                    item.fade_out.len *= item.len / both;
                }
            }
            (false, false) => {}
        }
    }
    out.sort_by(|a, b| a.item.start.total_cmp(&b.item.start).then(a.item.id.cmp(&b.item.id)));
    out
}

impl Track {
    /// Whether the track has more than one lane: takes to choose from.
    pub fn has_takes(&self) -> bool {
        self.lanes.len() > 1
    }

    pub fn lane(&self, id: LaneId) -> Option<&Lane> {
        self.lanes.iter().find(|l| l.id == id)
    }

    /// The index of the lane that holds the item.
    pub fn lane_of(&self, id: ItemId) -> Option<usize> {
        self.lanes.iter().position(|l| l.items.iter().any(|i| i.id == id))
    }

    /// The items that sound, with their lanes: those of all lanes that are not muted, or,
    /// with `audition` one of the track's lanes, everything on that lane, muted or not.
    pub fn sounding(&self, audition: Option<LaneId>) -> Vec<(LaneId, &Item)> {
        match audition.and_then(|a| self.lane(a)) {
            Some(lane) => lane.items.iter().map(|i| (lane.id, i)).collect(),
            None => self.lanes.iter().flat_map(|l| l.items.iter().filter(|i| !i.mute).map(move |i| (l.id, i))).collect(),
        }
    }

    /// What the track plays, by start: the items of all its lanes that are not muted, as if
    /// on one row (see the module). With `audition` one of its lanes, all of that lane
    /// plays instead. No piece is muted.
    pub fn played(&self, audition: Option<LaneId>) -> Vec<Piece> {
        row(self.sounding(audition)).into_iter().map(|r| Piece { lane: r.lane, item: r.item }).collect()
    }

    /// What lies muted where nothing plays, and could play there (DESIGN §7): the parts of
    /// muted items that no playing piece and no muted piece of an earlier lane covers, each
    /// as the item cut to that part and still muted, by start. Nothing while `audition`
    /// has one of the track's lanes heard alone, and no clicks.
    pub fn beneath(&self, audition: Option<LaneId>) -> Vec<Piece> {
        if audition.is_some_and(|a| self.lane(a).is_some()) {
            return Vec::new();
        }
        let click = |i: &Item| matches!(i.content, Content::Click(_));
        let mut covered: Vec<(f64, f64)> = self.items().filter(|i| !i.mute && !click(i)).map(|i| (i.start, i.end())).collect();
        let mut out = Vec::new();
        for lane in &self.lanes {
            for item in lane.items.iter().filter(|i| i.mute && !click(i)) {
                let mut free = vec![(item.start, item.end())];
                for (a, b) in &covered {
                    let parts = free.into_iter().flat_map(|(s, e)| [(s, e.min(*a)), (s.max(*b), e)]);
                    free = parts.filter(|(s, e)| e - s > OVERLAP_MIN).collect();
                }
                out.extend(free.into_iter().map(|(s, e)| Piece { lane: lane.id, item: clipped(item, s, e) }));
                covered.push((item.start, item.end()));
            }
        }
        out.sort_by(|a, b| a.item.start.total_cmp(&b.item.start).then(a.item.id.cmp(&b.item.id)));
        out
    }

    /// As `played`, with nothing heard from `from` to `until` (to the end when `None`): the
    /// track is being recorded over. A piece cut there runs half a short fade past the cut.
    pub fn played_silent(&self, audition: Option<LaneId>, from: f64, until: Option<f64>) -> Vec<Piece> {
        let half = PUNCH_FADE.len * 0.5;
        let mut out = Vec::new();
        for piece in self.played(audition) {
            let item = &piece.item;
            if !matches!(item.content, Content::Audio { .. }) {
                let before = (item.start < from - OVERLAP_MIN).then(|| clipped(item, item.start, from));
                let after = until.filter(|u| item.end() > u + OVERLAP_MIN).map(|u| clipped(item, u, item.end()));
                out.extend(before.into_iter().chain(after).map(|item| Piece { lane: piece.lane, item }));
                continue;
            }
            if item.start < from + half - OVERLAP_MIN {
                let mut kept = clipped(item, item.start, from + half);
                if item.end() > from + half {
                    kept.fade_out = Fade { len: PUNCH_FADE.len.min(kept.len), ..PUNCH_FADE };
                    kept.fade_in.len = kept.fade_in.len.min(kept.len - kept.fade_out.len);
                }
                out.push(Piece { lane: piece.lane, item: kept });
            }
            if let Some(until) = until.filter(|u| item.end() > u - half + OVERLAP_MIN) {
                let mut kept = clipped(item, until - half, item.end());
                if item.start < until - half {
                    kept.fade_in = Fade { len: PUNCH_FADE.len.min(kept.len), ..PUNCH_FADE };
                    kept.fade_out.len = kept.fade_out.len.min(kept.len - kept.fade_in.len);
                }
                out.push(Piece { lane: piece.lane, item: kept });
            }
        }
        out
    }
}

/// Overlaps shorter than this are not crossfades: items that meet are rounded into one
/// another by the arithmetic of seconds.
pub const OVERLAP_MIN: f64 = 1e-6;

/// Where two items on one lane overlap, and so crossfade (SPEC D-3). There is no object
/// for it in the document: it is the overlap, the earlier item's fade out and the later
/// item's fade in, whose shapes it uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossfade {
    pub earlier: ItemId,
    pub later: ItemId,
    /// The start of the later item.
    pub start: f64,
    /// The end of the earlier item.
    pub end: f64,
}

impl Crossfade {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() <= 0.0
    }
}

/// The overlapping pairs of audio items, as indices into `items`, which are in order of
/// start. Each item crossfades with the one before it that it runs past; an item that
/// lies wholly inside another is not crossfaded at all (it plays with its own fades, and
/// the item around it carries on under it), and an item that overlaps two at once
/// crossfades with the one that starts later.
fn overlaps(items: &[&Item]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut prev: Option<usize> = None;
    for (n, item) in items.iter().enumerate() {
        // Clicks and notes do not crossfade.
        if !matches!(item.content, Content::Audio { .. }) {
            continue;
        }
        let Some(p) = prev else {
            prev = Some(n);
            continue;
        };
        let before = items[p];
        if item.start >= before.end() - OVERLAP_MIN {
            prev = Some(n);
        } else if item.end() > before.end() + OVERLAP_MIN && item.start > before.start + OVERLAP_MIN {
            out.push((p, n));
            prev = Some(n);
        }
    }
    out
}

/// The crossfades of a lane's `items`, by start.
pub fn crossfades(items: &[Item]) -> Vec<Crossfade> {
    let mut sorted: Vec<&Item> = items.iter().collect();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    let pair = |(a, b): (usize, usize)| Crossfade {
        earlier: sorted[a].id,
        later: sorted[b].id,
        start: sorted[b].start,
        end: sorted[a].end(),
    };
    overlaps(&sorted).into_iter().map(pair).collect()
}

/// `items` as they are heard: within an overlap the earlier item fades out and the later
/// fades in over the whole of it, each in its own shape. Muted items take no part, and
/// where the other fade of an item would run into the crossfade it is shortened.
pub fn with_crossfades(items: &[Item]) -> Vec<Item> {
    let mut out = items.to_vec();
    let live: Vec<usize> = (0..out.len()).filter(|n| !out[*n].mute).collect();
    let mut order = live.clone();
    order.sort_by(|a, b| out[*a].start.total_cmp(&out[*b].start).then(out[*a].id.cmp(&out[*b].id)));
    let sorted: Vec<&Item> = order.iter().map(|n| &items[*n]).collect();
    let pairs = overlaps(&sorted);
    let (mut fixed_in, mut fixed_out) = (vec![false; out.len()], vec![false; out.len()]);
    for (a, b) in pairs {
        let (a, b) = (order[a], order[b]);
        let len = out[a].end() - out[b].start;
        out[a].fade_out.len = len;
        out[b].fade_in.len = len;
        fixed_out[a] = true;
        fixed_in[b] = true;
    }
    for (n, item) in out.iter_mut().enumerate() {
        match (fixed_in[n], fixed_out[n]) {
            (true, false) => item.fade_out.len = item.fade_out.len.min((item.len - item.fade_in.len).max(0.0)),
            (false, true) => item.fade_in.len = item.fade_in.len.min((item.len - item.fade_out.len).max(0.0)),
            (true, true) => {
                let both = item.fade_in.len + item.fade_out.len;
                if both > item.len {
                    item.fade_in.len *= item.len / both;
                    item.fade_out.len *= item.len / both;
                }
            }
            (false, false) => {}
        }
    }
    out
}

impl Lane {
    /// Where items of this lane overlap.
    pub fn crossfades(&self) -> Vec<Crossfade> {
        crossfades(&self.items)
    }
}
