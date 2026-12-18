//! What a track plays of its MIDI (`Track::played_midi`, C-7): a cut between takes, the
//! range a start or an export takes of it, a lane heard alone, and a track that is being
//! recorded over.

use moody_model::*;

fn cc(at: i64, n: u8, value: u16) -> Control {
    Control { at, ch: 0, kind: ControlKind::Cc(n), value }
}

/// A track with two MIDI takes from 0 to 4 s at 120 bpm, each on its lane and cut at 1 s:
/// the first plays to there and the second from there.
fn track() -> Track {
    let mut track = Track::new("Keys");
    track.lanes.clear();
    let a = Clip::new(vec![Note::new(0, 3 * PPQ, 60, 100)], vec![cc(PPQ, 64, 127), cc(PPQ, 7, 90)]);
    let b = Clip::new(vec![Note::new(2 * PPQ, PPQ, 67, 100), Note::new(5 * PPQ, PPQ, 69, 100)], vec![cc(6 * PPQ, 7, 20)]);
    for (name, clip, first) in [("Take 1", a, true), ("Take 2", b, false)] {
        let mut lane = Lane::new(name.to_string());
        let (mut left, mut right) = Item::new_midi(clip, 0.0, 4.0).split_at(1.0);
        (left.mute, right.mute) = (!first, first);
        lane.items = vec![left, right];
        track.lanes.push(lane);
    }
    track
}

fn notes(played: &Played) -> Vec<(f64, f64, u8)> {
    played.notes.iter().map(|n| (n.on, n.off, n.note.pitch)).collect()
}

fn controls(played: &Played) -> Vec<(f64, u8, u16, bool)> {
    let number = |c: &Control| match c.kind {
        ControlKind::Cc(n) => n,
        _ => 255,
    };
    played.controls.iter().map(|c| (c.at, number(&c.control), c.control.value, c.chased)).collect()
}

#[test]
fn each_take_plays_where_it_is_chosen_cut_and_chased_at_the_cut() {
    let track = track();
    let played = track.played_midi(None, &TempoMap::default());
    assert_eq!(notes(&played), [(0.0, 1.0, 60), (1.0, 1.5, 67), (2.5, 3.0, 69)]);
    assert!(played.notes[0].cut && !played.notes[1].cut);
    // The pedal goes back to rest at the cut; the volume is left as the first take had it.
    assert_eq!(controls(&played), [(0.5, 7, 90, false), (0.5, 64, 127, false), (1.0, 64, 0, true), (3.0, 7, 20, false)]);
    let pieces: Vec<_> = played.pieces.iter().map(|p| (p.start, p.end, p.lane)).collect();
    assert_eq!(pieces, [(0.0, 1.0, track.lanes[0].id), (1.0, 4.0, track.lanes[1].id)]);
}

#[test]
fn a_range_of_what_plays_starts_with_the_controllers_as_they_stand_and_ends_its_notes() {
    let played = track().played_midi(None, &TempoMap::default());
    let range = played.range(0.75, 1.25);
    assert_eq!(notes(&range), [(1.0, 1.25, 67)], "a note begun before the range is not heard; one in it ends with it");
    assert!(range.notes[0].cut);
    assert_eq!(controls(&range), [(0.75, 7, 90, true), (0.75, 64, 127, true), (1.0, 64, 0, true)]);
    let (in_secs, events) = range.in_secs();
    assert_eq!((in_secs.len(), events.len()), (1, 3));
}

#[test]
fn a_lane_heard_alone_plays_all_its_pieces_and_a_track_recorded_over_is_silent_there() {
    let track = track();
    let tempo = TempoMap::default();
    let alone = track.played_midi(Some(track.lanes[0].id), &tempo);
    // Both pieces of the take carry on from each other: the held note is heard whole.
    assert_eq!(notes(&alone), [(0.0, 1.5, 60)]);
    assert_eq!(controls(&alone).len(), 2);
    // Recorded over from 0.75 s to 2.75 s: the held note ends there, nothing sounds in
    // between, and the controllers are where the takes have them when it is over.
    let silent = track.played_midi_silent(None, 0.75, Some(2.75), &tempo);
    assert_eq!(notes(&silent), [(0.0, 0.75, 60)]);
    assert_eq!(controls(&silent), [(0.5, 7, 90, false), (0.5, 64, 127, false), (2.75, 64, 0, true), (3.0, 7, 20, false)]);
    let to_the_end = track.played_midi_silent(None, 0.75, None, &tempo);
    assert_eq!((notes(&to_the_end).len(), controls(&to_the_end).len()), (1, 2));
    // A muted piece is not played, and nothing is picked up or chased for it.
    let mut muted = track.clone();
    muted.lanes[1].items[1].mute = true;
    let played = muted.played_midi(None, &tempo);
    assert_eq!((notes(&played), controls(&played).len()), (vec![(0.0, 1.0, 60)], 2));
}

