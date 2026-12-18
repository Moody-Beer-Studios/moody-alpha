//! Freezing a track (T-7): its items through its polarity and fx, rendered once to a file
//! that then plays in their place, so its plug-ins can go. The freeze point is before the
//! fader, pan and sends: the mix still works on a frozen track. The file is rendered as a
//! job of its own (`job`), from a project of that track alone at unity, so that it is what
//! the track hands its fader, aligned with the timeline (its fx latency dropped, as a
//! render drops it); played back it needs no compensation, and the rest of the mix is
//! compensated as it would be for a track without latency.
//!
//! A folder freezes with everything inside it (T-7): one file for its own output, the sum
//! of the tracks in it through its polarity and fx, taken where a track's is; and one for
//! every track inside whose sends leave the folder (a tap), which is that track's output
//! before its fader. While it is frozen nothing inside is computed: no items, no fx, no
//! instruments. A tapped track plays its file through its fader and pan into the sends
//! that leave, and nowhere else, so each such send takes its signal where it did (before or
//! after the fader), and its level, its mute and what it feeds stay live (`iced`).
//!
//! Files live in the project's cache (`.moody/freeze/`). A file that is lost, unreadable
//! or no longer fits the track (its `key`) leaves the track playing live: `lost` says
//! which, and `heard` is the project the engine and renders should play then.

use crate::media::{Audio, Media};
use crate::render::{Channels, Depth, Format, Instances, Job, Planned, Range, Settings, Source, TAIL_CAP};
use moody_model::{Content, Freeze, FreezeTap, FxKind, Master, Project, Send, SendId, SourceId, Track, TrackId};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where the file of freeze `id` is, in the project's freeze folder `dir`
/// (`Store::freeze_dir`).
pub fn path(dir: &Path, id: SourceId) -> PathBuf {
    dir.join(format!("{id}.wav"))
}

