//! What choosing among takes promises (`takes.rs`; R-5, C-2 to C-8): a recording lands and
//! cuts only what played, choosing there and back, what a choice leaves alone, and that no
//! sequence of operations breaks an invariant. Ported from `spikes/lanes`.

use moody_model::takes::{MIN_PIECE, NEAR};
use moody_model::*;
use std::collections::HashMap;

/// A bar at 120 bpm: bar 1 is at two seconds, so that a recording can start before it.
const BAR: f64 = 2.0;
/// What a recording keeps beyond the place it was punched in and out.
const HANDLE: f64 = 0.5;
/// The `crossfade_max` these tests run with.
const OVERHANG: f64 = 0.25;

fn bar(b: f64) -> f64 {
    b * BAR
}

/// A track that is recorded on, with how long each recording's file is and the order the
/// recordings were made in.
#[derive(Clone)]
struct Session {
    track: Track,
    secs: HashMap<SourceId, f64>,
    takes: Vec<SourceId>,
}

impl Session {
    fn new() -> Self {
        Self { track: Track::new("Vocal"), secs: HashMap::new(), takes: Vec::new() }
    }

    /// Runs an operation on the track with what it needs to know.
    fn with<R>(&mut self, f: impl FnOnce(&mut Track, &Reach) -> R) -> R {
        let (secs, tempo) = (&self.secs, TempoMap::default());
        let look = |item: &Item| item.source().and_then(|s| secs.get(&s)).copied().unwrap_or(f64::INFINITY);
        f(&mut self.track, &Reach { secs: &look, tempo: &tempo, overhang: OVERHANG })
    }

    /// A recording between `start` and `end`, seconds, with a handle behind each edge.
    fn record(&mut self, start: f64, end: f64) -> ItemId {
        let source = SourceId::new();
        let before = HANDLE.min(start);
        self.secs.insert(source, before + end - start + HANDLE);
        self.takes.push(source);
        let item = Item::new(source, start, end - start, before);
        self.with(|track, reach| track.land(item, reach))
    }

    fn activate(&mut self, lane: usize, a: f64, b: f64, grid: bool, glue: bool) -> Vec<ItemId> {
        let lane = self.track.lanes[lane].id;
        self.with(|track, reach| track.activate(lane, a, b, grid, glue, reach))
    }

    fn item(&self, id: ItemId) -> &Item {
        self.track.items().find(|i| i.id == id).unwrap()
    }

    /// Which recording an item is of, counted from 1.
    fn take(&self, item: &Item) -> usize {
        self.takes.iter().position(|s| Some(*s) == item.source()).unwrap() + 1
    }

    /// The takes that play at `t` with where in their files, for comparing.
    fn heard(&self, t: f64) -> Vec<(usize, i64)> {
        let plays = |i: &&Item| !i.mute && i.start <= t && i.end() > t;
        let mut found: Vec<(usize, i64)> =
            self.track.items().filter(plays).map(|i| (self.take(i), (i.source_at(t).unwrap() * 1e6).round() as i64)).collect();
        found.sort();
        found
    }

    /// The one take the row plays at `t`.
    fn row(&self, t: f64) -> Option<usize> {
        let pieces = self.track.played(None);
        let mut at = pieces.iter().filter(|p| p.item.start <= t && p.item.end() > t);
        let found = at.next().map(|p| self.take(&p.item));
        assert!(at.next().is_none(), "one piece plays at {t}");
        found
    }

    /// Each lane's items as (start, end, plays).
    fn shape(&self) -> Vec<Vec<(f64, f64, bool)>> {
        self.track.lanes.iter().map(|l| l.items.iter().map(|i| (i.start, i.end(), !i.mute)).collect()).collect()
    }

    /// Why the track is not one the operations may leave, if it is not.
    fn check(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for lane in &self.track.lanes {
            if !lane.items.windows(2).all(|w| w[0].start <= w[1].start) {
                return Err(format!("the items of {} are out of order", lane.name));
            }
            for it in &lane.items {
                let name = format!("take {} {}..{}", self.take(it), it.start, it.end());
                if !seen.insert(it.id) {
                    return Err(format!("{name}: id twice"));
                }
                if it.len <= 0.0 || it.start < -NEAR {
                    return Err(format!("{name}: len {} start {}", it.len, it.start));
                }
                if it.fade_in.len < 0.0 || it.fade_out.len < 0.0 || it.fade_in.len + it.fade_out.len > it.len + NEAR {
                    return Err(format!("{name}: fades {} + {} in {}", it.fade_in.len, it.fade_out.len, it.len));
                }
                let (offset, secs) = (it.offset().unwrap(), self.secs[&it.source().unwrap()]);
                if offset < -NEAR || offset + it.len > secs + NEAR {
                    return Err(format!("{name}: shows {}..{} of {secs}", offset, offset + it.len));
                }
            }
        }
        if self.track.lanes.is_empty() {
            return Err("a track has a lane".into());
        }
        Ok(())
    }
}

