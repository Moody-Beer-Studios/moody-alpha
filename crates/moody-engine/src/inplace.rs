//! Rendering items in place (D-12): what a track plays over the selected items, through
//! its polarity and its own fx chain (as a freeze takes it: after the fx, before the fader,
//! pan and sends, with the automation of its fx), with the tail that rings on after them,
//! to a file that comes back as an item that lands where the items were. The rendered item is marked `rendered` and
//! plays after the track's fx, not through them again, so the track sounds as it did and
//! goes on doing so whatever is done to the fx later.
//!
//! The items of a track are rendered in runs: items that overlap or touch are one run, and
//! a run takes in whole whatever the track plays across its edges, so that the take that
//! replaces it holds all that is heard there. The tail rings on, silent items and all, as a
//! render's does, up to `TAIL_CAP`, and ends where it falls below −140 dB. Where the track
//! plays something else before the tail has died away, the run takes that in too and is
//! rendered again (`grow`): a take can only stand in for all of the track at a time.
//!
//! Each run is rendered from its own start with the fx starting afresh, from a project of
//! the track alone at unity (its parent folder, sends and other tracks left out). What was
//! ringing on from before the run keeps ringing from the fx as they play, so the two add
//! up to what was heard for fx that only add (reverbs, delays, EQ); a compressor hearing a
//! tail from before a run hears it alone afterwards.

use crate::freeze;
use crate::media::{Audio, Media};
use crate::render::{Channels, Depth, Format, Instances, Job, Planned, Range, Settings, Source, TAIL_CAP};
use moody_model::{Content, Master, Project, Track, TrackId};
use std::path::PathBuf;

/// Positions closer than this are the same place.
const NEAR: f64 = 1e-9;

/// Below this the tail has died away (−140 dB), as a frozen file's end.
const SILENT: f32 = 1e-7;

/// A stretch of a track's timeline that is rendered as one item: what plays from `from` to
/// `to`, and the tail after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub from: f64,
    pub to: f64,
}

/// Why the items of `track` cannot be rendered in place, if they cannot.
pub fn refusal(project: &Project, track: TrackId) -> Option<String> {
    let Some(t) = project.track(track) else { return Some("the track is gone".into()) };
    let name = &t.props.name;
    if let Some(above) = project.frozen_above(track) {
        Some(freeze::with(name, &above.props.name))
    } else if t.props.freeze.is_some() {
        Some(format!("“{name}” is frozen: unfreeze it to render its items in place"))
    } else if t.is_click() {
        Some(format!("“{name}” is a click track: its clicks are the song's, not rendered in place"))
    } else {
        // A track that plays to a port has no audio of its own.
        t.props.midi_out.as_ref().map(|out| crate::midi_out::no_audio(name, out))
    }
}

