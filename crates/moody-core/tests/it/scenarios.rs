//! The scenarios of `spikes/SCENARIOS.md` as far as the actions reach without the window's
//! gestures (those come with step 3 of takes as lanes): what a player does with punches
//! and attempts, walked through the real actions, and what is heard after each step.
//! Bars are at 120 bpm in 4/4, and bar 1 begins at two seconds, so that an attempt can
//! start before it.

use moody_core::{Flattened, Recorded, Session, add_recordings, flatten, flatten_plan};
use moody_model::*;
use serde_json::{Value, json};

fn bar(b: f64) -> f64 {
    b * 2.0
}

struct Scene {
    s: Session,
    track: TrackId,
    /// The recordings in the order they were made.
    takes: Vec<SourceId>,
}

impl Scene {
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        let track = Track::new("Part");
        let id = track.id;
        s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
        Self { s, track: id, takes: Vec::new() }
    }

    /// An attempt from bar `from` to bar `to`, with a second of pre-roll and post-roll in
    /// its file. Its place among the takes, counted from 1.
    fn record(&mut self, from: f64, to: f64) -> usize {
        let id = SourceId::new();
        let frames = ((bar(to) - bar(from) + 2.0) * 48_000.0) as u64;
        let source = Source {
            id,
            path: format!("take {}.wav", self.takes.len() + 1),
            hash: id.to_string(),
            rate: 48_000,
            channels: 1,
            frames,
        };
        let take = Recorded { track: self.track, source, file_start: bar(from) - 1.0, from: bar(from), until: bar(to) };
        add_recordings(&mut self.s, vec![take]).unwrap();
        self.takes.push(id);
        self.takes.len()
    }

    fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    fn take_of(&self, item: &Item) -> usize {
        self.takes.iter().position(|s| Some(*s) == item.source()).map_or(0, |n| n + 1)
    }

    /// What is heard: (take, from bar, to bar), to a thousandth of a bar, pieces of one
    /// take that carry on from each other as one.
    fn heard(&self) -> Vec<(usize, f64, f64)> {
        let bars = |t: f64| (t / 2.0 * 1e3).round() / 1e3;
        let mut out: Vec<(usize, f64, f64)> = Vec::new();
        let mut last: Option<Item> = None;
        for piece in self.track().played(None) {
            let item = piece.item;
            let carries_on = last.as_ref().is_some_and(|l| (l.end() - item.start).abs() < 1e-6 && l.runs_into(&item));
            match out.last_mut().filter(|_| carries_on) {
                Some(whole) => whole.2 = bars(item.end()),
                None => out.push((self.take_of(&item), bars(item.start), bars(item.end()))),
            }
            last = Some(item);
        }
        out
    }

    /// The take heard at bar `b`.
    fn at(&self, b: f64) -> usize {
        let t = bar(b) + 1e-4;
        self.track().played(None).iter().find(|p| p.item.start <= t && p.item.end() > t).map_or(0, |p| self.take_of(&p.item))
    }

    /// The piece of `take` that lies over bar `b`, playing or not.
    fn piece(&self, take: usize, b: f64) -> Item {
        let t = bar(b) + 1e-4;
        let found = self.track().items().find(|i| self.take_of(i) == take && i.start <= t && i.end() > t);
        found.unwrap_or_else(|| panic!("take {take} has nothing at bar {b}")).clone()
    }

    fn lane_of(&self, take: usize) -> String {
        let lane = self.track().lanes.iter().find(|l| l.items.iter().any(|i| self.take_of(i) == take));
        lane.unwrap_or_else(|| panic!("take {take} is on no lane")).id.to_string()
    }

    fn run(&mut self, action: &str, args: Value) {
        self.s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    }

    /// The swipe: the lane of `take` plays from bar `from` to bar `to`.
    fn swipe(&mut self, take: usize, from: f64, to: f64) {
        let lane = self.lane_of(take);
        self.run("lanes.activate", json!({ "lane": lane, "start": bar(from), "end": bar(to) }));
    }

    /// The click on a piece.
    fn choose(&mut self, item: ItemId) {
        self.run("lanes.choose", json!({ "item": item.to_string() }));
    }

    fn select(&mut self, items: &[ItemId]) {
        self.s.view_mut().selection.items = items.iter().copied().collect();
    }

    /// Cuts every lane at bar `b`, as `S` with nothing selected.
    fn cut_all(&mut self, b: f64) {
        self.select(&[]);
        self.split(b);
    }

    /// Cuts the selected items at bar `b`, or every lane with nothing selected.
    fn split(&mut self, b: f64) {
        self.run("cursor.set", json!({ "seconds": bar(b) }));
        self.run("item.split_at_cursor", Value::Null);
    }

    /// The playing pieces from bar `from` to bar `to`.
    fn playing(&self, from: f64, to: f64) -> Vec<ItemId> {
        let inside = |i: &&Item| !i.mute && i.start >= bar(from) - 1e-6 && i.end() <= bar(to) + 1e-6;
        self.track().items().filter(inside).map(|i| i.id).collect()
    }

    /// What is heard from bar `from` to bar `to`, with where in each take's file, counted
    /// from `from`: for telling that a copy sounds as the original.
    fn sound(&self, from: f64, to: f64) -> Vec<(usize, i64, i64, i64)> {
        let us = |t: f64| (t * 1e6).round() as i64;
        let pieces = self.track().played(None);
        let inside = pieces.iter().filter(|p| p.item.end() > bar(from) + 1e-6 && p.item.start < bar(to) - 1e-6);
        inside
            .map(|p| {
                let (a, b) = (p.item.start.max(bar(from)), p.item.end().min(bar(to)));
                (self.take_of(&p.item), us(a - bar(from)), us(b - bar(from)), us(p.item.source_at(a).unwrap()))
            })
            .collect()
    }
}

