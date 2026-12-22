//! The scenarios of `spikes/SCENARIOS.md` through the window (DESIGN §7, "Takes"): what a
//! player does with punches and attempts, done with the gestures the window has for it,
//! and what is heard after each step. The same walks through the actions alone are in
//! `moody-core/tests/it/scenarios.rs`. Bars are at 120 bpm in 4/4, a bar is two seconds,
//! and the recordings are made without a device, as the rig's are.

use super::*;
use moody_core::{Recorded, add_recordings};
use moody_model::{Source, SourceId, Track};
use serde_json::json;

fn bar(b: f64) -> f64 {
    b * 2.0
}

/// A window with an empty track "Part" to record on and one under it, "Double", which
/// holds a recording as long as the song, shown at a zoom that keeps bar `until` in sight.
struct Scene {
    rig: Rig,
    /// The recordings in the order they were made.
    takes: Vec<SourceId>,
}

impl Scene {
    /// An overlap of up to a quarter of a second is a crossfade, as in the spike.
    fn new(test: &str, until: f64) -> Self {
        let mut rig = Rig::open_with_files(test, vec![], None, Some("crossfade_max = 0.25\n"));
        rig.app.empty_idea();
        for name in ["Part", "Double"] {
            rig.app.session_mut().run("track.add", json!({ "name": name })).unwrap();
        }
        rig.frame(vec![], NONE);
        // The view zooms out no further than the song is long.
        let id = SourceId::new();
        let frames = (bar(until) * 48_000.0) as u64;
        let source = Source { id, path: "double.wav".into(), hash: id.to_string(), rate: 48_000, channels: 1, frames };
        let double = Recorded { track: rig.tracks()[1].id, source, file_start: 0.0, from: 0.0, until: bar(until) };
        add_recordings(rig.app.session_mut(), vec![double]).unwrap();
        rig.app.session_mut().view_mut().selection = Default::default();
        rig.frame(vec![], NONE);
        let fits = |rig: &Rig| rig.at(bar(until), 0, 0.0).x < rig.app.layout().lanes.right() - 20.0;
        for _ in 0..40 {
            if !fits(&rig) {
                rig.key(Key::Minus, CMD);
            }
        }
        assert!(fits(&rig), "bar {until} is not in sight at {} points a second", rig.app.layout().pps);
        Self { rig, takes: Vec::new() }
    }

    fn pps(&self) -> f64 {
        self.rig.app.layout().pps
    }

    /// An attempt from bar `from` to bar `to`, with a second of pre-roll and post-roll in
    /// its file. Its place among the takes, counted from 1.
    fn record(&mut self, from: f64, to: f64) -> usize {
        let id = SourceId::new();
        let frames = ((bar(to) - bar(from) + 2.0) * 48_000.0) as u64;
        let path = format!("take {}.wav", self.takes.len() + 1);
        let source = Source { id, path, hash: id.to_string(), rate: 48_000, channels: 1, frames };
        let track = self.rig.tracks()[0].id;
        let take = Recorded { track, source, file_start: bar(from) - 1.0, from: bar(from), until: bar(to) };
        add_recordings(self.rig.app.session_mut(), vec![take]).unwrap();
        self.rig.frame(vec![], NONE);
        self.takes.push(id);
        self.takes.len()
    }