#[test]
fn a_muted_note_is_played_by_no_piece_and_by_no_lane_heard_alone() {
    let mut track = track();
    for item in track.lanes.iter_mut().flat_map(|l| l.items.iter_mut()) {
        let Content::Midi(midi) = &mut item.content else { unreachable!() };
        midi.clip_mut().notes[0].mute = true;
    }
    let tempo = TempoMap::default();
    assert_eq!(notes(&track.played_midi(None, &tempo)), [(2.5, 3.0, 69)], "both takes' muted notes are left out");
    assert!(notes(&track.played_midi(Some(track.lanes[0].id), &tempo)).is_empty(), "and by a lane heard alone");
}

/// One take from 0 to 4 s, cut at each of `cuts`, every piece playing: C held from 0 to
/// 2.5 s, E from 1 to 1.25 s, the pedal down at 0.5 s.
fn cut_take(cuts: &[f64]) -> Track {
    let mut track = Track::new("Keys");
    let clip = Clip::new(vec![Note::new(0, 5 * PPQ, 60, 100), Note::new(2 * PPQ, PPQ / 2, 64, 100)], vec![cc(PPQ, 64, 127)]);
    let mut rest = Item::new_midi(clip, 0.0, 4.0);
    let mut items = Vec::new();
    for at in cuts {
        let (left, right) = rest.split_at(*at);
        items.push(left);
        rest = right;
    }
    items.push(rest);
    track.lanes[0].items = items;
    track
}

#[test]
fn a_note_held_across_a_cut_between_pieces_that_carry_on_is_heard_whole() {
    let tempo = TempoMap::default();
    let whole = [(0.0, 2.5, 60), (1.0, 1.25, 64)];
    let pedal = [(0.5, 64, 127, false)];
    // One cut, on the E's start; two cuts, both under the held C.
    for cuts in [&[1.0][..], &[1.0, 2.0]] {
        let track = cut_take(cuts);
        let played = track.played_midi(None, &tempo);
        assert_eq!((notes(&played), controls(&played)), (whole.to_vec(), pedal.to_vec()), "{cuts:?}");
        assert!(played.notes.iter().all(|n| !n.cut), "nothing is cut");
        assert_eq!(played.pieces.len(), cuts.len() + 1, "the pieces are still told apart");
        assert_eq!(played.notes[0].item, track.lanes[0].items[0].id, "the note is its first piece's");
    }
    // The note ends with the last piece that carries on when that ends before it.
    let mut short = cut_take(&[1.0, 2.0]);
    short.lanes[0].items.pop();
    let played = short.played_midi(None, &tempo);
    assert_eq!(notes(&played), [(0.0, 2.0, 60), (1.0, 1.25, 64)]);
    assert!(played.notes[0].cut);
    // On another lane the later piece still carries on: nothing is picked up, dropped or chased.
    let mut apart = cut_take(&[1.0]);
    let right = apart.lanes[0].items.pop().unwrap();
    let mut lane = Lane::new("Take 2".to_string());
    lane.items = vec![right];
    apart.lanes.push(lane);
    let played = apart.played_midi(None, &tempo);
    assert_eq!((notes(&played), controls(&played)), (whole.to_vec(), pedal.to_vec()));
}