/// G1: the long take, two punches at bars 5–6 and one at 11–12.
fn g1() -> Scene {
    let mut scene = Scene::new();
    scene.record(1.0, 17.0);
    scene.record(5.0, 7.0);
    scene.record(5.0, 7.0);
    scene.record(11.0, 13.0);
    scene
}

#[test]
fn g1_mistakes_are_fixed_with_punches_and_the_first_attempt_comes_back_with_one_click() {
    let mut scene = g1();
    // 4. The long take, with the last punch at 5–6 and the fix at 11–12.
    assert_eq!(scene.heard(), [(1, 1.0, 5.0), (3, 5.0, 7.0), (1, 7.0, 11.0), (4, 11.0, 13.0), (1, 13.0, 17.0)]);
    assert_eq!(scene.track().lanes.len(), 3, "the fix at 11–12 found room on the second lane");
    // 5. The first attempt at 5–6 after all: one click on it.
    let first = scene.piece(2, 5.5).id;
    scene.choose(first);
    assert_eq!(scene.heard(), [(1, 1.0, 5.0), (2, 5.0, 7.0), (1, 7.0, 11.0), (4, 11.0, 13.0), (1, 13.0, 17.0)]);
    // And back again is one click too, and one undo step each.
    let second = scene.piece(3, 5.5).id;
    scene.choose(second);
    assert_eq!(scene.at(5.5), 3);
    assert!(scene.s.undo());
    assert_eq!(scene.at(5.5), 2);
}

#[test]
fn g2_new_locators_cut_the_older_attempts_and_each_is_still_one_click_away() {
    let mut scene = g1();
    // 1. Earlier and longer: bars 4.5 to 7.
    scene.record(4.5, 7.0);
    assert_eq!(scene.heard()[..3], [(1, 1.0, 4.5), (5, 4.5, 7.0), (1, 7.0, 11.0)]);
    // 2. Only the middle: bars 5.25 to 5.75.
    scene.record(5.25, 5.75);
    // 3. What is heard at 4.5–7, and the earlier attempts are whole pieces, a click away.
    assert_eq!(scene.heard()[1..4], [(5, 4.5, 5.25), (6, 5.25, 5.75), (5, 5.75, 7.0)]);
    let third = scene.piece(3, 6.0);
    assert!(third.mute && third.start == bar(5.0) && third.end() == bar(7.0), "the second punch is still one piece");
    scene.choose(third.id);
    assert_eq!(scene.heard()[1..3], [(5, 4.5, 5.0), (3, 5.0, 7.0)], "it plays over its own length, and the newest gave way");
    assert!(scene.s.undo());
    // 4. The newest takes over a little earlier, without recording again.
    let (left, right) = (scene.piece(5, 5.0).id, scene.piece(6, 5.5).id);
    scene.run("lanes.move_cut", json!({ "left": left.to_string(), "right": right.to_string(), "to": bar(5.25) - 0.2 }));
    assert_eq!(scene.heard()[1..4], [(5, 4.5, 5.15), (6, 5.15, 5.75), (5, 5.75, 7.0)]);
}

