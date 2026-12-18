//! Item features that rest on what is worked out about files (transients D-8, levels
//! D-11) and reversing (D-13): the actions, their undo, and where they put things.

use moody_analysis::Analysis;
use moody_core::{Error, Session, transients};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Noise bursts at `hits` seconds, each of `level`, in a file `secs` long.
fn hits(secs: f64, hits: &[(f64, f32)]) -> Vec<f32> {
    let mut x = vec![0.0f32; (secs * RATE as f64) as usize];
    let mut seed = 0x2545_f491_u32;
    for (at, level) in hits {
        let start = (at * RATE as f64) as usize;
        for (i, s) in x[start..].iter_mut().take(RATE as usize / 4).enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += level * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 2400.0).exp();
        }
    }
    x
}

/// A 997 Hz sine at `level` (peak), `secs` long.
fn sine(secs: f64, level: f32) -> Vec<f32> {
    (0..(secs * RATE as f64) as usize).map(|i| level * (std::f32::consts::TAU * 997.0 * i as f32 / RATE as f32).sin()).collect()
}

struct Song {
    s: Session,
    tracks: Vec<(TrackId, LaneId)>,
}

impl Song {
    fn new(tracks: usize) -> Self {
        let mut s = Session::new(Project::new());
        let root = Parent::Root;
        let made: Vec<Track> = (0..tracks).map(|n| Track::new(format!("T{n}"))).collect();
        let ids = made.iter().map(|t| (t.id, t.lanes[0].id)).collect();
        s.edit("Set up", |t| {
            for (index, track) in made.into_iter().enumerate() {
                t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index }, track })?;
            }
            Ok(())
        })
        .unwrap();
        Self { s, tracks: ids }
    }

    /// A source of `audio` (mono), analysed as the window would.
    fn source(&mut self, audio: Vec<f32>) -> SourceId {
        let id = SourceId::new();
        let frames = audio.len() as u64;
        let source = Source { id, path: format!("audio/{id}.wav"), hash: String::new(), rate: RATE, channels: 1, frames };
        self.s.edit("Add source", |t| t.apply(Op::AddSource(source))).unwrap();
        self.s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio])));
        id
    }

    fn item(&mut self, track: usize, item: Item) -> ItemId {
        let (id, lane) = (item.id, self.tracks[track].1);
        self.s.edit("Add item", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
        id
    }

    fn get(&self, id: ItemId) -> Item {
        self.s.project().item(id).unwrap().item.clone()
    }

    fn select(&mut self, items: &[ItemId]) {
        self.s.view_mut().selection.items = items.iter().copied().collect();
    }

    fn items(&self, track: usize) -> Vec<Item> {
        self.s.project().track(self.tracks[track].0).unwrap().lanes[0].items.clone()
    }
}

#[track_caller]
fn near(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} is not {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 0.001, "{got:?} is not {want:?}");
    }
}

/// A file with hits at 0.5, 1.5, 2.5 (quiet, after nothing), 3.5 s, and an item from 1 s
/// to 4 s on the timeline showing it from 1 s: the hits at 1.5, 2.5, 3.5 are in the item.
fn drums() -> (Song, ItemId) {
    let mut song = Song::new(2);
    let source = song.source(hits(5.0, &[(0.5, 0.8), (1.5, 0.8), (2.5, 0.8), (3.5, 0.8)]));
    let item = song.item(0, Item::new(source, 1.0, 3.0, 1.0));
    (song, item)
}

#[test]
fn an_items_transients_are_its_files_onsets_where_it_plays_them() {
    let (mut song, id) = drums();
    near(&song.s.transients(&song.get(id)).unwrap(), &[1.5, 2.5, 3.5]);
    // Moved, they move with it; slipped, the content moves under it.
    song.select(&[id]);
    song.s.run("item.move_by", json!({ "seconds": 2.0 })).unwrap();
    near(&song.s.transients(&song.get(id)).unwrap(), &[3.5, 4.5, 5.5]);
    song.s.run("item.slip_by", json!({ "seconds": 0.25 })).unwrap();
    near(&song.s.transients(&song.get(id)).unwrap(), &[3.75, 4.75, 5.75]);
    // Reversed, an item has none: a hit played backwards ends in a cut-off, not an attack.
    song.s.run("item.toggle_reverse", Value::Null).unwrap();
    assert_eq!(song.s.transients(&song.get(id)), Some(vec![]));
    // Without its file analysed yet, nothing is known.
    let mut other = Song::new(1);
    let source = SourceId::new();
    let file = Source { id: source, path: "a.wav".into(), hash: String::new(), rate: RATE, channels: 1, frames: 10 };
    other.s.edit("Add", |t| t.apply(Op::AddSource(file))).unwrap();
    let item = other.item(0, Item::new(source, 0.0, 0.0001, 0.0));
    assert_eq!(other.s.transients(&other.get(item)), None);
}