/// A guitar part and two punches over it, twice in the same place and once later.
fn guitar() -> Session {
    let mut s = Session::new();
    for (from, to) in [(1.0, 17.0), (5.0, 7.0), (5.0, 7.0), (11.0, 13.0)] {
        s.record(bar(from), bar(to));
    }
    s
}

/// A verse sung a few times.
fn vocal() -> Session {
    let mut s = Session::new();
    for (from, to) in [(1.0, 9.0), (0.5, 9.0), (3.0, 11.0), (5.0, 7.0), (5.0, 7.0)] {
        s.record(bar(from), bar(to));
    }
    s
}

#[test]
fn a_recording_plays_where_it_lies_and_cuts_only_what_played() {
    let s = vocal();
    assert_eq!(s.track.lanes.len(), 5);
    assert_eq!(s.track.lanes[0].items.len(), 1, "take 1 never played after take 2: it is whole");
    assert!(s.track.lanes[0].items[0].mute);
    for (b, take) in [(0.7, 2), (2.0, 2), (4.0, 3), (6.0, 5), (8.0, 3), (10.5, 3)] {
        assert_eq!(s.row(bar(b)), Some(take), "at bar {b}");
        assert_eq!(s.heard(bar(b)).len(), 1, "at bar {b}");
    }
    assert_eq!(s.row(bar(11.5)), None, "nothing fills where nothing plays");
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn a_recording_that_overlaps_nothing_shares_a_lane_with_what_is_there() {
    let mut s = Session::new();
    s.record(bar(1.0), bar(3.0));
    s.record(bar(3.0), bar(5.0));
    s.record(bar(8.0), bar(9.0));
    assert_eq!(s.shape(), [[(bar(1.0), bar(3.0), true), (bar(3.0), bar(5.0), true), (bar(8.0), bar(9.0), true)]]);
    // The second punch of the guitar goes under the first, the third beside the first.
    let g = guitar();
    assert_eq!(g.track.lanes.len(), 3);
    assert_eq!(g.shape()[1], [(bar(5.0), bar(7.0), false), (bar(11.0), bar(13.0), true)]);
    let long = [(1.0, 5.0, true), (5.0, 7.0, false), (7.0, 11.0, true), (11.0, 13.0, false), (13.0, 17.0, true)];
    assert_eq!(g.shape()[0], long.map(|(from, to, plays)| (bar(from), bar(to), plays)));
    assert_eq!(g.shape()[2], [(bar(5.0), bar(7.0), true)]);
}

#[test]
fn what_a_recording_cut_trims_back_out_so_no_audio_is_lost() {
    let s = guitar();
    for piece in &s.track.lanes[0].items {
        let whole = piece.trimmed(s.secs[&piece.source().unwrap()], 0.0, 1e9);
        assert_eq!((whole.start, whole.end()), (bar(1.0) - HANDLE, bar(17.0) + HANDLE));
    }
}

#[test]
fn a_swipe_there_and_back_leaves_the_pieces_as_they_were_where_no_other_lane_changes_at_its_ends() {
    let mut s = guitar();
    let before = s.shape();
    // The long take over the second punch, and the second punch again.
    s.activate(0, bar(5.0), bar(7.0), true, true);
    assert_eq!(s.track.lanes[0].items.len(), 3, "the long take is whole from bar 1 to 11 again");
    assert_eq!(s.row(bar(6.0)), Some(1));
    s.activate(2, bar(5.0), bar(7.0), true, true);
    assert_eq!(s.shape(), before);
    // Half of the punch and back: the cut in the middle goes again.
    let count = s.track.items().count();
    s.activate(0, bar(5.0), bar(6.0), true, true);
    assert_eq!(s.track.items().count(), count + 2, "both punches are cut at bar 6; the long take ends there");
    s.activate(2, bar(5.0), bar(6.0), true, true);
    assert_eq!(s.shape(), before);
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn a_swipe_there_and_back_leaves_a_cut_on_the_lanes_that_were_whole_where_another_lane_changes() {
    let mut s = vocal();
    let before = s.clone();
    s.activate(0, bar(1.0), bar(3.0), true, true);
    assert_eq!(s.row(bar(2.0)), Some(1), "take 1 plays over the first line");
    s.activate(1, bar(1.0), bar(3.0), true, true);
    for n in 0..200 {
        let t = 1.03 + n as f64 * 0.1;
        assert_eq!(s.heard(t), before.heard(t), "what is heard is what was heard");
    }
    // Take 2 stops playing at bar 3, so a swipe that ends there cuts every lane there, and
    // the cut stays. The recording that made take 2 stop there had not cut take 1.
    let mut want = before.shape();
    want[0] = vec![(bar(1.0), bar(3.0), false), (bar(3.0), bar(9.0), false)];
    assert_eq!(s.shape(), want);
}

#[test]
fn a_choice_changes_nothing_that_is_heard_outside_its_range_and_never_makes_silence() {
    let mut s = vocal();
    let before = s.clone();
    s.activate(0, bar(3.5), bar(4.0), true, true);
    for n in 0..220 {
        let t = bar(0.5) + n as f64 * 0.1 + 0.033;
        if t < bar(3.5) || t > bar(4.0) {
            assert_eq!(s.heard(t), before.heard(t), "at {t}");
        } else {
            assert_eq!(s.row(t), Some(1));
        }
    }
    // Take 1 has nothing after bar 9: a swipe there on its lane chooses nothing.
    let was = s.shape();
    assert!(s.activate(0, bar(9.5), bar(10.5), true, true).is_empty());
    assert_eq!(s.shape(), was);
}

#[test]
fn a_click_on_a_piece_plays_it_over_its_own_length_and_cuts_nothing_on_its_lane() {
    let mut s = guitar();
    let under = s.track.lanes[1].items[0].id;
    let lane = s.shape()[1].clone();
    s.with(|track, reach| track.choose(under, reach));
    assert_eq!(s.row(bar(6.0)), Some(2));
    assert_eq!(s.shape()[1], [(lane[0].0, lane[0].1, true), lane[1]]);
    assert_eq!(s.shape()[2], [(bar(5.0), bar(7.0), false)], "what played there is muted");
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn a_crossfade_at_a_cut_survives_another_choice_for_the_piece_beside_it() {
    let mut s = guitar();
    let cut = *s.track.cuts().iter().find(|c| (c.at - bar(5.0)).abs() < NEAR).unwrap();
    s.with(|track, reach| track.set_cut_fade(cut.left, cut.right, 0.1, reach));
    assert!((s.track.cuts()[0].fade - 0.1).abs() < NEAR);
    let played = s.track.played(None);
    let fade = |id: ItemId| played.iter().find(|p| p.item.id == id).map(|p| (p.item.fade_in, p.item.fade_out)).unwrap();
    assert!((fade(cut.left).1.len - 0.1).abs() < NEAR && (fade(cut.right).0.len - 0.1).abs() < NEAR);
    assert_eq!((fade(cut.left).1.shape, fade(cut.right).0.shape), (FadeShape::EqualPower, FadeShape::EqualPower));
    // The first punch instead of the second: it takes over the reach of the one it replaces.
    let first = s.track.lanes[1].items[0].clone();
    s.activate(1, first.start, first.end(), false, true);
    let cuts = s.track.cuts();
    assert_eq!(cuts.len(), 4);
    assert!((cuts[0].at - bar(5.0)).abs() < NEAR && (cuts[0].fade - 0.1).abs() < NEAR, "{cuts:?}");
    assert_eq!(s.track.items().filter(|i| i.len < 0.2).count(), 0, "and no sliver is left of the old one");
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn moving_a_cut_takes_the_muted_pieces_cut_there_along_and_stops_at_the_recording() {
    let mut s = guitar();
    let cut = *s.track.cuts().iter().find(|c| (c.at - bar(7.0)).abs() < NEAR).unwrap();
    s.with(|track, reach| track.move_cut(cut.left, cut.right, bar(7.0) + 0.3, reach));
    for it in s.track.items().filter(|i| i.start < bar(8.0) && i.end() > bar(6.0)) {
        let edge = if it.start > bar(6.0) { it.start } else { it.end() };
        assert!((edge - (bar(7.0) + 0.3)).abs() < NEAR, "take {} has its edge at {edge}", s.take(it));
    }
    // The punch has half a second beyond where it was punched out, and no more.
    s.with(|track, reach| track.move_cut(cut.left, cut.right, bar(8.0), reach));
    assert!((s.track.cuts().iter().find(|c| c.left == cut.left).unwrap().at - (bar(7.0) + HANDLE)).abs() < NEAR);
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn glue_joins_a_playing_piece_to_the_pieces_beside_it_that_play_and_carry_on() {
    let mut s = Session::new();
    let id = s.record(bar(1.0), bar(9.0));
    let right = s.track.split(id, bar(3.0)).unwrap();
    let last = s.track.split(right, bar(5.0)).unwrap();
    assert_eq!(s.track.items().count(), 3);
    // A piece that differs in level does not carry on.
    s.track.lanes[0].items[2].gain_db = -3.0;
    assert!(s.with(|track, reach| track.glue_around(right, reach)));
    assert_eq!(s.shape(), [[(bar(1.0), bar(5.0), true), (bar(5.0), bar(9.0), true)]]);
    assert!(!s.with(|track, reach| track.glue_around(last, reach)));
    assert_eq!(s.item(last).gain_db, -3.0);
    assert_eq!(s.check(), Ok(()));
}

#[test]
fn clean_up_deletes_what_does_not_play_and_moves_what_plays_up() {
    let mut s = vocal();
    let before = s.clone();
    s.track.clean_up();
    assert!(s.track.items().all(|i| !i.mute));
    assert_eq!(s.track.lanes.len(), 1, "what plays never overlaps here");
    assert_eq!(s.track.lanes[0].id, before.track.lanes[0].id, "the first lane stays");
    for n in 0..240 {
        let t = n as f64 * 0.1 + 0.033;
        assert_eq!(s.heard(t), before.heard(t), "clean up is heard at {t}");
    }
}

#[test]
fn midi_takes_are_chosen_and_healed_as_audio_is() {
    let mut s = Session::new();
    let tempo = TempoMap::default();
    let clip = Clip::new(vec![Note::new(0, 8 * PPQ, 60, 100)], Vec::new());
    for _ in 0..2 {
        let item = Item::new_midi(clip.clone(), 0.0, 8.0);
        s.with(|track, reach| track.land(item, reach));
    }
    assert_eq!(s.shape(), [[(0.0, 8.0, false)], [(0.0, 8.0, true)]]);
    s.activate(0, 2.0, 4.0, true, true);
    assert_eq!(s.shape()[0], [(0.0, 2.0, false), (2.0, 4.0, true), (4.0, 8.0, false)]);
    assert_eq!(s.shape()[1], [(0.0, 2.0, true), (2.0, 4.0, false), (4.0, 8.0, true)]);
    let lanes: Vec<usize> = s.track.played_midi(None, &tempo).pieces.iter().map(|p| s.track.lane_of(p.item).unwrap()).collect();
    assert_eq!(lanes, [1, 0, 1]);
    s.activate(1, 2.0, 4.0, true, true);
    assert_eq!(s.shape(), [[(0.0, 8.0, false)], [(0.0, 8.0, true)]], "the cuts that say nothing healed");
}

#[test]
fn what_lies_muted_where_nothing_plays_is_what_the_row_shows_dim() {
    let mut s = guitar();
    assert_eq!(s.track.beneath(None), [], "something plays everywhere");
    // The fix at bars 11-12 is muted: nothing plays there, and the long take beneath could.
    let fix = s.track.lanes[1].items.iter().find(|i| i.start >= bar(11.0)).unwrap().id;
    s.track.lanes.iter_mut().flat_map(|l| l.items.iter_mut()).find(|i| i.id == fix).unwrap().mute = true;
    let dim: Vec<(usize, f64, f64)> =
        s.track.beneath(None).iter().map(|p| (s.track.lane_of(p.item.id).unwrap(), p.item.start, p.item.end())).collect();
    assert_eq!(dim, [(0, bar(11.0), bar(13.0))], "the first lane's piece, and not the fix under it again");
    assert!(s.track.beneath(None).iter().all(|p| p.item.mute));
    let lane = s.track.lanes[1].id;
    assert_eq!(s.track.beneath(Some(lane)), [], "a lane heard alone is all the row shows");
}

#[test]
fn the_lanes_are_stacked_where_they_hold_more_than_one_piece_but_for_a_crossfade() {
    let mut s = guitar();
    assert_eq!(s.track.stacked(), [(bar(5.0), bar(7.0)), (bar(11.0), bar(13.0))]);
    // A crossfade at a cut is two pieces deep, and no choice.
    let mut one = Session::new();
    one.record(bar(1.0), bar(3.0));
    one.record(bar(3.0), bar(5.0));
    let cut = one.track.cuts()[0];
    one.with(|track, reach| track.set_cut_fade(cut.left, cut.right, 0.1, reach));
    assert_eq!(one.track.stacked(), []);
    // Beside a stack, the half of it that reaches out from the stack adds nothing to it.
    let cut = *s.track.cuts().iter().find(|c| (c.at - bar(5.0)).abs() < NEAR).unwrap();
    s.with(|track, reach| track.set_cut_fade(cut.left, cut.right, 0.1, reach));
    assert_eq!(s.track.stacked(), [(bar(5.0), bar(7.0)), (bar(11.0), bar(13.0))]);
}

#[test]
fn a_new_lane_takes_a_colour_no_other_lane_of_the_track_has_and_keeps_it() {
    let mut s = vocal();
    let colours = |t: &Track| (0..t.lanes.len()).map(|n| t.lane_colour(n)).collect::<Vec<_>>();
    assert_eq!(colours(&s.track), [0, 1, 2, 3, 4]);
    // A lane that goes takes its colour with it; the others keep theirs, and the next
    // lane takes the one that came free.
    s.track.lanes.remove(1);
    assert_eq!(colours(&s.track), [0, 2, 3, 4]);
    s.track.add_lane();
    assert_eq!(colours(&s.track), [0, 2, 3, 4, 1]);
    // With all taken, the one after its neighbour's.
    s.track.add_lane();
    assert_eq!(colours(&s.track), [0, 2, 3, 4, 1, 2]);
}

/// A small generator, so that a failure can be played again.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// A time on a grid of an eighth of a second, up to 40 seconds.
    fn time(&mut self) -> f64 {
        self.below(320) as f64 / 8.0
    }
}

#[test]
fn no_sequence_of_operations_breaks_an_invariant_or_makes_a_choice_reach_outside_its_range() {
    for seed in 1..=30u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut sessions = [guitar(), vocal()];
        for step in 0..80 {
            let s = &mut sessions[rng.below(2)];
            let before = s.clone();
            let ids: Vec<ItemId> = s.track.items().map(|i| i.id).collect();
            let id = ids[rng.below(ids.len())];
            let (a, b) = {
                let (a, b) = (rng.time(), rng.time());
                (a.min(b), a.max(b) + 0.25)
            };
            let secs = |s: &Session, id: ItemId| s.secs[&s.item(id).source().unwrap()];
            let op = rng.below(11);
            match op {
                0 => {
                    let lane = rng.below(s.track.lanes.len());
                    let grid = rng.below(2) == 0;
                    s.activate(lane, a, b, grid, grid || rng.below(2) == 0);
                    // Outside the range, and the reach of a crossfade around it, nothing changed.
                    for n in 0..160 {
                        let t = n as f64 * 0.25 + 0.06;
                        if t < a - OVERHANG || t > b + OVERHANG {
                            assert_eq!(
                                s.heard(t),
                                before.heard(t),
                                "seed {seed} step {step}: a choice of {a}..{b} is heard at {t}"
                            );
                        }
                    }
                }
                1 => {
                    if s.track.items().count() < 60 {
                        s.record(a, b.min(a + 6.0));
                    }
                }
                2 => {
                    s.track.split(id, a);
                }
                3 => {
                    if let Some(c) = s.track.cuts().get(rng.below(4)).copied() {
                        let to = c.at + rng.below(9) as f64 * 0.1 - 0.4;
                        s.with(|track, reach| track.move_cut(c.left, c.right, to, reach));
                    }
                }
                4 => {
                    if let Some(c) = s.track.cuts().get(rng.below(4)).copied() {
                        let fade = rng.below(4) as f64 * 0.05;
                        s.with(|track, reach| track.set_cut_fade(c.left, c.right, fade, reach));
                    }
                }
                5 | 6 => {
                    let (len, item) = (secs(s, id), s.item(id).clone());
                    let new = if op == 5 { item.trimmed(len, a, item.end()) } else { item.trimmed(len, item.start, b) };
                    put(&mut s.track, new);
                }
                7 => {
                    let item = s.item(id).clone();
                    let start = (item.start + rng.below(9) as f64 * 0.125 - 0.5).max(0.0);
                    put(&mut s.track, Item { start, ..item });
                    s.with(|track, reach| track.land_again(id, &[], reach));
                }
                8 => {
                    // A slip, as far as the file reaches.
                    let (len, mut item) = (secs(s, id), s.item(id).clone());
                    if let Content::Audio { offset, .. } = &mut item.content {
                        *offset = (*offset - 0.05).clamp(0.0, (len - item.len).max(0.0));
                    }
                    put(&mut s.track, item);
                }
                9 => {
                    if s.track.items().count() < 60 {
                        let copy = Item { id: ItemId::new(), start: s.item(id).start + 4.0, ..s.item(id).clone() };
                        s.with(|track, reach| track.land(copy, reach));
                    }
                }
                _ => {
                    if rng.below(8) == 0 {
                        s.track.clean_up();
                        for n in 0..160 {
                            let t = n as f64 * 0.25 + 0.06;
                            assert_eq!(s.heard(t), before.heard(t), "seed {seed} step {step}: clean up is heard at {t}");
                        }
                    } else {
                        s.track.lanes.iter_mut().for_each(|l| l.items.retain(|i| i.id != id));
                        if s.track.items().count() == 0 {
                            *s = before.clone();
                        }
                    }
                }
            }
            assert_eq!(s.check(), Ok(()), "seed {seed} step {step} op {op}");
            // The row is always worked out, whatever piles up.
            let pieces = s.track.played(None);
            assert!(pieces.iter().all(|p| p.item.len > 0.0 && p.item.fade_in.len + p.item.fade_out.len <= p.item.len + NEAR));
            // And all of it flattens to one item, whatever piles up: nothing else is there
            // to play among the pieces.
            let all: Vec<ItemId> = s.track.items().map(|i| i.id).collect();
            if let Some(flat) = s.track.flat(&all, false) {
                let mut copy = s.track.clone();
                assert!(copy.put_flat(&flat, Item::new(SourceId::new(), 0.0, 1.0, 0.0)), "seed {seed} step {step} op {op}");
                assert_eq!(copy.items().filter(|i| !i.mute).count(), 1);
            }
        }
    }
}

/// What is heard of an item, without its id.
type Plain = (f64, f64, Content, f64, Fade, Fade);

fn plain_items(items: &[Item]) -> Vec<Plain> {
    items.iter().map(|i| (i.start, i.len, i.content.clone(), i.gain_db, i.fade_in, i.fade_out)).collect()
}

/// The pieces without their ids: an item heard on both sides of another is two with one id.
fn plain(pieces: &[Piece]) -> Vec<Plain> {
    pieces.iter().map(|p| plain_items(std::slice::from_ref(&p.item)).remove(0)).collect()
}

/// Replaces the item with the same id, as `Op::SetItem` does.
fn put(track: &mut Track, item: Item) {
    for lane in &mut track.lanes {
        if let Some(slot) = lane.items.iter_mut().find(|i| i.id == item.id) {
            *slot = item.clone();
        }
        lane.items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    }
}

/// Where playing pieces pile up: one longer than a few milliseconds inside another, or
/// three over one moment.
fn piled(s: &Session) -> Option<String> {
    let act: Vec<&Item> = s.track.items().filter(|i| !i.mute).collect();
    for x in &act {
        for y in &act {
            if x.id != y.id && x.start >= y.start - NEAR && x.end() <= y.end() + NEAR && x.len > 0.03 {
                return Some(format!("{}..{} inside {}..{}", x.start, x.end(), y.start, y.end()));
            }
        }
        let at = x.start + 1e-5;
        let n = act.iter().filter(|y| y.start <= at && y.end() > at).count();
        if n >= 3 {
            return Some(format!("{n} play at {at}"));
        }
    }
    None
}

/// The spike's first round of observations: a choice beside a crossfade left a sliver of
/// the neighbour playing inside the chosen piece.
#[test]
fn a_choice_beside_a_crossfade_leaves_no_piece_playing_inside_another() {
    let mut s = Session::new();
    s.record(bar(1.0), bar(9.0));
    let two = s.record(bar(5.0), bar(7.0));
    let cut = *s.track.cuts().iter().find(|c| c.left == two).unwrap();
    s.with(|track, reach| track.set_cut_fade(cut.left, cut.right, 0.2, reach));
    // The long take's piece beneath take 2 overlaps its own next piece by the crossfade.
    let under = s.track.items().find(|i| i.mute).unwrap().id;
    s.with(|track, reach| track.choose(under, reach));
    assert_eq!(piled(&s), None);
    s.with(|track, reach| track.choose(two, reach));
    assert_eq!(piled(&s), None);

    // And at random, between every other kind of choice and edit.
    for seed in 1..=200u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut sessions = [guitar(), vocal()];
        for step in 0..60 {
            let s = &mut sessions[rng.below(2)];
            let ids: Vec<ItemId> = s.track.items().map(|i| i.id).collect();
            let id = ids[rng.below(ids.len())];
            let (a, b) = {
                let (a, b) = (rng.below(4000) as f64 / 100.0, rng.below(4000) as f64 / 100.0);
                (a.min(b), a.max(b) + 0.25)
            };
            match rng.below(5) {
                0 => {
                    let lane = rng.below(s.track.lanes.len());
                    s.activate(lane, a, b, true, true);
                }
                1 => {
                    s.record(a, b.min(a + 6.0));
                }
                2 => {
                    if let Some(c) = s.track.cuts().get(rng.below(4)).copied() {
                        let fade = rng.below(25) as f64 * 0.01;
                        s.with(|track, reach| track.set_cut_fade(c.left, c.right, fade, reach));
                    }
                }
                3 => {
                    let muted = Item { mute: true, ..s.item(id).clone() };
                    put(&mut s.track, muted);
                }
                _ => {
                    if piled(s).is_none() {
                        s.with(|track, reach| track.choose(id, reach));
                        assert_eq!(piled(s), None, "seed {seed} step {step}: a choice of {id}");
                    }
                }
            }
            assert!(s.track.items().all(|i| i.len >= MIN_PIECE * 0.1));
        }
    }
}

/// The long take from bar 1 to 9 with a punch at bars 5 to 7, of which the long take plays
/// bar 6 to 6.5 again.
fn guitar_comp() -> Session {
    let mut s = Session::new();
    s.record(bar(1.0), bar(9.0));
    s.record(bar(5.0), bar(7.0));
    s.activate(0, bar(6.0), bar(6.5), true, true);
    s
}

#[test]
fn a_flatten_takes_the_pieces_that_play_and_the_muted_ones_under_them_and_puts_one_item_in_their_place() {
    let mut s = guitar_comp();
    let before = s.clone();
    let all: Vec<ItemId> = s.track.items().map(|i| i.id).collect();
    let flat = s.track.flat(&all, false).unwrap();
    assert_eq!(plain_items(&flat.pieces), plain(&s.track.played(None)), "what plays, as it plays");
    assert_eq!((flat.start, flat.end), (bar(1.0), bar(9.0)));
    assert_eq!(flat.gone.len(), all.len(), "every piece, playing or muted, lies under it");
    let item = Item::new(SourceId::new(), flat.start, flat.end - flat.start, 0.0);
    let id = item.id;
    assert!(s.track.put_flat(&flat, item));
    assert_eq!(s.shape(), [[(bar(1.0), bar(9.0), true)]], "one item on the one lane left");
    assert_eq!(s.track.lanes[0].items[0].id, id);
    assert_eq!(s.track.lanes[0].id, before.track.lanes[0].id);
    assert_eq!(s.track.flat(&[], false), None, "nothing chosen is nothing to flatten");
}

#[test]
fn a_flatten_of_part_leaves_the_rest_as_it_was_and_keeps_a_muted_piece_that_reaches_outside_it() {
    let mut s = guitar_comp();
    // The punch's two ends and the stretch of the long take between them.
    let inside = |i: &&Item| !i.mute && i.start >= bar(5.0) - NEAR && i.end() <= bar(7.0) + NEAR;
    let chosen: Vec<ItemId> = s.track.items().filter(inside).map(|i| i.id).collect();
    assert_eq!(chosen.len(), 3);
    let rest: Vec<Item> = s.track.items().filter(|i| !i.mute && !chosen.contains(&i.id)).cloned().collect();
    // A muted piece made to reach outside the stretch is not under the new item.
    let muted = s.track.items().find(|i| i.mute && i.end() >= bar(7.0) - NEAR).unwrap().clone();
    put(&mut s.track, Item { len: bar(7.5) - muted.start, ..muted.clone() });
    let flat = s.track.flat(&chosen, false).unwrap();
    assert_eq!((flat.start, flat.end), (bar(5.0), bar(7.0)));
    assert!(!flat.gone.contains(&muted.id) && chosen.iter().all(|id| flat.gone.contains(id)));
    let item = Item::new(SourceId::new(), 0.0, 1.0, 0.0);
    let id = item.id;
    assert!(s.track.put_flat(&flat, item));
    let now: Vec<Item> = s.track.items().filter(|i| !i.mute && i.id != id).cloned().collect();
    assert_eq!(now, rest, "the pieces beside it are untouched");
    assert!(s.track.items().any(|i| i.id == muted.id), "the muted piece that reaches outside stays");
    assert_eq!(s.track.items().filter(|i| i.mute).count(), 1, "the others under it went");
}

#[test]
fn a_flatten_is_refused_where_something_else_plays_among_the_pieces() {
    let mut s = guitar_comp();
    let before = s.track.clone();
    let playing: Vec<ItemId> = s.track.played(None).iter().map(|p| p.item.id).collect();
    // The first and the last piece, with all the others playing between them.
    let ends = [playing[0], playing[playing.len() - 1]];
    let flat = s.track.flat(&ends, false).unwrap();
    assert_eq!((flat.start, flat.end), (bar(1.0), bar(9.0)));
    assert!(!s.track.put_flat(&flat, Item::new(SourceId::new(), 0.0, 1.0, 0.0)));
    assert_eq!(s.track, before, "the track is left alone");
    // A piece that plays inside another: the outer one alone is cut by it.
    let mut s = Session::new();
    let outer = s.record(bar(1.0), bar(9.0));
    s.record(bar(5.0), bar(7.0));
    let source = s.item(outer).source();
    let pieces: Vec<Item> = s.track.items().filter(|i| i.source() == source).cloned().collect();
    for piece in pieces {
        put(&mut s.track, Item { mute: false, ..piece });
    }
    let long: Vec<ItemId> = s.track.lanes[0].items.iter().map(|i| i.id).collect();
    let flat = s.track.flat(&long, false).unwrap();
    assert!(!s.track.clone().put_flat(&flat, Item::new(SourceId::new(), 0.0, 1.0, 0.0)), "the punch plays in the middle");
}

#[test]
fn a_flatten_at_a_crossfade_with_a_piece_left_out_keeps_the_crossfade_on_the_new_item() {
    let mut s = Session::new();
    s.record(bar(1.0), bar(9.0));
    let two = s.record(bar(5.0), bar(7.0));
    let cut = *s.track.cuts().iter().find(|c| c.right == two).unwrap();
    s.with(|track, reach| track.set_cut_fade(cut.left, cut.right, 0.2, reach));
    let before = s.track.played(None);
    // From the punch on: the piece before it, which fades into it, is left out.
    let chosen: Vec<ItemId> = before.iter().filter(|p| p.item.id != cut.left).map(|p| p.item.id).collect();
    let flat = s.track.flat(&chosen, false).unwrap();
    assert!((flat.fade_in.len - 0.2).abs() < NEAR, "the crossfade is the new item's fade in: {:?}", flat.fade_in);
    let item = Item::new(SourceId::new(), 0.0, 1.0, 0.0);
    let id = item.id;
    assert!(s.track.put_flat(&flat, item));
    let after = s.track.played(None);
    assert_eq!(after[0].item, before[0].item, "the piece before it fades out as it did");
    assert!(s.track.cuts().iter().any(|c| c.left == cut.left && c.right == id && (c.fade - 0.2).abs() < NEAR));
}

#[test]
fn two_copies_of_one_clip_one_after_the_other_do_not_carry_on_and_a_new_item_is_never_glued_to_what_was_there() {
    let tempo = TempoMap::default();
    let clip = Clip::new(vec![Note::new(0, PPQ, 60, 100)], Vec::new());
    let (a, b) = (Item::new_midi(clip.clone(), 0.0, 2.0), Item::new_midi(clip.clone(), 2.0, 2.0));
    assert!(!takes::seamless(&a, &b, &tempo), "the second repeats the first");
    let (left, right) = a.split_at(1.0);
    assert!(takes::seamless(&left, &right, &tempo), "the halves of a split carry on");
    // Empty items carry on from each other in every way, and still stay two when one lands.
    let mut s = Session::new();
    let empty = |start: f64| Item::new_midi(Clip::default(), start, 2.0);
    let first = s.with(|track, reach| track.land(empty(0.0), reach));
    let second = s.with(|track, reach| track.land(empty(2.0), reach));
    assert_eq!(s.shape(), [[(0.0, 2.0, true), (2.0, 4.0, true)]]);
    assert!(s.track.items().any(|i| i.id == first) && s.track.items().any(|i| i.id == second));
}