#[test]
fn g3_the_part_moves_as_a_selection_a_stretch_is_copied_as_it_sounds_and_a_punch_slips() {
    let mut scene = g1();
    let lanes = scene.track().lanes.len();
    // 1. The whole part, with all its attempts, one bar later.
    scene.run("select.all_items", Value::Null);
    scene.run("item.move_by", json!({ "seconds": bar(1.0) }));
    assert_eq!(scene.heard(), [(1, 2.0, 6.0), (3, 6.0, 8.0), (1, 8.0, 12.0), (4, 12.0, 14.0), (1, 14.0, 18.0)]);
    assert_eq!(scene.track().lanes.len(), lanes);
    assert!(scene.piece(2, 6.5).mute, "the attempt that is not heard came along");
    // 2. Bars 5–8 as they sound now, to bars 13–16: cut at both ends, select what plays,
    // copy it eight bars later.
    let was = scene.sound(5.0, 9.0);
    scene.cut_all(5.0);
    scene.cut_all(9.0);
    let pieces = scene.playing(5.0, 9.0);
    assert_eq!(pieces.len(), 3);
    scene.select(&pieces);
    scene.run("item.duplicate_to", json!({ "seconds": bar(8.0) }));
    assert_eq!(scene.sound(13.0, 17.0), was, "the copy sounds as the original does");
    assert_eq!(scene.sound(5.0, 9.0), was);
    assert_eq!(scene.heard().last(), Some(&(1, 17.0, 18.0)), "the long take plays on after the copy");
    assert!(scene.piece(4, 13.0).mute, "what played there is under the copy, muted");
    // 3. One punch a few milliseconds later against the long take: its content slips,
    // its edges stay.
    let punch = scene.piece(3, 6.5);
    scene.select(&[punch.id]);
    scene.run("item.slip_by", json!({ "seconds": 0.005 }));
    let slipped = scene.piece(3, 6.5);
    assert_eq!((slipped.start, slipped.len), (punch.start, punch.len));
    assert!((slipped.offset().unwrap() - punch.offset().unwrap()).abs() > 0.004);
    assert_eq!(scene.sound(13.0, 17.0), was);
}

/// V1: the verse three times, each starting elsewhere, and one line redone twice.
fn v1() -> Scene {
    let mut scene = Scene::new();
    scene.record(1.0, 9.0);
    scene.record(0.5, 9.0);
    scene.record(3.0, 11.0);
    scene.record(5.0, 7.0);
    scene.record(5.0, 7.0);
    scene
}

#[test]
fn v1_a_session_without_locators_leaves_five_lanes_and_the_newest_is_heard() {
    let scene = v1();
    assert_eq!(scene.track().lanes.len(), 5);
    assert_eq!(scene.heard(), [(2, 0.5, 3.0), (3, 3.0, 5.0), (5, 5.0, 7.0), (3, 7.0, 11.0)]);
    // Every attempt is there to choose from: nothing was lost, only cut and muted.
    for take in 1..=5 {
        assert!(scene.track().items().any(|i| scene.take_of(i) == take));
    }
    assert!(scene.piece(1, 2.0).mute && scene.piece(4, 6.0).mute);
}

/// V2: the best attempt chosen for each of the four lines.
fn v2() -> Scene {
    let mut scene = v1();
    scene.swipe(1, 1.0, 3.0);
    scene.swipe(2, 3.0, 5.0);
    scene.swipe(4, 5.0, 7.0);
    scene.swipe(3, 7.0, 9.0);
    scene
}