#[test]
fn sensitivity_chooses_among_the_onsets_at_once_and_is_one_undo_step() {
    let mut song = Song::new(1);
    // A loud hit, a faint one in its tail, and a clear one.
    let source = song.source(hits(2.0, &[(0.25, 0.9), (0.45, 0.06), (1.0, 0.5)]));
    let id = song.item(0, Item::new(source, 0.0, 2.0, 0.0));
    let analysis = song.s.analysis(source).unwrap().clone();
    let item = song.get(id);
    near(&transients::of_item(&analysis, &item), &[0.25, 0.45, 1.0]);
    near(&transients::of_item_at(&analysis, &item, 0.3), &[0.25, 1.0]);
    song.select(&[id]);
    song.s.run("item.set_transient_sensitivity", json!({ "percent": 30 })).unwrap();
    assert_eq!(song.get(id).sensitivity, Some(0.3));
    near(&song.s.transients(&song.get(id)).unwrap(), &[0.25, 1.0]);
    assert_eq!(song.s.undo_title(), Some("Set transient sensitivity"));
    song.s.undo();
    assert_eq!(song.get(id).sensitivity, None);
    assert!(matches!(song.s.run("item.set_transient_sensitivity", json!({ "percent": 150 })), Err(Error::Refused(_))));
}

#[test]
fn split_at_transients_cuts_each_selected_item_at_its_hits_as_one_step() {
    let (mut song, id) = drums();
    let before = song.s.project().clone();
    song.select(&[id]);
    song.s.run("item.split_at_transients", Value::Null).unwrap();
    let pieces = song.items(0);
    near(&pieces.iter().map(|i| i.start).collect::<Vec<_>>(), &[1.0, 1.5, 2.5, 3.5]);
    // Each piece carries on in the file where the one before stopped, so it plays as before.
    assert!(pieces.windows(2).all(|w| w[0].runs_into(&w[1])));
    assert_eq!(song.s.view().selection.items.len(), 4, "every piece is selected");
    assert_eq!(song.s.undo_title(), Some("Split items at transients"));
    song.s.undo();
    assert_eq!(song.s.project(), &before);
    // Nothing to split at is said.
    let mut quiet = Song::new(1);
    let source = quiet.source(vec![0.0; RATE as usize]);
    let item = quiet.item(0, Item::new(source, 0.0, 1.0, 0.0));
    quiet.select(&[item]);
    assert!(matches!(quiet.s.run("item.split_at_transients", Value::Null), Err(Error::Refused(_))));
}

#[test]
fn a_split_at_transients_cuts_a_piece_lying_inside_the_item_too_so_the_same_is_heard() {
    let (mut song, id) = drums();
    // Another take from 2 to 3 s, inside the item: heard there in its place.
    let other = song.source(vec![0.0; 5 * RATE as usize]);
    let inner = song.item(0, Item::new(other, 2.0, 1.0, 2.0));
    // What plays, as stretches of one source: pieces that carry on are one stretch.
    let heard = |song: &Song| {
        let mut out: Vec<(i64, i64, Option<SourceId>)> = Vec::new();
        for piece in song.s.project().track(song.tracks[0].0).unwrap().played(None) {
            let ms = |t: f64| (t * 1e3).round() as i64;
            let (a, b, source) = (ms(piece.item.start), ms(piece.item.end()), piece.item.source());
            match out.last_mut().filter(|l| l.1 == a && l.2 == source) {
                Some(last) => last.1 = b,
                None => out.push((a, b, source)),
            }
        }
        out
    };
    let before = heard(&song);
    assert_eq!(before.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), [(1000, 2000), (2000, 3000), (3000, 4000)]);
    song.select(&[id]);
    song.s.run("item.split_at_transients", Value::Null).unwrap();
    assert_eq!(heard(&song), before, "the piece inside goes on playing over the cut at 2.5 s");
    let pieces: Vec<(f64, f64)> =
        song.items(0).iter().filter(|i| i.source() == Some(other)).map(|i| (i.start, i.end())).collect();
    assert_eq!(pieces, [(2.0, 2.5), (2.5, 3.0)], "cut where the item around it was");
    assert!(!song.s.view().selection.items.contains(&inner), "and no more selected than it was");
    assert_eq!(song.s.view().selection.items.len(), 4);
    song.s.undo();
    assert_eq!(heard(&song), before);
}

