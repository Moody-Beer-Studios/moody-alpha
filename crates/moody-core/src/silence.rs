//! Removing silence (D-18): an audio item is cut where it is quiet for long enough and the
//! quiet pieces are taken out, so what is left is what was played, each piece with a short
//! fade either side. Read from the file's loudness steps (D-11), so it needs no audio and
//! no setting: quiet is under the item's own loudness by `below` dB, which suits a loud
//! guitar and a soft voice alike. One undo step, for the selected items or for every audio
//! item of the selected tracks.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit, has_tracks};
use crate::args::{Args, Param};
use crate::session::{Placed, Txn};
use moody_analysis::Analysis;
use moody_dsp::loudness::{NONE, lufs};
use moody_model::{Fade, FadeShape, Item, ItemId, Op};
use std::collections::HashMap;

/// Kept before a sound starts, so that its attack is whole; faded in over it.
const BEFORE: f64 = 0.02;
/// Kept after a sound has fallen under the threshold, so that its tail dies away; faded out
/// over it.
const AFTER: f64 = 0.1;
/// Closer than this, two times are the same.
const NEAR: f64 = 1e-6;

const PARAMS: &[Param] = &[
    Param::num("below", "How far under the item's loudness a stretch is silence, dB; the default is 40", Some(40.0)),
    Param::num("shortest", "The shortest silence taken out, seconds; the default is 0.3", Some(0.3)),
];

pub(crate) fn actions() -> Vec<ActionDef> {
    vec![
        edit("item.remove_silence", "Remove silence from items", TIMELINE, PARAMS, has_items, |t, a| {
            let items = t.selected_items();
            remove(t, a, items, By::Leader)
        }),
        edit("track.remove_silence", "Remove silence from tracks", TIMELINE, PARAMS, has_tracks, |t, a| {
            let tracks = t.view.selection.tracks.clone();
            let items = t.items().into_iter().filter(|p| tracks.contains(&p.track)).collect();
            remove(t, a, items, By::Group)
        }),
    ]
}

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("item.remove_silence", "strip silence, truncate silence, dynamic split, gate, clean up, cut out quiet, remove gaps"),
    ("track.remove_silence", "strip silence, truncate silence, dynamic split, gate, clean up track, cut out quiet"),
];