#[test]
fn v2_lines_are_chosen_by_swipes_a_word_by_a_swipe_between_words_and_a_cut_is_faded_and_moved() {
    let mut scene = v1();
    // 1. Each attempt of the first line alone: hearing a lane changes nothing in the song.
    let before = scene.s.project().clone();
    for take in [1, 2] {
        let lane = scene.lane_of(take);
        scene.run("lane.audition", json!({ "lane": lane }));
        assert_eq!(scene.s.view().audition.map(|l| l.to_string()), Some(lane));
    }
    let lane = scene.lane_of(2);
    scene.run("lane.audition", json!({ "lane": lane }));
    assert_eq!(scene.s.view().audition, None);
    assert_eq!(*scene.s.project(), before);
    // 2. The best attempt for each line.
    let mut scene = v2();
    assert_eq!(scene.heard(), [(2, 0.5, 1.0), (1, 1.0, 3.0), (2, 3.0, 5.0), (4, 5.0, 7.0), (3, 7.0, 11.0)]);
    // 3. One word of the second line from another attempt.
    scene.swipe(3, 3.5, 4.0);
    assert_eq!(scene.heard()[2..5], [(2, 3.0, 3.5), (3, 3.5, 4.0), (2, 4.0, 5.0)]);
    // 4. A short crossfade on one of those cuts, and another cut a little earlier.
    let (left, right) = (scene.piece(2, 3.25).id, scene.piece(3, 3.75).id);
    scene.run("lanes.set_cut_fade", json!({ "left": left.to_string(), "right": right.to_string(), "seconds": 0.04 }));
    let cut = scene.track().cuts().into_iter().find(|c| c.left == left).unwrap();
    assert!((cut.fade - 0.04).abs() < 1e-9 && (cut.at - bar(3.5)).abs() < 1e-9, "{cut:?}");
    let (left, right) = (scene.piece(3, 3.75).id, scene.piece(2, 4.5).id);
    scene.run("lanes.move_cut", json!({ "left": left.to_string(), "right": right.to_string(), "to": bar(4.0) - 0.1 }));
    assert_eq!(scene.heard()[4], (2, 3.95, 5.0));
}

#[test]
fn v3_a_word_is_moved_and_another_stretched_on_its_own_piece() {
    let mut scene = v2();
    // 1. A word of the first line is early: cut out, and moved 30 ms later.
    let line = scene.piece(1, 2.0).id;
    scene.select(&[line]);
    scene.split(2.0);
    scene.split(2.5);
    let (before, word, after) = (scene.piece(1, 1.5), scene.piece(1, 2.25), scene.piece(1, 2.75));
    scene.select(&[word.id]);
    scene.run("item.move_by", json!({ "seconds": 0.03 }));
    let moved = scene.piece(1, 2.25);
    assert!((moved.start - word.start - 0.03).abs() < 1e-9);
    // 3. Its neighbours are as they were: it leaves a gap before it and fades into the next.
    assert_eq!(scene.piece(1, 1.5), before);
    assert_eq!(scene.piece(1, 2.75).len, after.len);
    let cut = scene.track().cuts().into_iter().find(|c| c.left == word.id).unwrap();
    assert!((cut.fade - 0.03).abs() < 1e-9, "{cut:?}");
    // 2. A word that ends too soon is stretched to end later: the piece alone.
    let short = scene.piece(1, 1.5);
    scene.select(&[short.id]);
    scene.run("item.set_stretch", json!({ "ratio": 1.01 }));
    let long = scene.piece(1, 1.5);
    assert!((long.len - short.len * 1.01).abs() < 1e-6 && long.start == short.start);
    assert_eq!(scene.piece(1, 2.25), moved);
}

#[test]
fn v4_a_level_belongs_to_the_piece_and_stays_behind_when_another_attempt_is_chosen() {
    let mut scene = v2();
    // 1. The line at bars 5–6 cut into its words, one turned down and one up.
    let line = scene.piece(4, 6.0).id;
    scene.select(&[line]);
    for b in [5.5, 6.0, 6.5] {
        scene.split(b);
    }
    let (down, up) = (scene.piece(4, 5.75).id, scene.piece(4, 6.25).id);
    scene.select(&[down]);
    scene.run("item.set_gain", json!({ "db": -6.0 }));
    scene.select(&[up]);
    scene.run("item.set_gain", json!({ "db": 3.0 }));
    assert_eq!(scene.playing(5.0, 7.0).len(), 4, "four words, each a piece with a level of its own");
    // 2. Another attempt for the word that was turned down: it comes at its own level.
    scene.swipe(5, 5.5, 6.0);
    assert_eq!(scene.at(5.75), 5);
    assert_eq!(scene.piece(5, 5.75).gain_db, 0.0);
    let old = scene.piece(4, 5.75);
    assert!(old.mute && old.gain_db == -6.0, "the level stays with the piece it was set on");
    assert_eq!(scene.piece(4, 6.25).gain_db, 3.0);
    // And back: the word is turned down again.
    scene.choose(old.id);
    assert_eq!((scene.at(5.75), scene.piece(4, 5.75).gain_db), (4, -6.0));
}

