//! Playing free (R-12): the grid fitted to a take played without a click. The take's
//! beats are found from its attacks (`moody_analysis::beats`), and the tempo map is made
//! again so that its first beat starts a bar and its bar lines fall on the beats played.
//! Nothing moves: every item stays where it sounds (a MIDI item's notes are put on the
//! ticks where they sound in the new map), and so do sections and markers. Only the grid
//! changes.
//!
//! It happens by itself once, after the first recording of a project made with the click
//! off, when the take's file has been analysed; otherwise it is asked for from a take.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::session::{Session, Txn};
use crate::transients::sensitivity;
use moody_analysis::{Analysis, Beats, beats, threshold};
use moody_model::{BPM_RANGE, Content, Item, ItemId, Midi, Op, PPQ, Signature, SourceId, TempoMap, TempoPoint, TrackId};
use std::sync::Arc;

/// How far from one steady tempo every beat may lie for the map to have that one tempo.
pub const STEADY: f64 = 0.02;

/// The tempo of the grid against the beat found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Found,
    Half,
    Double,
}

/// How the grid is fitted to a take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    pub scale: Scale,
    /// One tempo whatever the take does; otherwise one when it keeps to one (`STEADY`),
    /// else a point at each bar.
    pub steady: bool,
    /// Which beat starts a bar, counted from the first played.
    pub one: usize,
}

impl Fit {
    pub const FOUND: Fit = Fit { scale: Scale::Found, steady: false, one: 0 };
}

/// What a fit made: the map, and what to say of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    pub tempo: TempoMap,
    /// The tempo, or the slowest and fastest of the bars when it follows them.
    pub bpm: (f64, f64),
    pub signature: Signature,
    /// The bar (counted from 0) that the first beat played starts.
    pub bar: u32,
}

/// The hits `item` plays, seconds on the timeline, with their strengths, at its
/// sensitivity; none for an item played backwards. `analysis` is its source's.
pub fn hits(analysis: &Analysis, item: &Item) -> Vec<(f64, f32)> {
    let (Some(offset), false) = (item.offset(), item.reversed) else { return Vec::new() };
    let rate = analysis.rate as f64;
    let (first, last) = (item.warp.source(offset), item.warp.source(offset + item.len));
    let (from, to) = ((first * rate).ceil().max(0.0) as u64, (last * rate).ceil().max(0.0) as u64);
    analysis
        .onsets_in(from, to, threshold(sensitivity(item)))
        .filter_map(|o| Some((item.time_of_source(o.frame as f64 / rate)?, o.strength)))
        .collect()
}

/// The beats of `found` at `scale`: every other one for half the tempo, one between each
/// two for twice.
fn scaled(found: &[f64], scale: Scale) -> Vec<f64> {
    match scale {
        Scale::Found => found.to_vec(),
        Scale::Half => found.iter().step_by(2).copied().collect(),
        Scale::Double => {
            let mut out: Vec<f64> = found.windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).collect();
            out.extend(found.last());
            out
        }
    }
}

/// The tempo map that puts a bar line on beat `fit.one` of `found` and follows the beats
/// from there, keeping the signature `old` has where they begin.
pub fn map(found: &Beats, old: &TempoMap, fit: Fit) -> Result<Fitted, Error> {
    let all = scaled(&found.times, fit.scale);
    let t =
        all.get(fit.one..).filter(|t| t.len() >= 2).ok_or_else(|| Error::Refused("too few beats to fit the grid to".into()))?;
    let t0 = t[0];
    let kept = old.signature_at_bar(old.bar_at(old.beat_at(t0)).0);
    let n = (kept.bar_beats().round() as usize).max(1);
    let signature = Signature { bar: 0, beats_per_bar: kept.beats_per_bar, beat_unit: kept.beat_unit };
    // The steady tempo through the first beat that fits all of them best.
    let (num, den) = t.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, x)| (a + i as f64 * (x - t0), b + (i * i) as f64));
    let period = num / den;
    let steady = fit.steady || t.iter().enumerate().all(|(i, x)| (x - t0 - i as f64 * period).abs() <= STEADY);
    // The bars of the beats: a tempo each, or the one.
    let mut bars: Vec<f64> = Vec::new();
    if steady {
        bars.push(60.0 / period);
    } else {
        for start in (0..t.len() - 1).step_by(n) {
            let end = (start + n).min(t.len() - 1);
            bars.push(60.0 * (end - start) as f64 / (t[end] - t[start]));
        }
    }
    // The beats before the first: as many as fit at the first bar's tempo, at least one;
    // what is not a whole bar is a shorter bar first.
    let lead_beats = ((t0 * bars[0] / 60.0).round() as usize).max(1);
    let lead_bpm = 60.0 * lead_beats as f64 / t0;
    let pickup = lead_beats % n;
    let mut signatures = Vec::new();
    if pickup > 0 {
        signatures.push(Signature { bar: 0, beats_per_bar: pickup as u32, beat_unit: 4 });
    }
    let bar = (pickup > 0) as u32 + (lead_beats / n) as u32;
    signatures.push(Signature { bar: if pickup > 0 { 1 } else { 0 }, ..signature });
    let mut points = vec![TempoPoint::new(0.0, lead_bpm, false)];
    for (i, bpm) in bars.iter().enumerate() {
        if points.last().is_some_and(|p| (p.bpm - bpm).abs() < 1e-3) {
            continue;
        }
        points.push(TempoPoint::new((lead_beats + i * n) as f64, *bpm, false));
    }
    if points.iter().any(|p| !BPM_RANGE.contains(&p.bpm)) {
        return Err(Error::Refused(match lead_bpm > *BPM_RANGE.end() {
            true => "the take begins too near the start of the song for a beat before it".into(),
            false => "the beat found is outside 20 to 400 bpm".into(),
        }));
    }
    let tempo = TempoMap::new(points, signatures).map_err(|e| Error::Refused(e.to_string()))?;
    let slowest = bars.iter().copied().fold(f64::INFINITY, f64::min);
    let fastest = bars.iter().copied().fold(0.0, f64::max);
    Ok(Fitted { tempo, bpm: (slowest, fastest), signature, bar })
}