/// What the track plays, as stretches of time, in order.
fn heard(track: &Track) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = track.played(None).into_iter().map(|p| (p.item.start, p.item.end())).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The runs of `track` for the stretches `spans` (the selected items' starts and ends):
/// those that overlap or touch are one, each takes in whole what is heard across its
/// edges, and runs that come to overlap are one.
pub fn runs(track: &Track, spans: &[(f64, f64)]) -> Vec<Run> {
    let pieces = heard(track);
    let mut runs: Vec<Run> = spans.iter().map(|&(from, to)| Run { from, to }).collect();
    loop {
        runs.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut merged: Vec<Run> = Vec::new();
        for run in runs.drain(..) {
            match merged.last_mut() {
                Some(last) if run.from <= last.to + NEAR => last.to = last.to.max(run.to),
                _ => merged.push(run),
            }
        }
        let mut grew = false;
        for run in &mut merged {
            for &(start, end) in &pieces {
                if start < run.to - NEAR && end > run.from + NEAR && (start < run.from - NEAR || end > run.to + NEAR) {
                    (run.from, run.to) = (run.from.min(start), run.to.max(end));
                    grew = true;
                }
            }
        }
        runs = merged;
        if !grew {
            return runs;
        }
    }
}

/// How far past the last sound a rendered item reaches, so that the ramp an item's edge
/// gets against clicks (1.5 ms) falls on silence.
const MARGIN: f64 = 0.002;

/// How long the item of the rendered file of `run` is, seconds: up to the last sample
/// above −140 dB and a little more, never shorter than the run, never longer than the file.
pub fn heard_len(audio: &Audio, run: Run) -> f64 {
    let last = audio.channels.iter().map(|c| c.iter().rposition(|x| x.abs() > SILENT).map_or(0, |i| i + 1)).max();
    let secs = last.unwrap_or(0) as f64 / audio.rate as f64;
    (secs + MARGIN).max(run.to - run.from).min(audio.secs())
}

/// The runs again, when the tails (each `lens` long from its run's start) ring on over
/// something else the track plays: that is taken in, and the runs must be rendered again.
/// None when every tail dies away before the track plays anything else.
pub fn grow(track: &Track, runs: &[Run], lens: &[f64]) -> Option<Vec<Run>> {
    let pieces = heard(track);
    let mut spans: Vec<(f64, f64)> = runs.iter().map(|r| (r.from, r.to)).collect();
    let mut grew = false;
    for (run, len) in runs.iter().zip(lens) {
        let end = run.from + len;
        for &(start, stop) in &pieces {
            if start >= run.to - NEAR && start < end - NEAR && stop > run.to + NEAR {
                // The run reaches on over it, gap and all: its tail is heard there.
                spans.push((run.from, stop));
                grew = true;
            }
        }
    }
    grew.then(|| self::runs(track, &spans))
}

/// What a rendered file depends on, as a short text: what a frozen file depends on (the
/// track's lanes, polarity, fx and their automation, the files it plays), and its
/// channel format. Two alike mean a render still fits the track.
pub fn key(project: &Project, track: &Track) -> String {
    format!("{}/{:?}", freeze::key(project, track), track.props.format)
}

/// Whether a run holds only items rendered already, which a render would only copy.
pub fn rendered_already(track: &Track, run: Run) -> bool {
    let pieces = track.played(None);
    let inside: Vec<_> = pieces.iter().filter(|p| p.item.start < run.to - NEAR && p.item.end() > run.from + NEAR).collect();
    !inside.is_empty() && inside.iter().all(|p| p.item.rendered)
}

/// The render of `runs` of `track` at `rate`, each to its path in `paths`: the track alone,
/// at unity, unmuted, without its children, sends or master, as 32-bit float, each run from
/// its start with the fx afresh and a tail of up to `TAIL_CAP`.
pub fn job(project: &Project, track: TrackId, runs: &[Run], paths: &[PathBuf], rate: u32, media: &Media) -> Result<Job, String> {
    if let Some(why) = refusal(project, track) {
        return Err(why);
    }
    let mut alone = project.track(track).ok_or("the track is gone")?.clone();
    // A folder's own items go through its own fx; its children are not rendered with them.
    alone.children.clear();
    let props = &mut alone.props;
    (props.gain_db, props.pan, props.mute, props.solo) = (0.0, 0.0, false, false);
    props.sends.clear();
    (props.output, props.input, props.armed) = (None, None, false);
    // Its fader, pan, mute and sends act after the file, live: only the lanes of its fx
    // and of what its instrument is sent are in it.
    alone.automation.lanes.retain(|l| l.target.in_chain());
    // Clicks are the song's and stay out (a click track is refused as a whole).
    for lane in &mut alone.lanes {
        lane.items.retain(|i| !matches!(i.content, Content::Click(_)));
    }
    let mut solo = project.clone();
    solo.props.master = Master::default();
    // The tracks it shares warped items with in an edit group come along, silent (D-10).
    crate::warp::set_alone(&mut solo, project, track, vec![alone]);
    let settings = Settings {
        format: Format::Wav,
        depth: Depth::Float32,
        rate: Some(rate),
        dither: Some(false),
        tail: Some(TAIL_CAP),
        through_master: false,
        channels: Channels::Stereo,
        // Made beside what plays, which goes on meanwhile.
        plugins: Instances::Own,
        ..Settings::default()
    };
    let files = runs
        .iter()
        .zip(paths)
        .map(|(run, path)| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let base = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Planned::audio(Source::Master, Range::Song, run.from, run.to, name, base, path.clone())
        })
        .collect();
    Ok(Job { project: solo, media: media.clone(), settings, rate, files })
}
