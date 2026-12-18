//! Recording over earlier recordings through the path the window takes
//! (`add_recordings`), checked in the document and in the offline render of the plan:
//! where a new take is recorded only it is heard (SPEC R-5).

use moody_core::{Recorded, Session, add_recordings};
use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use std::sync::Arc;

const RATE: u32 = 48_000;

struct Rig {
    session: Session,
    media: Media,
    track: TrackId,
}

impl Rig {
    fn new() -> Self {
        let mut session = Session::new(Project::new());
        let root = Parent::Root;
        let track = Track::new("Vocal");
        let id = track.id;
        session.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })).unwrap();
        Self { session, media: Media::new(), track: id }
    }

    /// A recording whose file, a constant `level`, begins at `file_start` and is 20 s long,
    /// shown from `from` to `until`.
    fn record(&mut self, level: f32, file_start: f64, from: f64, until: f64) -> ItemId {
        let id = SourceId::new();
        let frames = RATE as u64 * 20;
        self.media.insert(id, Audio::new(RATE, vec![vec![level; frames as usize]]));
        let source = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames };
        let take = Recorded { track: self.track, source, file_start, from, until };
        add_recordings(&mut self.session, vec![take]).unwrap()[0]
    }

    fn track(&self) -> &Track {
        self.session.project().track(self.track).unwrap()
    }

    /// The level heard at each of `secs`.
    fn heard(&self, secs: &[f64]) -> Vec<f32> {
        let project = self.session.project();
        let plan = compile(project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        let out = render(Arc::new(plan), 0.0, 20.0);
        secs.iter().map(|s| out[(s * RATE as f64) as usize * 2]).collect()
    }

    /// Whether one item plays over all of `from..to`, and nothing else plays there.
    fn one_plays(&self, from: f64, to: f64) -> bool {
        let over = |i: &&Item| !i.mute && i.start < to - 1e-9 && i.end() > from + 1e-9;
        let playing: Vec<&Item> = self.track().items().filter(over).collect();
        playing.len() == 1 && playing[0].start <= from + 1e-9 && playing[0].end() >= to - 1e-9
    }
}

fn same(a: &[f32], b: &[f32]) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3), "{a:?} is not {b:?}");
}

#[test]
fn a_second_recording_from_the_same_start_silences_the_first_where_they_overlap() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 2.0, 6.0);
    rig.record(0.2, 2.0, 2.0, 6.0);
    // The second landed on a lane of its own; the first is where it was, muted.
    assert_eq!(rig.track().lanes.len(), 2);
    assert!(rig.track().lanes[0].items.iter().all(|i| i.mute));
    assert!(rig.one_plays(2.0, 6.0));
    same(&rig.heard(&[1.0, 3.0, 5.0, 7.0]), &[0.0, 0.2, 0.2, 0.0]);
}

#[test]
fn a_recording_with_pre_roll_in_its_file_is_heard_alone_from_where_its_item_begins() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 4.0, 8.0);
    // The file begins 2 s before the item, as with the default pre-roll.
    rig.record(0.2, 2.0, 4.0, 8.0);
    assert!(rig.one_plays(4.0, 8.0));
    same(&rig.heard(&[3.0, 5.0, 7.0]), &[0.0, 0.2, 0.2]);
}

#[test]
fn a_punch_over_a_time_range_replaces_only_that_range() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 1.0, 9.0);
    rig.record(0.4, 0.0, 3.0, 5.0);
    assert!(rig.one_plays(3.0, 5.0));
    same(&rig.heard(&[2.0, 4.0, 6.0]), &[0.1, 0.4, 0.1]);
}

#[test]
fn a_third_take_over_two_is_the_only_one_heard() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 1.0, 5.0);
    rig.record(0.2, 0.0, 4.0, 8.0);
    rig.record(0.4, 0.0, 2.0, 7.0);
    assert!(rig.one_plays(2.0, 7.0));
    same(&rig.heard(&[1.5, 3.0, 4.5, 6.0, 7.5]), &[0.1, 0.4, 0.4, 0.4, 0.2]);
}

#[test]
fn a_take_that_overlaps_only_the_end_of_the_earlier_item_leaves_the_rest_of_it_playing() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 1.0, 5.0);
    rig.record(0.2, 0.0, 4.0, 9.0);
    assert!(rig.one_plays(4.0, 9.0));
    same(&rig.heard(&[2.0, 4.5, 6.0, 8.5]), &[0.1, 0.2, 0.2, 0.2]);
}

#[test]
fn latency_compensation_that_shifts_a_take_by_a_few_milliseconds_still_covers_it() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 2.0, 6.0);
    // The file begins 23 ms early, and the item a little off the punch points.
    rig.record(0.2, 1.977, 2.0123, 6.0071);
    assert!(rig.one_plays(2.0123, 6.0071));
    same(&rig.heard(&[1.9, 2.1, 4.0, 5.9, 6.1]), &[0.0, 0.2, 0.2, 0.2, 0.0]);
}

#[test]
fn a_recording_over_two_that_share_a_lane_is_heard_over_both() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 0.0, 4.0);
    rig.record(0.2, 0.0, 6.0, 9.0);
    assert!(rig.track().lanes.len() == 1, "the second was clear of the first");
    rig.record(0.4, 0.0, 3.0, 7.0);
    assert!(rig.one_plays(3.0, 7.0));
    same(&rig.heard(&[2.0, 3.5, 5.0, 6.5, 8.0]), &[0.1, 0.4, 0.4, 0.4, 0.2]);
}