    fn track(&self) -> &Track {
        self.rig.tracks()[0]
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

    /// The point at bar `b` in the track's own row.
    fn on_row(&self, b: f64) -> egui::Pos2 {
        self.rig.at(bar(b), 0, 0.6)
    }

    /// The point at bar `b` in the row of the lane that holds `take`.
    fn on_take(&self, take: usize, b: f64) -> egui::Pos2 {
        let lane = self.track().lanes.iter().position(|l| l.items.iter().any(|i| self.take_of(i) == take));
        self.rig.on_lane(bar(b), lane.unwrap_or_else(|| panic!("take {take} is on no lane")), 0.6)
    }

    /// A swipe: the lane of `take` plays from bar `from` to bar `to`.
    fn swipe(&mut self, take: usize, from: f64, to: f64) {
        let (mut a, b) = (self.on_take(take, from), self.on_take(take, to));
        // On the take's edge a press trims it: the swipe sets out just inside.
        let t = bar(from);
        if self.track().items().any(|i| self.take_of(i) == take && ((i.start - t).abs() < 1e-3 || (i.end() - t).abs() < 1e-3)) {
            a.x += 7.0 * (b.x - a.x).signum();
        }
        self.rig.wait(1.0);
        self.rig.swipe(a, b);
    }

    /// `⌥`-double-click on the piece of `take` at bar `b`, in its lane.
    fn choose(&mut self, take: usize, b: f64) {
        let at = self.on_take(take, b);
        self.rig.wait(1.0);
        self.rig.click(at, ALT);
        self.rig.click(at, ALT);
    }

    /// Nothing selected, as Escape leaves it.
    fn deselect(&mut self) {
        self.rig.click(self.rig.empty_lanes(), CMD);
        self.rig.app.session_mut().view_mut().selection.tracks.clear();
        assert_eq!(self.rig.selected(), 0);
    }

    /// `S` at bar `b`: the selected items are cut there, or every lane with nothing selected.
    fn split(&mut self, b: f64) {
        self.rig.playhead_to(bar(b));
        self.rig.key(Key::S, NONE);
    }

    fn undo(&mut self) {
        self.rig.key(Key::Z, CMD);
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// G1: the long take, two punches at bars 5–6 and one at 11–12.
fn g1(test: &str) -> Scene {
    let mut scene = Scene::new(test, 19.0);
    scene.record(1.0, 17.0);
    scene.record(5.0, 7.0);
    scene.record(5.0, 7.0);
    scene.record(11.0, 13.0);
    scene
}

#[test]
fn g1_mistakes_are_fixed_with_punches_and_the_first_attempt_comes_back_with_one_click() {
    let mut scene = Scene::new("scene-g1", 19.0);
    // 1. The whole part: one lane, and no lanes to show.
    scene.record(1.0, 17.0);
    assert_eq!(scene.rig.app.layout().rows_height, 2.0 * scene.rig.app.layout().track_h);
    // 2, 3. Punches: the first one that adds a lane shows the lanes.
    scene.record(5.0, 7.0);
    assert!(scene.rig.app.layout().rows_height > 2.0 * scene.rig.app.layout().track_h);
    scene.record(5.0, 7.0);
    scene.record(11.0, 13.0);
    // 4. The long take, with the last punch at 5–6 and the fix at 11–12.
    assert_eq!(scene.heard(), [(1, 1.0, 5.0), (3, 5.0, 7.0), (1, 7.0, 11.0), (4, 11.0, 13.0), (1, 13.0, 17.0)]);
    assert_eq!(scene.track().lanes.len(), 3, "the fix at 11–12 found room on the second lane");
    // 5. The first attempt at 5–6 after all: one ⌥-click on it.
    let first = scene.on_take(2, 5.5);
    scene.rig.click(first, ALT);
    assert_eq!(scene.heard(), [(1, 1.0, 5.0), (2, 5.0, 7.0), (1, 7.0, 11.0), (4, 11.0, 13.0), (1, 13.0, 17.0)]);
    // And back with `⌥`-double-click, one undo step each.
    scene.choose(3, 5.5);
    assert_eq!(scene.at(5.5), 3);
    scene.undo();
    assert_eq!(scene.at(5.5), 2);
}

#[test]
fn g2_new_locators_cut_the_older_attempts_and_the_cut_is_dragged_earlier_in_the_row() {
    let mut scene = g1("scene-g2");
    // 1. Earlier and longer: bars 4.5 to 7.
    scene.record(4.5, 7.0);
    assert_eq!(scene.heard()[..3], [(1, 1.0, 4.5), (5, 4.5, 7.0), (1, 7.0, 11.0)]);
    // 2. Only the middle: bars 5.25 to 5.75.
    scene.record(5.25, 5.75);
    // 3. What is heard at 4.5–7, and the earlier attempts are whole pieces, a click away.
    assert_eq!(scene.heard()[1..4], [(5, 4.5, 5.25), (6, 5.25, 5.75), (5, 5.75, 7.0)]);
    let third = scene.piece(3, 6.0);
    assert!(third.mute && third.start == bar(5.0) && third.end() == bar(7.0), "the second punch is still one piece");
    scene.choose(3, 6.0);
    assert_eq!(scene.heard()[1..3], [(5, 4.5, 5.0), (3, 5.0, 7.0)], "it plays over its own length, and the newest gave way");
    scene.undo();
    // 4. The newest takes over a little earlier, without recording again: the line between
    // the two pieces in the track's row, dragged eight points to the left.
    let cut = scene.on_row(5.25);
    scene.rig.wait(1.0);
    scene.rig.drag(cut, cut - vec2(8.0, 0.0), CMD);
    let (left, right) = (scene.piece(5, 5.0), scene.piece(6, 5.5));
    let to = bar(5.25) - 8.0 / scene.pps();
    assert!(near(left.end(), to) && near(right.start, to), "{} and {} against {to}", left.end(), right.start);
    assert_eq!(scene.rig.app.session().undo_title(), Some("Move cut"));
    assert_eq!(scene.at(5.24), 6);
}

#[test]
fn g3_the_part_moves_as_a_selection_a_stretch_is_copied_as_it_sounds_and_a_punch_slips() {
    let mut scene = g1("scene-g3");
    let lanes = scene.track().lanes.len();
    // 1. The whole part, with all its attempts, one bar later: the track, `⌘A`, and a drag
    // of one of its pieces.
    scene.rig.click(scene.rig.head(0).rect.left_top() + vec2(40.0, 12.0), NONE);
    scene.rig.key(Key::A, CMD);
    assert_eq!(scene.rig.selected(), scene.track().items().count());
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(2.0), scene.on_row(3.0), NONE);
    assert_eq!(scene.heard(), [(1, 2.0, 6.0), (3, 6.0, 8.0), (1, 8.0, 12.0), (4, 12.0, 14.0), (1, 14.0, 18.0)]);
    assert_eq!(scene.track().lanes.len(), lanes);
    assert!(scene.piece(2, 6.5).mute, "the attempt that is not heard came along");
    // 2. Bars 5–8 as they sound now, to bars 13–16: `S` with nothing selected cuts every
    // lane at both ends, a rubber band from empty space on the last lane up over the row
    // takes the stretch on every lane, and an `⌥`-drag copies it eight bars later.
    let was = scene.sound(5.0, 9.0);
    scene.deselect();
    scene.split(5.0);
    scene.split(9.0);
    assert!(scene.track().lanes.iter().all(|l| l.items.iter().all(|i| i.start >= bar(9.0) - 1e-6 || i.end() <= bar(9.0) + 1e-6)));
    scene.rig.wait(1.0);
    scene.rig.drag(scene.rig.on_lane(bar(8.95), 2, 0.5), scene.rig.at(bar(5.05), 0, 0.3), NONE);
    let band = scene.rig.selected_items();
    let inside = |i: &Item| i.start >= bar(5.0) - 1e-6 && i.end() <= bar(9.0) + 1e-6;
    assert_eq!(band, scene.track().items().filter(|i| inside(i)).map(|i| i.id).collect());
    assert_eq!(band.len(), 5, "three pieces that play and the two attempts under the punch");
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(5.5), scene.on_row(13.5), ALT);
    assert_eq!(scene.sound(13.0, 17.0), was, "the copy sounds as the original does");
    assert_eq!(scene.sound(5.0, 9.0), was);
    assert_eq!(scene.heard().last(), Some(&(1, 17.0, 18.0)), "the long take plays on after the copy");
    assert!(scene.piece(4, 13.0).mute, "what played there is under the copy, muted");
    assert_eq!(scene.rig.app.session().undo_title(), Some("Duplicate items"));
    // 3. One punch a little later against the long take: `⌃`-drag slips its content, and
    // its edges stay.
    let punch = scene.piece(3, 6.5);
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(6.5), scene.on_row(6.5) + vec2(4.0, 0.0), CTRL);
    let slipped = scene.piece(3, 6.5);
    assert_eq!((slipped.start, slipped.len), (punch.start, punch.len));
    assert!((slipped.offset().unwrap() - punch.offset().unwrap()).abs() > 0.004);
}