#[test]
fn v6_a_word_from_an_attempt_that_is_not_heard_is_copied_to_another_place_and_levelled_there() {
    let mut scene = v2();
    // 1. In an attempt that is not the chosen one: split before and after a good word.
    let attempt = scene.piece(5, 6.0);
    assert!(attempt.mute);
    scene.select(&[attempt.id]);
    scene.split(5.5);
    scene.split(6.0);
    let word = scene.piece(5, 5.75);
    assert!(word.mute && (word.len - 1.0).abs() < 1e-9);
    let heard = scene.heard();
    // 2. A copy of it two bars later, where the word is sung again: a copy of a piece
    // that does not play does not play either, and one click makes it heard.
    scene.select(&[word.id]);
    scene.run("item.duplicate_to", json!({ "seconds": bar(2.0) }));
    assert_eq!(scene.heard(), heard);
    let copy = *scene.s.view().selection.items.iter().next().unwrap();
    scene.choose(copy);
    assert_eq!(scene.at(7.75), 5);
    assert_eq!(scene.heard()[4..7], [(3, 7.0, 7.5), (5, 7.5, 8.0), (3, 8.0, 11.0)]);
    // 3. Turned down a little: the copy alone.
    scene.select(&[copy]);
    scene.run("item.set_gain", json!({ "db": -2.0 }));
    assert_eq!(scene.piece(5, 7.75).gain_db, -2.0);
    assert_eq!(scene.piece(5, 5.75).gain_db, 0.0);
}

#[test]
fn v5_the_comped_verse_moves_and_copies_as_a_selection_and_flattens_to_one_item() {
    let mut scene = v2();
    // 1. The whole comped verse half a bar later.
    let was = scene.sound(0.5, 11.0);
    scene.run("select.all_items", Value::Null);
    scene.run("item.move_by", json!({ "seconds": bar(0.5) }));
    assert_eq!(scene.sound(1.0, 11.5), was);
    // 2. A second verse sixteen bars later, and one choice changed in the copy only.
    let (lanes, count) = (scene.track().lanes.len(), scene.track().items().count());
    scene.run("item.duplicate_to", json!({ "seconds": bar(16.0) }));
    assert_eq!(scene.sound(17.0, 27.5), was);
    assert_eq!((scene.track().lanes.len(), scene.track().items().count()), (lanes, 2 * count), "the attempts came along");
    let first = scene.sound(1.0, 11.5);
    scene.swipe(2, 17.5, 19.5);
    assert_eq!((scene.at(18.0), scene.at(2.0)), (2, 1));
    assert_eq!(scene.sound(1.0, 11.5), first, "the first verse is as it was");
    // 3. The first verse as one plain item, when everything is settled.
    let verse: Vec<ItemId> = scene.track().items().filter(|i| i.end() <= bar(12.0)).map(|i| i.id).collect();
    scene.select(&verse);
    let second = scene.sound(17.0, 27.5);
    let plan = flatten_plan(&scene.s).unwrap();
    assert_eq!(plan.audio.len(), 1);
    let flat = plan.audio[0].clone();
    assert_eq!((flat.flat.start, flat.flat.end), (bar(1.0), bar(11.5)));
    // The file a render of those pieces would have written.
    let id = SourceId::new();
    let frames = ((flat.flat.end - flat.flat.start) * 48_000.0) as u64;
    let source = Source { id, path: "audio/Part flat.wav".into(), hash: "flat".into(), rate: 48_000, channels: 2, frames };
    let made = flatten(&mut scene.s, &plan, vec![Flattened { flatten: flat, source, offset: 0.0 }]).unwrap();
    let left: Vec<&Item> = scene.track().items().filter(|i| i.end() <= bar(12.0)).collect();
    assert_eq!(left.len(), 1, "one item, and the attempts under it are gone");
    assert_eq!((left[0].id, left[0].start, left[0].end(), left[0].source()), (made[0], bar(1.0), bar(11.5), Some(id)));
    assert_eq!(scene.sound(17.0, 27.5), second, "the second verse still has its attempts");
    assert_eq!(scene.track().lanes.len(), lanes);
    assert!(scene.s.undo());
    assert_eq!(scene.sound(1.0, 11.5), first);
}