/// `midi` of an item at `start`, its notes and events put on the ticks of `new` where
/// they sound in `old`.
fn retick(midi: &Midi, start: f64, old: &TempoMap, new: &TempoMap) -> Midi {
    let origin = start - midi.offset;
    let (was, now) = (old.beat_at(origin), new.beat_at(origin));
    let tick = |at: i64| ((new.beat_at(old.secs_at(was + at as f64 / PPQ as f64)) - now) * PPQ as f64).round() as i64;
    let mut clip = (*midi.clip).clone();
    for note in &mut clip.notes {
        let at = tick(note.at);
        note.len = (tick(note.end()) - at).max(1);
        note.at = at;
    }
    for c in &mut clip.controls {
        c.at = tick(c.at);
    }
    clip.sort();
    Midi { offset: midi.offset, clip: Arc::new(clip) }
}

/// Puts `tempo` in place of the project's map, leaving everything where it sounds.
fn set_map(t: &mut Txn, tempo: TempoMap) -> Result<(), Error> {
    let mut props = t.project().props.clone();
    let old = std::mem::replace(&mut props.tempo, tempo.clone());
    t.apply(Op::SetProject { props })?;
    for p in t.items() {
        let Content::Midi(midi) = &p.item.content else { continue };
        let content = Content::Midi(retick(midi, p.item.start, &old, &tempo));
        if content != p.item.content {
            t.apply(Op::SetItem(Item { content, ..p.item.clone() }))?;
        }
    }
    Ok(())
}

/// What to say of a fit to `name`'s take.
fn said(name: &str, f: &Fitted) -> String {
    let sig = format!("{}/{}", f.signature.beats_per_bar, f.signature.beat_unit);
    let tempo = match f.bpm.1 - f.bpm.0 < 0.5 {
        true => format!("{:.0} bpm in {sig}", f.bpm.0),
        false => format!("{:.0} to {:.0} bpm in {sig}, bar by bar", f.bpm.0, f.bpm.1),
    };
    format!("The grid follows {name}: {tempo}, its first beat starts bar {}", f.bar + 1)
}

/// The beats of take `item` as it plays, from what has been analysed of it.
fn beats_of(t: &Txn, item: &Item) -> Result<Beats, Error> {
    let source = item.source().ok_or_else(|| Error::Refused("only an audio take has a beat to fit the grid to".into()))?;
    let analysis = t.analysis.get(&source).ok_or_else(|| Error::Refused("the take is still being analysed".into()))?;
    if item.reversed {
        return Err(Error::Refused("a take played backwards has no beat to fit the grid to".into()));
    }
    beats(&hits(analysis, item)).ok_or_else(|| Error::Refused("no steady beat in the take: the grid stays as it was".into()))
}

/// Fits the grid to the one selected audio take, as `fit` says, or as `later` works out
/// from the grid as it is: a beat later than now.
fn fit_selected(t: &mut Txn, fit: Fit, later: bool) -> Result<(), Error> {
    let chosen = t.selected_items().into_iter().find(|p| p.item.source().is_some());
    let p = chosen.ok_or_else(|| Error::Refused("select the take to fit the grid to".into()))?;
    let found = beats_of(t, &p.item)?;
    let old = t.project().props.tempo.clone();
    let fit = if later { a_beat_later(&found, &old) } else { fit };
    let fitted = map(&found, &old, fit)?;
    let name = t.project().track(p.track).map_or_else(String::new, |track| track.props.name.clone());
    t.view.note = Some(said(&name, &fitted));
    set_map(t, fitted.tempo)
}