/// V1: the verse three times, each starting elsewhere, and one line redone twice.
fn v1(test: &str, until: f64) -> Scene {
    let mut scene = Scene::new(test, until);
    scene.record(1.0, 9.0);
    scene.record(0.5, 9.0);
    scene.record(3.0, 11.0);
    scene.record(5.0, 7.0);
    scene.record(5.0, 7.0);
    scene
}

/// V2: the best attempt chosen for each of the four lines, by swipes along its lane.
fn v2(test: &str, until: f64) -> Scene {
    let mut scene = v1(test, until);
    scene.swipe(1, 1.0, 3.0);
    scene.swipe(2, 3.0, 5.0);
    scene.swipe(4, 5.0, 7.0);
    scene.swipe(3, 7.0, 9.0);
    assert_eq!(scene.heard(), [(2, 0.5, 1.0), (1, 1.0, 3.0), (2, 3.0, 5.0), (4, 5.0, 7.0), (3, 7.0, 11.0)]);
    scene
}

#[test]
fn v1_a_session_without_locators_leaves_five_lanes_and_the_window_shows_what_there_is_to_choose() {
    let scene = v1("scene-v1", 12.0);
    assert_eq!(scene.track().lanes.len(), 5);
    assert_eq!(scene.heard(), [(2, 0.5, 3.0), (3, 3.0, 5.0), (5, 5.0, 7.0), (3, 7.0, 11.0)]);
    // 5. Every attempt has a row of its own under the track, by name, with the empty row
    // under them; and the row is marked where there is a choice.
    let names = scene.rig.texts_in(egui::Rect::from_min_max(scene.rig.take_head(0).min, scene.rig.take_head(5).max));
    assert_eq!(names.iter().filter(|t| t.starts_with("Take ") || *t == "New take").count(), 6, "{names:?}");
    assert_eq!(scene.track().stacked(), [(bar(1.0), bar(9.0))]);
    assert!(scene.piece(1, 2.0).mute && scene.piece(4, 6.0).mute);
}