#[test]
fn a_level_change_of_a_selection_keeps_every_piece_in_the_range_one_piece_has() {
    let (mut song, id) = drums();
    let other = song.source(vec![0.0; 5 * RATE as usize]);
    let loud = song.item(1, Item { gain_db: 20.0, ..Item::new(other, 0.0, 1.0, 0.0) });
    let set = song.item(1, Item { gain_db: 30.0, ..Item::new(other, 2.0, 1.0, 0.0) });
    song.select(&[id, loud, set]);
    song.s.run("item.adjust_gain", json!({ "db": 10.0 })).unwrap();
    let gains = |song: &Song| [id, loud, set].map(|i| song.get(i).gain_db);
    assert_eq!(gains(&song), [10.0, 24.0, 30.0], "up to +24 dB; one set higher by number stays");
    song.s.run("item.adjust_gain", json!({ "db": -100.0 })).unwrap();
    assert_eq!(gains(&song), [-60.0, -60.0, -60.0], "and down to -60 dB");
    song.s.run("item.set_gain", json!({ "db": -80.0 })).unwrap();
    song.s.run("item.adjust_gain", json!({ "db": -1.0 })).unwrap();
    assert_eq!(gains(&song), [-80.0; 3], "one set lower by number is not pulled up by going down");
    song.s.run("item.adjust_gain", json!({ "db": 3.0 })).unwrap();
    assert_eq!(gains(&song), [-77.0; 3]);
}