/// What a frozen file depends on, as a short text: the track's lanes with every item on
/// them, playing or muted (a choice of take changes it; so does an edit to a take that is
/// not heard, which only costs a freeze), polarity,
/// fx (each as it is heard: bypassed by its own switch or the chain's) and the automation of its fx (plug-ins' settings left out: they cannot change while it is frozen, and a plug-in
/// may write the same settings in other bytes), the files its items play by content, and
/// the tempo when it has clicks or notes. Two keys alike mean the file still fits.
///
/// A folder's key is that, and for every track inside it the same with what else its files
/// hold: its place in the tree, format, fader, pan, mute, solo, a freeze of its own, its
/// automation and its sends. Of a send that leaves the folder only where it is taken and
/// where it goes count: its level, its mute and its lane are not in a file.
pub fn key(project: &Project, track: &Track) -> String {
    let mut text = own_key(project, track);
    if !track.children.is_empty() {
        let within = within(track);
        let ids: HashSet<TrackId> = within.iter().map(|(t, _)| t.id).chain([track.id]).collect();
        for (t, depth) in within {
            let leaves = |s: &Send| !ids.contains(&s.to);
            let sends: Vec<_> =
                t.props.sends.iter().map(|s| (s.id, s.to, s.pre, (!leaves(s)).then_some((s.gain_db, s.mute)))).collect();
            let gone: Vec<SendId> = t.props.sends.iter().filter(|s| leaves(s)).map(|s| s.id).collect();
            let lanes: Vec<_> =
                t.automation.lanes.iter().filter(|l| !l.target.in_chain() && !leaving_lane(&l.target, &gone)).collect();
            let auto = (!lanes.is_empty()).then_some((t.automation.mode, lanes));
            let p = &t.props;
            let mix = (depth, t.id, p.format, p.gain_db, p.pan, p.mute, p.solo, p.freeze.as_ref().map(|f| f.id));
            text.push('|');
            text.push_str(&own_key(project, t));
            text.push_str(&serde_json::to_string(&(mix, sends, auto)).unwrap_or_default());
        }
    }
    // FNV-1a: stable across builds and machines, as the key is stored.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// Whether a lane of `target` is the level of one of the sends `gone` out of a folder.
fn leaving_lane(target: &moody_model::AutoTarget, gone: &[SendId]) -> bool {
    matches!(target, moody_model::AutoTarget::Send { send } if gone.contains(send))
}

/// What `track`'s own part of a frozen file depends on, as text: see `key`.
fn own_key(project: &Project, track: &Track) -> String {
    let mut fx = track.props.fx.clone();
    for slot in &mut fx {
        if let FxKind::Plugin { state, .. } = &mut slot.kind {
            *state = None;
        }
        // The chain's bypass is each fx's in the file; a track without it keys as before.
        slot.bypass = track.props.fx_out(slot);
    }
    let files: Vec<&str> =
        track.items().filter_map(|i| i.source()).filter_map(|s| project.source(s)).map(|s| s.hash.as_str()).collect();
    // Clicks and notes sit on the tempo map: a tempo change makes another file.
    let clicks = track.items().any(|i| !matches!(i.content, Content::Audio { .. }));
    let tempo = clicks.then_some(&project.props.tempo);
    // The lanes of its fx and of what its instrument is sent are in the file (X-7, I-4); a
    // track without them keys as before.
    let fx_lanes: Vec<_> = track.automation.lanes.iter().filter(|l| l.target.in_chain()).collect();
    match fx_lanes.is_empty() {
        true => serde_json::to_string(&(&track.lanes, track.props.phase, &fx, files, tempo)),
        false => serde_json::to_string(&(&track.lanes, track.props.phase, &fx, files, tempo, (track.automation.mode, fx_lanes))),
    }
    .unwrap_or_default()
}

/// The tracks inside `folder` at any depth, in tree order, each with how deep it is in it.
pub fn within(folder: &Track) -> Vec<(&Track, usize)> {
    fn walk<'a>(tracks: &'a [Track], depth: usize, out: &mut Vec<(&'a Track, usize)>) {
        for t in tracks {
            out.push((t, depth));
            walk(&t.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(&folder.children, 1, &mut out);
    out
}

/// The sends that leave `folder`: from a track inside it, at any depth, to a track that is
/// neither inside it nor the folder itself. Each with the track that sends.
pub fn leaving(folder: &Track) -> Vec<(&Track, &Send)> {
    let within = within(folder);
    let ids: HashSet<TrackId> = within.iter().map(|(t, _)| t.id).chain([folder.id]).collect();
    within.iter().flat_map(|(t, _)| t.props.sends.iter().filter(|s| !ids.contains(&s.to)).map(|s| (*t, s))).collect()
}

/// A freeze of `track` as it is now, with the names of the files a `job` will write: its
/// own, and on a folder one for each track inside whose sends leave it.
pub fn planned(project: &Project, track: &Track) -> Freeze {
    let mut taps: Vec<FreezeTap> = Vec::new();
    for (from, _) in leaving(track) {
        if taps.iter().all(|t| t.track != from.id) {
            taps.push(FreezeTap { track: from.id, id: SourceId::new() });
        }
    }
    Freeze { id: SourceId::new(), key: key(project, track), taps }
}

/// Why `track` cannot be frozen, if it cannot: a track inside a frozen folder (it is in
/// the folder's files), a track that sends feed (they would be heard twice), an armed one
/// (a recording would land on a frozen track) or one with nothing on it. A folder is
/// frozen with all inside it, so the same holds for every track in it; a send from outside
/// to a track inside is refused too, since what it brings would be in the file and its
/// sender is not the folder's to keep still.
pub fn refusal(project: &Project, track: TrackId) -> Option<String> {
    let Some(t) = project.track(track) else { return Some("the track is gone".into()) };
    let name = &t.props.name;
    if let Some(above) = project.frozen_above(track) {
        return Some(with(name, &above.props.name));
    }
    let within = within(t);
    let ids: HashSet<TrackId> = within.iter().map(|(t, _)| t.id).chain([track]).collect();
    let all = project.all_tracks();
    let senders = all.iter().filter(|o| !ids.contains(&o.id) || within.is_empty());
    let fed = senders.flat_map(|o| o.props.sends.iter().map(move |s| (o, s))).find(|(_, s)| ids.contains(&s.to));
    let every = || std::iter::once(t).chain(within.iter().map(|(t, _)| *t));
    let other = |o: &Track| if o.id != track { format!(" to freeze “{name}”") } else { " to freeze it".into() };
    if let Some((from, send)) = fed {
        if send.to == track {
            return Some(format!("“{name}” is fed by sends, which would be heard twice: it cannot be frozen"));
        }
        let (from, to) = (&from.props.name, project.track(send.to).map_or("", |t| t.props.name.as_str()));
        Some(format!("“{name}” has a track fed from outside it (“{from}” sends to “{to}”): it cannot be frozen"))
    } else if let Some((o, out)) = every().find_map(|o| Some((o, o.props.midi_out.as_ref()?))) {
        Some(crate::midi_out::no_audio(&o.props.name, out))
    } else if let Some(o) = every().find(|o| o.props.armed) {
        Some(format!("“{}” is armed: disarm it{}", o.props.name, other(o)))
    } else if every().all(|o| o.items().next().is_none()) {
        Some(format!("“{name}” has nothing to freeze"))
    } else {
        None
    }
}

/// As `job_of`, into the one file of freeze `id`: a track, or a folder no send leaves.
pub fn job(project: &Project, track: TrackId, id: SourceId, dir: &Path, rate: u32, media: &Media) -> Result<Job, String> {
    job_of(project, track, &Freeze::new(id, ""), dir, rate, media)
}

/// What an edit to a track inside frozen `folder` is told.
pub fn with(name: &str, folder: &str) -> String {
    format!("“{name}” is frozen with “{folder}”: unfreeze it there")
}

/// The render that freezes `track` into the files of `freeze` (`planned`), at `rate`: the
/// track alone, at unity, unmuted, through no master, over its items and the tail of its
/// fx, as 32-bit float so that it plays back as it was heard. A folder comes with all
/// inside it, as it is mixed there; a track inside whose sends leave it sends to a track
/// of the job's own instead, before its fader, and that track's output is its tap's file.
pub fn job_of(project: &Project, track: TrackId, freeze: &Freeze, dir: &Path, rate: u32, media: &Media) -> Result<Job, String> {
    if let Some(why) = refusal(project, track) {
        return Err(why);
    }
    let mut alone = project.track(track).ok_or("the track is gone")?.clone();
    if let Some((from, _)) = leaving(&alone).into_iter().find(|(from, _)| freeze.taps.iter().all(|t| t.track != from.id)) {
        return Err(format!("“{}” sends out of “{}”, and has no file to play there", from.props.name, alone.props.name));
    }
    let folder = !alone.children.is_empty();
    let ids: HashSet<TrackId> = within(&alone).iter().map(|(t, _)| t.id).chain([track]).collect();
    let props = &mut alone.props;
    (props.gain_db, props.pan, props.mute, props.solo) = (0.0, 0.0, false, false);
    props.sends.clear();
    (props.output, props.freeze, props.input) = (None, None, None);
    // Its fader, pan, mute and sends play after the file, live: only the lanes of its fx
    // and of what its instrument is sent are in it.
    alone.automation.lanes.retain(|l| l.target.in_chain());
    // What leaves the folder is not in its own file; a tapped track's output goes to its
    // catcher before its fader, as loud as it is.
    let catchers: Vec<(Track, SourceId)> = freeze.taps.iter().map(|t| (Track::new("tap"), t.id)).collect();
    let caught: HashMap<TrackId, TrackId> = freeze.taps.iter().zip(&catchers).map(|(t, (c, _))| (t.track, c.id)).collect();
    fn reroute(tracks: &mut [Track], ids: &HashSet<TrackId>, caught: &HashMap<TrackId, TrackId>) {
        for t in tracks {
            t.props.sends.retain(|s| ids.contains(&s.to));
            if let Some(to) = caught.get(&t.id) {
                t.props.sends.push(Send { pre: true, ..Send::new(*to, 0.0) });
            }
            t.props.input = None;
            reroute(&mut t.children, ids, caught);
        }
    }
    reroute(&mut alone.children, &ids, &caught);
    let mut solo = project.clone();
    solo.props.master = Master::default();
    // The tracks it shares warped items with in an edit group come along, silent (D-10).
    crate::warp::set_alone(&mut solo, project, track, vec![alone]);
    if folder {
        // Those of the tracks inside too, with the groups made by hand they are in.
        for id in ids.iter().filter(|id| **id != track) {
            for guide in crate::warp::guides(project, *id) {
                if !ids.contains(&guide.id) && solo.tracks.iter().all(|t| t.id != guide.id) {
                    solo.tracks.push(guide);
                }
            }
        }
        solo.props.groups = project.props.groups.clone();
    }
    solo.tracks.extend(catchers.iter().map(|(c, _)| c.clone()));
    let to = solo.end();
    let settings = Settings {
        format: Format::Wav,
        depth: Depth::Float32,
        rate: Some(rate),
        dither: Some(false),
        // Plug-ins often say they ring for less than they do (an EQ says not at all): the
        // file runs as long as a render's tail may, and `trim` cuts the silence off.
        tail: Some(TAIL_CAP),
        through_master: false,
        channels: Channels::Stereo,
        // Made beside what plays, which goes on meanwhile.
        plugins: Instances::Own,
        ..Settings::default()
    };
    let file = |source: Source, id: SourceId| {
        let file = path(dir, id);
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let base = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Planned::audio(source, Range::Song, 0.0, to, name, base, file)
    };
    // With taps every file is a stem of one pass: the folder's, and each catcher's.
    let files = match catchers.is_empty() {
        true => vec![file(Source::Master, freeze.id)],
        false => std::iter::once(file(Source::Track(track), freeze.id))
            .chain(catchers.iter().map(|(c, id)| file(Source::Track(c.id), *id)))
            .collect(),
    };
    Ok(Job { project: solo, media: media.clone(), settings, rate, files })
}

/// Below this a frozen file's end is silence, and is cut off when it is read (−140 dB).
const SILENT: f32 = 1e-7;

/// Cuts the silence off the end of a frozen file as it is read, so that a track that
/// rings for a second does not hold ten in memory.
pub fn trim(audio: &mut Audio) {
    let heard = audio.channels.iter().map(|c| c.iter().rposition(|x| x.abs() > SILENT).map_or(0, |i| i + 1)).max();
    let end = heard.unwrap_or(0);
    for channel in &mut audio.channels {
        channel.truncate(end);
    }
}

/// The tracks of `project` that play live though frozen, with why: their file is not in
/// `media` (lost, unreadable, still loading is not counted here) or no longer fits them.
pub fn stale(project: &Project) -> Vec<(TrackId, String)> {
    let tracks = project.all_tracks();
    let frozen = tracks.iter().filter_map(|t| Some((t, t.props.freeze.as_ref()?)));
    frozen.filter(|(t, f)| key(project, t) != f.key).map(|(t, _)| (t.id, "it has changed since it was frozen".into())).collect()
}

/// `project` as it is played when the tracks of `live` play live though frozen.
pub fn heard<'a>(project: &'a Project, live: &[TrackId]) -> Cow<'a, Project> {
    if live.is_empty() {
        return Cow::Borrowed(project);
    }
    let mut project = project.clone();
    thaw(&mut project.tracks, live);
    Cow::Owned(project)
}

fn thaw(tracks: &mut [Track], live: &[TrackId]) {
    for track in tracks {
        if live.contains(&track.id) {
            track.props.freeze = None;
        }
        thaw(&mut track.children, live);
    }
}

/// Reads the files of every frozen track of `project` (in freeze folder `dir`) into `media`, for a
/// render without a window. Returns the tracks that play live instead, with why.
pub fn load(project: &Project, dir: &Path, media: &mut Media) -> Vec<(TrackId, String)> {
    let mut live = stale(project);
    for track in project.all_tracks() {
        let Some(freeze) = &track.props.freeze else { continue };
        if live.iter().any(|(t, _)| *t == track.id) {
            continue;
        }
        let mut read = Vec::new();
        let lost = freeze.files().filter(|id| media.get(*id).is_none()).find_map(|id| match Audio::load_wav(&path(dir, id)) {
            Ok(mut audio) => {
                trim(&mut audio);
                read.push((id, audio));
                None
            }
            Err(e) => Some(e),
        });
        // A folder with one file lost plays live whole: none of its files is taken.
        match lost {
            Some(e) => live.push((track.id, format!("its frozen audio cannot be read: {e}"))),
            None => read.into_iter().for_each(|(id, audio)| media.insert(id, audio)),
        }
    }
    live
}

/// `project` as a plan plays it when a folder in it is frozen, and the tracks inside such
/// folders: each plays nothing of its own (no items, no fx, no instrument, no input) and
/// goes nowhere. One with a tap plays its file, as a frozen track plays its own, through
/// its fader and pan into its sends that leave the folder. No send reaches a track inside.
/// None when no folder is frozen.
pub(crate) fn iced(project: &Project) -> Option<(Project, HashSet<TrackId>)> {
    fn any(tracks: &[Track]) -> bool {
        tracks.iter().any(|t| (t.props.freeze.is_some() && !t.children.is_empty()) || any(&t.children))
    }
    if !any(&project.tracks) {
        return None;
    }
    /// `taps` and `ids` are those of the frozen folder the tracks are in, if they are in one.
    fn walk(tracks: &mut [Track], above: Option<(&[FreezeTap], &HashSet<TrackId>)>, iced: &mut HashSet<TrackId>) {
        for t in tracks {
            if let Some((taps, ids)) = above {
                iced.insert(t.id);
                let p = &mut t.props;
                let tap = taps.iter().find(|x| x.track == t.id).map(|x| x.id);
                match tap {
                    Some(_) => p.sends.retain(|s| !ids.contains(&s.to)),
                    None => p.sends.clear(),
                }
                // Without a tap it is frozen to a file there is none of: it plays nothing.
                p.freeze = Some(Freeze::new(tap.unwrap_or(SourceId::fixed(0)), ""));
                (p.midi_out, p.midi_in, p.input, p.armed, p.monitor) = (None, None, None, false, false);
                walk(&mut t.children, above, iced);
            } else if let Some(freeze) = t.props.freeze.clone() {
                let ids: HashSet<TrackId> = within(t).iter().map(|(t, _)| t.id).chain([t.id]).collect();
                walk(&mut t.children, Some((&freeze.taps, &ids)), iced);
            } else {
                walk(&mut t.children, None, iced);
            }
        }
    }
    fn cut(tracks: &mut [Track], iced: &HashSet<TrackId>) {
        for t in tracks {
            t.props.sends.retain(|s| !iced.contains(&s.to));
            cut(&mut t.children, iced);
        }
    }
    let (mut project, mut iced) = (project.clone(), HashSet::new());
    walk(&mut project.tracks, None, &mut iced);
    cut(&mut project.tracks, &iced);
    Some((project, iced))
}