#[test]
fn v2_lines_are_chosen_by_swipes_a_word_by_a_swipe_between_words_and_a_cut_is_faded_and_moved() {
    let mut scene = v1("scene-v2", 12.0);
    // 1. Each attempt of the first line alone, with the `S` of its lane: hearing a lane
    // changes nothing in the song.
    let before = scene.rig.app.session().project().clone();
    for lane in [0, 1] {
        scene.rig.click(scene.rig.in_take_head(lane, "S"), NONE);
        assert_eq!(scene.rig.app.session().view().audition, Some(scene.track().lanes[lane].id));
        scene.rig.wait(1.0);
    }
    scene.rig.click(scene.rig.in_take_head(1, "S"), NONE);
    assert_eq!(scene.rig.app.session().view().audition, None);
    assert_eq!(scene.rig.app.session().project(), &before);
    // 2. The best attempt for each line.
    for (take, from, to) in [(1, 1.0, 3.0), (2, 3.0, 5.0), (4, 5.0, 7.0), (3, 7.0, 9.0)] {
        scene.swipe(take, from, to);
    }
    assert_eq!(scene.heard(), [(2, 0.5, 1.0), (1, 1.0, 3.0), (2, 3.0, 5.0), (4, 5.0, 7.0), (3, 7.0, 11.0)]);
    // 3. One word of the second line from another attempt.
    scene.swipe(3, 3.5, 4.0);
    assert_eq!(scene.heard()[2..5], [(2, 3.0, 3.5), (3, 3.5, 4.0), (2, 4.0, 5.0)]);
    // 4. A short crossfade on one of those cuts: `⌥`-drag away from it in the row.
    let cut = scene.on_row(3.5);
    scene.rig.wait(1.0);
    scene.rig.drag(cut, cut + vec2(4.0, 0.0), ALT);
    let left = scene.piece(2, 3.25).id;
    let found = scene.track().cuts().into_iter().find(|c| c.left == left).unwrap();
    assert!(near(found.fade, 8.0 / scene.pps()) && near(found.at, bar(3.5)), "{found:?}");
    // And another cut a little earlier.
    let cut = scene.on_row(4.0);
    scene.rig.wait(1.0);
    scene.rig.drag(cut, cut - vec2(5.0, 0.0), CMD);
    assert!(near(scene.piece(2, 4.5).start, bar(4.0) - 5.0 / scene.pps()));
    assert!(near(scene.piece(3, 3.75).end(), bar(4.0) - 5.0 / scene.pps()));
}