#[test]
fn tab_steps_the_cursor_through_the_transients() {
    let (mut song, id) = drums();
    // With nothing selected, every item's.
    song.s.run("cursor.next_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 1.5).abs() < 0.001);
    song.s.run("cursor.next_transient", Value::Null).unwrap();
    song.s.run("cursor.next_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 3.5).abs() < 0.001);
    assert!(!song.s.enabled("cursor.next_transient"), "nothing after the last");
    song.s.run("cursor.previous_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 2.5).abs() < 0.001);
    // With another item selected, only its.
    let source = song.source(hits(2.0, &[(0.2, 0.8)]));
    let other = song.item(1, Item::new(source, 0.0, 2.0, 0.0));
    song.select(&[other]);
    song.s.run("cursor.previous_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 0.2).abs() < 0.001);
    let _ = id;
}

#[test]
fn even_out_moves_each_items_gain_towards_the_median_loudness() {
    let mut song = Song::new(3);
    // −20, −26 and −14 LUFS as heard (a 997 Hz sine in both channels reads its level).
    let levels = [0.1f32, 0.05, 0.2];
    let ids: Vec<ItemId> = levels
        .iter()
        .enumerate()
        .map(|(n, level)| {
            let source = song.source(sine(2.0, *level));
            song.item(n, Item::new(source, 0.0, 2.0, 0.0))
        })
        .collect();
    let heard = |song: &Song, id: ItemId| song.s.loudness(&song.get(id)).unwrap() + song.get(id).gain_db;
    assert!((heard(&song, ids[0]) + 20.0).abs() < 0.1, "{}", heard(&song, ids[0]));
    song.select(&ids);
    let before = song.s.project().clone();
    song.s.run("item.even_out_levels", json!({ "strength": 50 })).unwrap();
    let gains: Vec<f64> = ids.iter().map(|id| song.get(*id).gain_db).collect();
    assert!(gains[0].abs() < 0.05 && (gains[1] - 3.01).abs() < 0.05 && (gains[2] + 3.01).abs() < 0.05, "{gains:?}");
    assert_eq!(song.s.undo_title(), Some("Even out item levels"));
    song.s.undo();
    assert_eq!(song.s.project(), &before);
    // At full strength, all as loud as the median; an item's own gain counts.
    song.s.run("item.even_out_levels", Value::Null).unwrap();
    for id in &ids {
        assert!((heard(&song, *id) + 20.0).abs() < 0.05, "{}", heard(&song, *id));
    }
    // One item alone, or silence, has nothing to even out against.
    song.select(&ids[..1]);
    assert!(song.s.run("item.even_out_levels", Value::Null).is_err());
}

#[test]
fn even_out_words_moves_the_gain_line_of_each_word_towards_the_items_median() {
    let mut song = Song::new(1);
    // Four words of one shape, at 0.8, 0.2, 0.8 and 0.4: −1.9, −14, −1.9 and −8 dB of one
    // another, so the median is half way between the 0.4 and the 0.8.
    let source = song.source(hits(5.0, &[(0.5, 0.8), (1.5, 0.2), (2.5, 0.8), (3.5, 0.4)]));
    let id = song.item(0, Item::new(source, 0.0, 5.0, 0.0));
    song.select(&[id]);
    song.s.run("item.even_out_words", Value::Null).unwrap();
    assert_eq!(song.s.undo_title(), Some("Even out words"));
    let at = |song: &Song, s: f64| song.get(id).gain_line.db_at(s);
    let half = 20.0 * (0.8f64 / 0.4).log10() / 2.0;
    let want = [-half, 20.0 * 4f64.log10() - half, -half, half];
    for (n, want) in want.iter().enumerate() {
        let got = at(&song, 0.7 + n as f64);
        assert!((got - want).abs() < 0.5, "word {n}: {got} dB, not {want}");
    }
    // Each glides to its level in the moment before its attack, which it keeps.
    assert!((at(&song, 1.5) - want[1]).abs() < 0.5, "{}", at(&song, 1.5));
    assert!((at(&song, 1.5 - 0.02) - want[0]).abs() < 0.5, "{}", at(&song, 1.48));
    // At half strength, half as far.
    song.s.undo();
    assert!(song.get(id).gain_line.is_empty());
    song.s.run("item.even_out_words", json!({ "strength": 50 })).unwrap();
    assert!((at(&song, 1.7) - want[1] / 2.0).abs() < 0.5, "{}", at(&song, 1.7));
    // Twice is nothing more to do.
    song.s.run("item.even_out_words", Value::Null).ok();
    let again = song.s.run("item.even_out_words", Value::Null);
    assert!(matches!(&again, Err(Error::Refused(why)) if why.contains("as even")), "{again:?}");
}

#[test]
fn even_out_hears_fades_and_waits_for_measuring() {
    let mut song = Song::new(2);
    let loud = song.source(sine(2.0, 0.1));
    let a = song.item(0, Item::new(loud, 0.0, 2.0, 0.0));
    let mut faded = Item::new(loud, 0.0, 2.0, 0.0);
    faded.fade_out = Fade { len: 2.0, shape: FadeShape::Linear, bend: 0.0 };
    let b = song.item(1, faded);
    let quieter = song.s.loudness(&song.get(b)).unwrap();
    assert!(quieter < song.s.loudness(&song.get(a)).unwrap() - 3.0, "{quieter}");
    // A file not measured yet: refused, nothing changed.
    let pending = SourceId::new();
    let file = Source { id: pending, path: "p.wav".into(), hash: String::new(), rate: RATE, channels: 1, frames: 96_000 };
    song.s.edit("Add", |t| t.apply(Op::AddSource(file))).unwrap();
    let c = song.item(1, Item::new(pending, 3.0, 1.0, 0.0));
    song.select(&[a, b, c]);
    let revision = song.s.revision();
    let refused = song.s.run("item.even_out_levels", Value::Null);
    assert!(matches!(&refused, Err(Error::Refused(why)) if why.contains("still being measured")), "{refused:?}");
    assert_eq!(song.s.revision(), revision);
}

#[test]
fn reversing_is_a_flag_twice_is_nothing_and_survives_save() {
    let (mut song, id) = drums();
    let before = song.s.project().clone();
    song.select(&[id]);
    song.s.run("item.toggle_reverse", Value::Null).unwrap();
    assert!(song.get(id).reversed);
    assert_eq!(song.s.undo_title(), Some("Reverse items"));
    let item = song.get(id);
    assert_eq!((item.start, item.len, item.offset()), (1.0, 3.0, Some(1.0)), "it keeps its stretch and place");
    // Written in the document only when set, and read back.
    let text = serde_json::to_string(&item).unwrap();
    assert!(text.contains("\"reversed\":true"));
    assert_eq!(serde_json::from_str::<Item>(&text).unwrap(), item);
    assert!(!serde_json::to_string(&before.item(id).unwrap().item).unwrap().contains("reversed"));
    song.s.run("item.toggle_reverse", Value::Null).unwrap();
    assert_eq!(song.s.project(), &before);
}

#[test]
fn a_reversed_item_splits_and_glues_back_into_itself() {
    let (mut song, id) = drums();
    song.select(&[id]);
    song.s.run("item.toggle_reverse", Value::Null).unwrap();
    let whole = song.get(id);
    song.s.run("item.split_at", json!({ "seconds": 2.0 })).unwrap();
    let halves = song.items(0);
    // The later half plays the start of the stretch: its offset is the item's.
    assert_eq!(halves.len(), 2);
    assert!((halves[0].offset().unwrap() - 3.0).abs() < 1e-9 && (halves[1].offset().unwrap() - 1.0).abs() < 1e-9, "{halves:?}");
    assert!(halves[0].runs_into(&halves[1]));
    song.select(&[halves[0].id, halves[1].id]);
    song.s.run("item.glue", Value::Null).unwrap();
    assert_eq!(song.items(0), vec![whole]);
}

#[test]
fn a_reversed_take_cut_by_a_comp_plays_the_right_part() {
    // The model's cut, as a comp's piece makes it: a reversed item cut to its middle.
    let mut item = Item::new(SourceId::new(), 1.0, 4.0, 2.0);
    item.reversed = true;
    let mut piece = item.clone();
    piece.cut_source(&item, 2.0, 3.0);
    // At 2 s the whole plays source second 2 + (5 − 2) = 5; the piece must too.
    piece.start = 2.0;
    piece.len = 1.0;
    assert!((piece.source_at(2.0).unwrap() - item.source_at(2.0).unwrap()).abs() < 1e-12);
    assert!((piece.source_at(3.0).unwrap() - item.source_at(3.0).unwrap()).abs() < 1e-12);
}

#[test]
fn transients_follow_their_audio_through_range_operations() {
    let (mut song, id) = drums();
    song.s.run("range.set", json!({ "start": 2.0, "end": 2.25 })).unwrap();
    song.s.run("range.delete_time", Value::Null).unwrap();
    let all = |song: &Song| song.items(0).iter().flat_map(|i| song.s.transients(i).unwrap()).collect::<Vec<_>>();
    near(&all(&song), &[1.5, 2.25, 3.25]);
    song.s.run("range.set", json!({ "start": 0.0, "end": 1.0 })).unwrap();
    song.s.run("range.insert_silence", Value::Null).unwrap();
    near(&all(&song), &[2.5, 3.25, 4.25]);
    // Copied and pasted, the copy has its hits where its audio is.
    song.s.run("range.set", json!({ "start": 2.0, "end": 3.0 })).unwrap();
    song.s.run("range.copy", Value::Null).unwrap();
    song.s.view_mut().cursor = 10.0;
    song.s.run("range.paste", Value::Null).unwrap();
    near(&all(&song), &[2.5, 3.25, 4.25, 10.5]);
    assert!(song.s.project().item(id).is_some(), "the piece before the edits keeps the id");
}

#[test]
fn reversing_and_splitting_at_transients_leave_the_automation_where_it_is() {
    let (mut song, id) = drums();
    let track = song.tracks[0].0;
    song.s.view_mut().selection.tracks = [track].into();
    song.s.run("automation.add", json!({ "target": "gain" })).unwrap();
    let lane = song.s.project().track(track).unwrap().automation.lanes[0].id;
    for (t, v) in [(1.0, 0.0), (2.0, -12.0), (3.0, 0.0)] {
        song.s.run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": t, "value": v })).unwrap();
    }
    let before = song.s.project().track(track).unwrap().automation.clone();
    song.select(&[id]);
    song.s.run("item.split_at_transients", Value::Null).unwrap();
    assert_eq!(song.items(0).len(), 4);
    song.s.view_mut().selection.items = song.items(0).iter().map(|i| i.id).collect();
    song.s.run("item.toggle_reverse", Value::Null).unwrap();
    assert!(song.items(0).iter().all(|i| i.reversed));
    assert_eq!(song.s.project().track(track).unwrap().automation, before);
}

#[test]
fn varispeed_is_a_flag_on_the_item_that_one_undo_takes_back() {
    let (mut song, id) = drums();
    let before = song.s.project().clone();
    song.select(&[id]);
    song.s.run("item.toggle_varispeed", Value::Null).unwrap();
    assert!(song.get(id).varispeed);
    assert_eq!(song.s.undo_title(), Some("Varispeed"));
    // Written in the document only when set, and read back.
    let text = serde_json::to_string(&song.get(id)).unwrap();
    assert!(text.contains("\"varispeed\":true"));
    assert_eq!(serde_json::from_str::<Item>(&text).unwrap(), song.get(id));
    assert!(!serde_json::to_string(&before.item(id).unwrap().item).unwrap().contains("varispeed"));
    // It stays when the item is stretched and when its markers go: a property of the item.
    song.s.run("item.set_stretch", json!({ "ratio": 2.0 })).unwrap();
    assert!(song.get(id).varispeed && !song.get(id).warp.is_empty());
    song.s.run("item.clear_warp", Value::Null).unwrap();
    assert!(song.get(id).varispeed && song.get(id).warp.is_empty());
    assert!(song.s.undo() && song.s.undo());
    song.s.run("item.toggle_varispeed", Value::Null).unwrap();
    assert_eq!(song.s.project(), &before);
}

/// A 997 Hz tone at 0.5 from 0.5 to 1.5 s and from 3 to 4 s, and from 1.8 to 2 s, with a
/// hiss 60 dB under it everywhere: a file 5 s long.
fn phrases() -> Vec<f32> {
    let mut x = hits(5.0, &[]);
    let tone = sine(5.0, 0.5);
    let mut seed = 0x9e37_79b9_u32;
    for (i, s) in x.iter_mut().enumerate() {
        let t = i as f64 / RATE as f64;
        if (0.5..1.5).contains(&t) || (1.8..2.0).contains(&t) || (3.0..4.0).contains(&t) {
            *s = tone[i];
        }
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        *s += 0.0005 * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0);
    }
    x
}

#[track_caller]
fn spans(items: &[Item], want: &[(f64, f64)]) {
    let got: Vec<(f64, f64)> = items.iter().map(|i| (i.start, i.end())).collect();
    assert_eq!(got.len(), want.len(), "{got:?} is not {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g.0 - w.0).abs() < 0.012 && (g.1 - w.1).abs() < 0.012, "{got:?} is not {want:?}");
    }
}

#[test]
fn removing_silence_from_an_item_keeps_only_where_it_is_played_as_one_step() {
    let mut song = Song::new(1);
    let source = song.source(phrases());
    let id = song.item(0, Item::new(source, 0.0, 5.0, 0.0));
    let before = song.s.project().clone();
    song.select(&[id]);
    song.s.run("item.remove_silence", Value::Null).unwrap();
    let pieces = song.items(0);
    // A little before each sound and a little after; the gap of 0.3 s from 1.5 s is too
    // short to take out.
    spans(&pieces, &[(0.48, 2.1), (2.98, 4.1)]);
    assert_eq!(pieces[0].id, id, "the first piece is the item");
    for piece in &pieces {
        assert_eq!(piece.source_at(piece.start), Some(piece.start), "each piece plays its part of the file where it was");
        assert!(piece.fade_in.len > 0.0 && piece.fade_out.len > 0.0, "and fades in and out where it was cut");
    }
    assert_eq!(song.s.view().selection.items.len(), 2, "every piece is selected");
    assert_eq!(song.s.undo_title(), Some("Remove silence from items"));
    song.s.undo();
    assert_eq!(song.s.project(), &before);
    // Asked to take out only silences of 0.8 s or more, the 0.5 s at its start stays too.
    song.select(&[id]);
    song.s.run("item.remove_silence", json!({ "shortest": 0.8 })).unwrap();
    spans(&song.items(0), &[(0.0, 2.1), (2.98, 4.1)]);
    // Once it is gone, there is none to remove.
    assert!(matches!(song.s.run("item.remove_silence", json!({ "shortest": 0.8 })), Err(Error::Refused(_))));
}

#[test]
fn removing_silence_from_a_track_cleans_every_audio_item_on_it_and_drops_a_silent_one() {
    let mut song = Song::new(2);
    let source = song.source(phrases());
    let silent = song.source(vec![0.0; 5 * RATE as usize]);
    song.item(0, Item::new(source, 0.0, 2.6, 0.0));
    song.item(0, Item::new(source, 6.0, 2.0, 3.0));
    let gone = song.item(0, Item::new(silent, 10.0, 2.0, 0.0));
    let other = song.item(1, Item::new(source, 0.0, 5.0, 0.0));
    song.s.view_mut().selection.tracks = [song.tracks[0].0].into_iter().collect();
    song.s.run("track.remove_silence", Value::Null).unwrap();
    spans(&song.items(0), &[(0.48, 2.1), (6.0, 7.1)]);
    assert!(song.s.project().item(gone).is_none(), "an item that is silent throughout is taken out");
    assert_eq!(song.items(1).len(), 1, "another track is left as it was");
    assert_eq!(song.get(other).len, 5.0);
    assert_eq!(song.s.undo_title(), Some("Remove silence from tracks"));
}