fn has_items(s: &crate::Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// What items that must be cut alike go by: an edit group's mics stay together, cut where
/// any of them is heard.
enum By {
    /// The selected item a counterpart stands beside (the selection's lock).
    Leader,
    /// The edit group of the item's track (the tracks' lock).
    Group,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Item(ItemId),
    Group(usize),
}

fn remove(t: &mut Txn, args: &Args, items: Vec<Placed>, by: By) -> Result<(), Error> {
    let (below, shortest) = (args.num("below"), args.num("shortest"));
    if below.is_nan() || below <= 0.0 {
        return Err(Error::Refused("silence is a number of dB under the item's loudness, above 0".into()));
    }
    if shortest.is_nan() || shortest < 0.01 {
        return Err(Error::Refused("the shortest silence is at least 0.01 s".into()));
    }
    let audio: Vec<Placed> = items.into_iter().filter(|p| p.item.source().is_some()).collect();
    if audio.is_empty() {
        return Err(Error::Refused("only audio items have silence to remove".into()));
    }
    let waiting = audio.iter().filter(|p| p.item.source().is_some_and(|s| !t.analysis.contains_key(&s))).count();
    if waiting > 0 {
        return Err(Error::Refused(format!("{waiting} of the items are still being measured")));
    }
    let groups = crate::groups::active(t.project(), t.view);
    let keys: Vec<Key> = audio
        .iter()
        .map(|p| match by {
            By::Leader => Key::Item(t.leader(p.item.id)),
            By::Group => groups.iter().position(|g| g.tracks.contains(&p.track)).map_or(Key::Item(p.item.id), Key::Group),
        })
        .collect();
    // What each item keeps, joined with what the items cut alike with it keep.
    let mut heard: HashMap<Key, Vec<(f64, f64)>> = HashMap::new();
    for (p, key) in audio.iter().zip(&keys) {
        let analysis = &t.analysis[&p.item.source().expect("audio")];
        heard.entry(*key).or_default().extend(kept(analysis, &p.item, below, shortest));
    }
    let mut changed = false;
    for (p, key) in audio.iter().zip(&keys) {
        let item = &p.item;
        let within: Vec<(f64, f64)> = join(heard[key].clone())
            .into_iter()
            .map(|(a, b)| (a.max(item.start), b.min(item.end())))
            .filter(|(a, b)| b - a > NEAR)
            .collect();
        if within.len() == 1 && within[0].0 <= item.start + NEAR && within[0].1 >= item.end() - NEAR {
            continue;
        }
        changed = true;
        let selected = t.view.selection.items.remove(&item.id);
        if within.is_empty() {
            t.apply(Op::RemoveItem(item.id))?;
            continue;
        }
        let secs = crate::actions::source_secs(t, item);
        for (n, (a, b)) in within.into_iter().enumerate() {
            let mut piece = item.trimmed(secs, a, b);
            if a > item.start + NEAR {
                piece.fade_in = Fade { len: BEFORE, shape: FadeShape::ITEM, bend: 0.0 };
            }
            if b < item.end() - NEAR {
                piece.fade_out = Fade { len: AFTER, shape: FadeShape::ITEM, bend: 0.0 };
            }
            piece.fit_fades();
            if n > 0 {
                piece.id = ItemId::new();
            }
            if selected {
                t.view.selection.items.insert(piece.id);
            }
            match n {
                0 => t.apply(Op::SetItem(piece))?,
                _ => t.apply(Op::InsertItem { lane: p.lane, item: piece })?,
            }
        }
    }
    match changed {
        true => Ok(()),
        false => Err(Error::Refused("there is no silence to remove".into())),
    }
}

/// Where on the timeline `item` is heard, with a little before and after each sound: the
/// stretches between silences of at least `shortest` seconds that lie `below` dB under its
/// loudness. An empty list when it is silent outright.
pub fn kept(analysis: &Analysis, item: &Item, below: f64, shortest: f64) -> Vec<(f64, f64)> {
    let loudness = crate::levels::loudness(analysis, item);
    if loudness <= NONE {
        return Vec::new();
    }
    let floor = loudness - below;
    let levels = &analysis.levels;
    let step = levels.step as f64 / analysis.rate as f64;
    let steps = (item.len / step).ceil() as usize;
    // Whether each step of the item, as it is heard (its gain line too), is quiet.
    let quiet: Vec<bool> = (0..steps)
        .map(|n| {
            let at = item.start + (n as f64 + 0.5) * step;
            let Some(source) = item.source_at(at.min(item.end())) else { return true };
            let index = (source / step).floor();
            let energy = if index < 0.0 { 0.0 } else { levels.energies.get(index as usize).copied().unwrap_or(0.0) as f64 };
            let gain = item.gain_line.gain_at(source) as f64;
            lufs(energy * gain * gain) < floor
        })
        .collect();
    // The loud stretches, closed over silences shorter than `shortest`.
    let mut loud: Vec<(f64, f64)> = Vec::new();
    let mut n = 0;
    while n < steps {
        let run = quiet[n..].iter().take_while(|q| **q == quiet[n]).count();
        let (from, to) = (item.start + n as f64 * step, (item.start + (n + run) as f64 * step).min(item.end()));
        if !quiet[n] {
            match loud.last_mut() {
                Some(last) if from - last.1 < shortest => last.1 = to,
                _ => loud.push((from, to)),
            }
        }
        n += run;
    }
    // A silence too short at an edge of the item stays.
    if let Some(first) = loud.first_mut().filter(|f| f.0 - item.start < shortest) {
        first.0 = item.start;
    }
    if let Some(last) = loud.last_mut().filter(|l| item.end() - l.1 < shortest) {
        last.1 = item.end();
    }
    join(loud.into_iter().map(|(a, b)| ((a - BEFORE).max(item.start), (b + AFTER).min(item.end()))).collect())
}

/// The stretches, in order, with those that touch or overlap made one.
fn join(mut spans: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 + NEAR => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