#[test]
fn v3_a_word_is_moved_and_another_stretched_on_its_own_piece() {
    let mut scene = v2("scene-v3", 12.0);
    // 1. A word of the first line is early: cut out with `S` at the playhead, and moved a
    // little later in the row.
    scene.rig.wait(1.0);
    scene.rig.click(scene.on_row(2.0), NONE);
    scene.split(2.0);
    scene.split(2.5);
    let (before, word, after) = (scene.piece(1, 1.5), scene.piece(1, 2.25), scene.piece(1, 2.75));
    scene.rig.wait(1.0);
    scene.rig.click(scene.on_row(2.25), NONE);
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(2.25), scene.on_row(2.25) + vec2(4.0, 0.0), CMD);
    let by = 4.0 / scene.pps();
    let moved = scene.piece(1, 2.25);
    assert!(near(moved.start, word.start + by));
    // 3. Its neighbours are as they were: it leaves a gap before it and fades into the next.
    assert_eq!(scene.piece(1, 1.5), before);
    assert_eq!(scene.piece(1, 2.75).len, after.len);
    let cut = scene.track().cuts().into_iter().find(|c| c.left == word.id).unwrap();
    assert!(near(cut.fade, by), "{cut:?}");
    // 2. A word that ends too soon is stretched to end later, with ⌘⌥ on its edge: the
    // piece alone.
    let short = scene.piece(1, 1.5);
    let edge = scene.rig.at(short.end(), 0, 0.6) - vec2(2.0, 0.0);
    scene.rig.wait(1.0);
    scene.rig.drag(edge, edge + vec2(5.0, 0.0), Modifiers { alt: true, ..CMD });
    let long = scene.piece(1, 1.5);
    assert!(long.len > short.len + 0.05 && long.start == short.start, "{} against {}", long.len, short.len);
    assert_eq!(scene.piece(1, 2.25), moved);
}

#[test]
fn v4_a_level_belongs_to_the_piece_and_stays_behind_when_another_attempt_is_chosen() {
    let mut scene = v2("scene-v4", 8.0);
    // 1. The line at bars 5–6 cut into its words, one turned down and one up by its level
    // handle in the row.
    scene.rig.wait(1.0);
    scene.rig.click(scene.on_row(6.0), NONE);
    for b in [5.5, 6.25] {
        scene.split(b);
    }
    for (b, dy) in [(5.875, 60.0), (6.625, -30.0)] {
        let top = scene.rig.at(bar(b), 0, 0.0) + vec2(0.0, 6.0);
        scene.rig.wait(1.0);
        scene.rig.drag(top, top + vec2(0.0, dy), NONE);
    }
    assert!(near(scene.piece(4, 5.75).gain_db, -6.0) && near(scene.piece(4, 6.5).gain_db, 3.0));
    assert!(near(scene.piece(4, 5.25).gain_db, 0.0), "each word is a piece with a level of its own");
    // 2. Another attempt for the word that was turned down: it comes at its own level.
    scene.swipe(5, 5.5, 6.25);
    assert_eq!(scene.at(5.75), 5);
    assert_eq!(scene.piece(5, 5.75).gain_db, 0.0);
    let old = scene.piece(4, 5.75);
    assert!(old.mute && near(old.gain_db, -6.0), "the level stays with the piece it was set on");
    // And back: the word is turned down again.
    scene.choose(4, 5.75);
    assert_eq!(scene.at(5.75), 4);
    assert!(near(scene.piece(4, 5.75).gain_db, -6.0));
}