/// The fit that puts the bar line a beat after the beat of the take that has one now,
/// keeping the scale and steadiness the grid has.
fn a_beat_later(found: &Beats, old: &TempoMap) -> Fit {
    let bpm = old.bpm_at(old.beat_at(found.times[0] + found.period / 2.0));
    let ratio = bpm / found.bpm();
    let scale = match ratio {
        r if (r - 0.5).abs() < 0.15 => Scale::Half,
        r if (r - 2.0).abs() < 0.5 => Scale::Double,
        _ => Scale::Found,
    };
    let beats = scaled(&found.times, scale);
    let start = old.beat_at(beats[0]);
    let steady = old.points().iter().filter(|p| p.beat > start + 1e-6).count() <= 1;
    let on_bar = |secs: f64| {
        let (bar, within) = old.bar_at(old.beat_at(secs));
        let len = old.signature_at_bar(bar).bar_beats();
        within < 0.05 || len - within < 0.05
    };
    let n = (old.signature_at_bar(old.bar_at(start).0).bar_beats().round() as usize).max(1);
    let now = beats.iter().position(|b| on_bar(*b)).unwrap_or(n - 1);
    Fit { scale, steady, one: (now + 1) % n }
}

pub(crate) fn actions() -> Vec<ActionDef> {
    // One selected item at least is a take, of audio.
    let has_items = |s: &Session| {
        let take = |id: &ItemId| s.project().item(*id).is_some_and(|p| p.item.source().is_some());
        s.view().selection.items.iter().any(take)
    };
    vec![
        edit("tempo.fit_to_take", "Fit the grid to this take", TIMELINE, &[], has_items, |t, _| {
            fit_selected(t, Fit::FOUND, false)
        }),
        edit("tempo.fit_to_take_half", "Fit the grid to this take at half the tempo", TIMELINE, &[], has_items, |t, _| {
            fit_selected(t, Fit { scale: Scale::Half, ..Fit::FOUND }, false)
        }),
        edit("tempo.fit_to_take_double", "Fit the grid to this take at twice the tempo", TIMELINE, &[], has_items, |t, _| {
            fit_selected(t, Fit { scale: Scale::Double, ..Fit::FOUND }, false)
        }),
        edit("tempo.fit_to_take_steady", "Fit the grid to this take at one steady tempo", TIMELINE, &[], has_items, |t, _| {
            fit_selected(t, Fit { steady: true, ..Fit::FOUND }, false)
        }),
        edit("tempo.fit_to_take_later", "Move the bar lines a beat later in this take", TIMELINE, &[], has_items, |t, _| {
            fit_selected(t, Fit::FOUND, true)
        }),
    ]
}

/// Other words the actions are found by.
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("tempo.fit_to_take", "tempo from take, detect tempo, beat detection, free time, no click, follow the take"),
    ("tempo.fit_to_take_half", "tempo from take, half time"),
    ("tempo.fit_to_take_double", "tempo from take, double time"),
    ("tempo.fit_to_take_steady", "tempo from take, constant tempo"),
    ("tempo.fit_to_take_later", "downbeat, bar line, shift the bar"),
];

/// The takes of a first recording made with the click off, waiting for their files'
/// analysis for the grid to be fitted to one of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Waiting {
    pub takes: Vec<(TrackId, ItemId, SourceId)>,
}

/// Whether a recording into `project` now is played free: the click is off (no click
/// track, or a muted one) and nothing but click regions is on the timeline.
pub(crate) fn plays_free(project: &moody_model::Project) -> bool {
    let tracks = project.tracks_flat();
    let click = tracks.iter().any(|(track, _)| track.is_click() && !track.props.mute);
    let empty = tracks.iter().flat_map(|(track, _)| track.items()).all(|i| matches!(i.content, Content::Click(_)));
    !click && empty
}

impl Session {
    /// Fits the grid to the take of a first free recording with the clearest beat, once
    /// every take's file has been analysed, as one step of its own: undone, the grid is
    /// as it was. Says what it did, or that there was no beat to fit it to.
    pub(crate) fn fit_free(&mut self) {
        let Some(waiting) = self.free.as_ref() else { return };
        if self.previewing() || waiting.takes.iter().any(|(_, _, source)| self.analysis(*source).is_none()) {
            return;
        }
        let Some(waiting) = self.free.take() else { return };
        let result = self.edit("Fit the grid to the take", |t| {
            let mut best: Option<(String, Beats)> = None;
            for (track, item, _) in &waiting.takes {
                let Some(found) = t.project().item(*item).map(|p| p.item.clone()) else { continue };
                let Ok(beats) = beats_of(t, &found) else { continue };
                let name = t.project().track(*track).map_or_else(String::new, |track| track.props.name.clone());
                if best.as_ref().is_none_or(|(_, b)| beats.times.len() > b.times.len()) {
                    best = Some((name, beats));
                }
            }
            let (name, found) =
                best.ok_or_else(|| Error::Refused("no steady beat in the take: the grid stays as it was".into()))?;
            let fitted = map(&found, &t.project().props.tempo, Fit::FOUND)?;
            t.view.note = Some(format!("{} · ⌘Z for the grid as it was", said(&name, &fitted)));
            set_map(t, fitted.tempo)
        });
        if let Err(e) = result {
            self.view_mut().note = Some(e.to_string());
        }
    }
}