#[test]
fn a_cut_between_pieces_that_differ_or_do_not_carry_on_ends_the_note() {
    let tempo = TempoMap::default();
    // A level of its own on one side: the cut says something.
    let mut louder = cut_take(&[1.0]);
    louder.lanes[0].items[1].gain_db = 3.0;
    assert_eq!(notes(&louder.played_midi(None, &tempo)), [(0.0, 1.0, 60), (1.0, 1.25, 64)]);
    // The same notes half a second on: a repeat, not carried on.
    let mut slipped = cut_take(&[1.0]);
    let Content::Midi(midi) = &mut slipped.lanes[0].items[1].content else { unreachable!() };
    midi.offset += 0.5;
    assert_eq!(notes(&slipped.played_midi(None, &tempo))[0], (0.0, 1.0, 60));
    // A gap between them.
    let mut gap = cut_take(&[1.0]);
    gap.lanes[0].items[1] = gap.lanes[0].items[1].split_at(1.25).1;
    assert_eq!(notes(&gap.played_midi(None, &tempo)), [(0.0, 1.0, 60)]);
    // The middle piece muted: the outer two do not touch.
    let mut muted = cut_take(&[1.0, 2.0]);
    muted.lanes[0].items[1].mute = true;
    assert_eq!(notes(&muted.played_midi(None, &tempo)), [(0.0, 1.0, 60)]);
}

/// Two takes on a lane each that overlap by `over` around 1 s, the second playing from
/// there: F in the first take at `f`, G in the second at `g`, seconds.
fn overlapping(over: f64, f: f64, g: f64) -> Track {
    let mut track = Track::new("Keys");
    track.lanes.clear();
    let tick = |secs: f64| (secs * 2.0 * PPQ as f64).round() as i64;
    let a = Clip::new(vec![Note::new(0, PPQ, 60, 100), Note::new(tick(f), PPQ, 65, 100)], vec![]);
    let b = Clip::new(vec![Note::new(tick(g), PPQ, 67, 100)], vec![]);
    let half = over * 0.5;
    let first = Item::new_midi(a, 0.0, 4.0).split_at(1.0 + half).0;
    let second = Item::new_midi(b, 0.0, 4.0).split_at(1.0 - half).1;
    for (name, item) in [("Take 1", first), ("Take 2", second)] {
        let mut lane = Lane::new(name.to_string());
        lane.items = vec![item];
        track.lanes.push(lane);
    }
    track
}

#[test]
fn two_overlapping_takes_are_cut_in_the_middle_of_the_overlap_which_is_the_pickup_window() {
    let tempo = TempoMap::default();
    let ms = |t: f64| (t * 1000.0).round() as i64;
    let heard = |track: Track| -> Vec<(i64, i64, u8)> {
        track.played_midi(None, &tempo).notes.iter().map(|n| (ms(n.on), ms(n.off), n.note.pitch)).collect()
    };
    // The G, 60 ms early and inside its item, is played from the cut; the F of the
    // outgoing take, in the window, is not started.
    let track = overlapping(0.2, 0.95, 0.94);
    let pieces: Vec<(i64, i64)> = track.played_midi(None, &tempo).pieces.iter().map(|p| (ms(p.start), ms(p.end))).collect();
    assert_eq!(pieces, [(0, 1000), (1000, 4000)], "the cut is in the middle");
    assert_eq!(heard(track), [(0, 500, 60), (1000, 1440, 67)]);
    // Before the overlap the outgoing take's note starts, and ends on the cut; the
    // incoming take's, behind its item's edge, stays hidden.
    assert_eq!(heard(overlapping(0.2, 0.85, 0.88)), [(0, 500, 60), (850, 1000, 65)]);
    // After the cut, still in the overlap: the incoming take's own, where it is.
    assert_eq!(heard(overlapping(0.2, 1.05, 1.05)), [(0, 500, 60), (1050, 1550, 67)]);
    // A short overlap between takes keeps the 20 ms a hard cut has.
    assert_eq!(heard(overlapping(0.01, 0.5, 0.985))[2], (1000, 1485, 67));
    assert_eq!(heard(overlapping(0.01, 0.5, 0.97)).len(), 2, "30 ms early is too early");
    // On one lane the overlap alone is the window: an item's hidden notes stay hidden.
    let mut one = overlapping(0.01, 0.5, 0.985);
    let second = one.lanes.pop().unwrap().items;
    one.lanes[0].items.extend(second);
    assert_eq!(heard(one).len(), 2);
}