#[test]
fn v6_a_word_from_an_attempt_that_is_not_heard_is_copied_to_another_place_and_levelled_there() {
    let mut scene = v2("scene-v6", 9.5);
    // 1. In an attempt that is not the chosen one: split before and after a good word.
    assert!(scene.piece(5, 6.0).mute);
    scene.rig.wait(1.0);
    scene.rig.click(scene.on_take(5, 6.0), NONE);
    scene.split(5.5);
    scene.split(6.25);
    let word = scene.piece(5, 5.75);
    assert!(word.mute && near(word.len, 1.5));
    let heard = scene.heard();
    // 2. A copy of it two bars later, where the word is sung again, by an `⌥`-drag along
    // its lane: a copy of a piece that does not play does not play either, and `M` makes
    // it heard.
    let from = scene.on_take(5, 5.75);
    scene.rig.wait(1.0);
    scene.rig.drag(from, from + vec2((bar(2.0) * scene.pps()) as f32, 0.0), ALT);
    assert_eq!(scene.heard(), heard);
    let copy = *scene.rig.selected_items().iter().next().unwrap();
    assert_ne!(copy, word.id);
    scene.rig.key(Key::M, NONE);
    assert_eq!(scene.at(7.75), 5);
    assert_eq!(scene.heard()[4..7], [(3, 7.0, 7.5), (5, 7.5, 8.25), (3, 8.25, 11.0)]);
    // 3. Turned down a little in its lane: the copy alone.
    let top = scene.on_take(5, 7.875) - vec2(0.0, scene.rig.app.layout().sub_h * 0.6 - 5.0);
    scene.rig.wait(1.0);
    scene.rig.drag(top, top + vec2(0.0, 20.0), NONE);
    assert!(near(scene.piece(5, 7.75).gain_db, -2.0), "{}", scene.piece(5, 7.75).gain_db);
    assert_eq!(scene.piece(5, 5.75).gain_db, 0.0);
}

#[test]
fn v5_the_comped_verse_moves_and_copies_as_a_selection_and_flattens_to_one_item() {
    let mut scene = v2("scene-v5", 29.0);
    // 1. The whole comped verse half a bar later: the track, `⌘A`, a drag of one piece.
    let was = scene.sound(0.5, 11.0);
    scene.rig.click(scene.rig.head(0).rect.left_top() + vec2(40.0, 12.0), NONE);
    scene.rig.key(Key::A, CMD);
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(2.0), scene.on_row(2.5), NONE);
    assert_eq!(scene.sound(1.0, 11.5), was);
    // 2. A second verse sixteen bars later, by an `⌥`-drag of the selection, and one choice
    // changed in the copy only.
    let (lanes, count) = (scene.track().lanes.len(), scene.track().items().count());
    scene.rig.wait(1.0);
    scene.rig.drag(scene.on_row(2.0), scene.on_row(18.0), ALT);
    assert_eq!(scene.sound(17.0, 27.5), was);
    assert_eq!((scene.track().lanes.len(), scene.track().items().count()), (lanes, 2 * count), "the attempts came along");
    let first = scene.sound(1.0, 11.5);
    let lane = scene.track().lanes.iter().position(|l| l.items.iter().any(|i| scene.take_of(i) == 2)).unwrap();
    let (a, b) = (scene.rig.on_lane(bar(17.5), lane, 0.6), scene.rig.on_lane(bar(19.5), lane, 0.6));
    scene.rig.wait(1.0);
    scene.rig.swipe(a, b);
    assert_eq!((scene.at(18.0), scene.at(2.0)), (2, 1));
    assert_eq!(scene.sound(1.0, 11.5), first, "the first verse is as it was");
    // 3. The first verse as one plain item, when everything is settled: a rubber band over
    // every lane, and `⇧F`. The file is rendered behind the window.
    let second = scene.sound(17.0, 27.5);
    scene.deselect();
    scene.rig.wait(1.0);
    let rows = scene.track().lanes.len();
    scene.rig.drag(scene.rig.on_lane(bar(12.0), rows, 0.5), scene.rig.at(bar(0.2), 0, 0.3), NONE);
    let verse: std::collections::BTreeSet<ItemId> =
        scene.track().items().filter(|i| i.end() <= bar(12.0)).map(|i| i.id).collect();
    assert_eq!(scene.rig.selected_items(), verse);
    scene.rig.key(Key::F, SHIFT);
    assert!(scene.rig.app.flattening(), "{}", scene.rig.app.message());
    super::flatten::until_flattened(&mut scene.rig);
    let left: Vec<&Item> = scene.track().items().filter(|i| i.end() <= bar(12.0)).collect();
    assert_eq!(left.len(), 1, "one item, and the attempts under it are gone: {}", scene.rig.app.message());
    assert_eq!((left[0].start, left[0].end()), (bar(1.0), bar(11.5)));
    assert_eq!(scene.sound(17.0, 27.5), second, "the second verse still has its attempts");
    assert_eq!(scene.track().lanes.len(), lanes);
    scene.undo();
    assert_eq!(scene.sound(1.0, 11.5), first);
}
