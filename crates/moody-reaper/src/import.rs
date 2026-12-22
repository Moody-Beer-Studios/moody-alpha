//! A Reaper project made into a Moody one: tracks and folders, items and their takes and
//! lanes, fades, play rates and stretch markers (as warps), the mix and its sends, the tempo
//! map, markers and regions, MIDI, and click sources (as click regions).
//!
//! What the fields mean is known from projects REAPER wrote itself through its API
//! (`tests/files/reaper`, whose README lists what they showed). What has no place in Moody
//! is not dropped silently: each such thing is a line of the report.
//!
//! Media files are not read here: the caller says what each one is (`Media`), so this crate
//! needs neither the engine nor a decoder.

use crate::fx;
use crate::rpp::{Chunk, Node, Rpp};
use moody_model::{
    BarClick, CLICK_LEVELS, ClickPattern, Clip, Colour, Content, Control, ControlKind, Fade, FadeShape, Freeze, Input, Item,
    Lane, Midi, MidiIn, Note, PPQ, Project, Section, Send, Signature, Source, SourceId, TempoMap, TempoPoint, Track, TrackId,
    warp::{MARKER_GAP, Warp, WarpMarker},
};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// What the caller found a media file to be.
#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    /// Its content hash, as Moody keys its caches.
    pub hash: String,
    /// The file Moody plays in its place, where the caller converted it (the sound of a
    /// video, an MP3): the source points there.
    pub file: Option<PathBuf>,
}

/// The project made, with every source's path absolute, and what did not come across.
#[derive(Clone, Debug)]
pub struct Imported {
    pub project: Project,
    /// One line for each thing left behind or changed, in the order met.
    pub report: Vec<String>,
    /// The tracks frozen on Reaper's renders, whose files the caller puts in place.
    pub renders: Vec<Render>,
}

/// A track frozen in Reaper, frozen in Moody on Reaper's render. Its `freeze` names the
/// file and has no key yet: the caller writes `file` into the project's freeze folder with
/// `at` seconds of silence first (Moody's file starts with the song, Reaper's with the
/// track's first item) and keys it, or unfreezes the track when it cannot.
#[derive(Clone, Debug, PartialEq)]
pub struct Render {
    pub track: TrackId,
    pub file: PathBuf,
    pub at: f64,
}

/// The quietest level a gain is brought to: Reaper's zero volume, which a document cannot
/// hold as minus infinity.
const FLOOR_DB: f64 = -150.0;

/// Makes `rpp`, a project file in `dir`, into a Moody project. `probe` says what each media
/// file is, by its absolute path, or why it cannot be used.
pub fn import(rpp: &Rpp, dir: &Path, probe: &mut dyn FnMut(&Path) -> Result<Media, String>) -> Imported {
    let mut cx = Cx {
        dir: dir.to_path_buf(),
        probe,
        sources: HashMap::new(),
        project: Project::new(),
        report: Vec::new(),
        windows: false,
        bpm: 120.0,
        renders: Vec::new(),
        patterns: Vec::new(),
    };
    let root = &rpp.root;
    let windows = root.args().get(1).is_some_and(|v| v.contains("win"));
    cx.windows = windows;
    cx.bpm = root.get("TEMPO").map_or(120.0, |v| num(&v, 0, 120.0));
    (cx.project.props.tempo, cx.patterns) = tempo(root, &mut cx.report);
    cx.project.props.sections = sections(root, windows);
    if let Some(v) = root.get("MASTER_VOLUME") {
        cx.project.props.master.gain_db = db(num(&v, 0, 1.0));
        if num(&v, 1, 0.0) != 0.0 {
            cx.report.push("The master's pan is left out: Moody's master has none.".into());
        }
    }
    if let Some(chain) = root.chunk("MASTERFXLIST") {
        cx.project.props.master.fx = fx::chain("the master", chain, cx.bpm, &mut cx.report);
    }
    tracks(root, &mut cx);
    let Cx { project, report, renders, .. } = cx;
    Imported { project, report, renders }
}

struct Cx<'a> {
    dir: PathBuf,
    probe: &'a mut dyn FnMut(&Path) -> Result<Media, String>,
    /// By absolute path: one source for each file, however many items play it; `None` for
    /// a file that could not be used.
    sources: HashMap<PathBuf, Option<(SourceId, f64)>>,
    project: Project,
    report: Vec<String>,
    windows: bool,
    /// The tempo at the start, for delays set in notes.
    bpm: f64,
    renders: Vec<Render>,
    /// The metronome pattern each time signature marker sets, by the bar it stands on.
    patterns: Vec<(u32, Option<String>)>,
}

impl Cx<'_> {
    /// A file as an item names it, absolute. Reaper writes `./Audio/…`: the `.` is dropped
    /// so that one file has one path.
    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file).components().filter(|c| *c != Component::CurDir).collect()
    }

    /// The source of `file` as an item names it, with its length in seconds.
    fn source(&mut self, file: &str) -> Option<(SourceId, f64)> {
        let path = self.path(file);
        if let Some(known) = self.sources.get(&path) {
            return *known;
        }
        let made = match (self.probe)(&path) {
            Ok(m) => {
                let source = Source {
                    id: SourceId::new(),
                    path: m.file.as_ref().unwrap_or(&path).to_string_lossy().into_owned(),
                    hash: m.hash,
                    rate: m.rate,
                    channels: m.channels,
                    frames: m.frames,
                };
                let found = (source.id, source.secs());
                self.project.sources.push(source);
                Some(found)
            }
            Err(why) => {
                self.report.push(format!("{file} cannot be used ({why}): its items are left out."));
                None
            }
        };
        self.sources.insert(path, made);
        made
    }
}

fn num(values: &[String], at: usize, or: f64) -> f64 {
    values.get(at).and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn int(values: &[String], at: usize) -> i64 {
    values.get(at).and_then(|v| v.parse::<f64>().ok()).map_or(0, |v| v as i64)
}

fn db(amplitude: f64) -> f64 {
    if amplitude <= 0.0 { FLOOR_DB } else { (20.0 * amplitude.log10()).max(FLOOR_DB) }
}

/// A colour as Reaper writes it, with its flag 0x1000000 that says one is set. Tracks keep
/// red in the low byte; items and markers the system's order, which on macOS has red high.
fn colour(value: i64, red_low: bool) -> Option<Colour> {
    if value & 0x100_0000 == 0 {
        return None;
    }
    let (hi, mid, lo) = (((value >> 16) & 0xff) as u8, ((value >> 8) & 0xff) as u8, (value & 0xff) as u8);
    Some(if red_low { Colour(lo, mid, hi) } else { Colour(hi, mid, lo) })
}

/// The tempo map: `TEMPO` and the points of `<TEMPOENVEX`, `PT seconds bpm shape [signature
/// selected flags 0 "" 0 bits 0 pattern]`, whose shape 0 changes evenly in time into the next
/// point and 1 steps; a signature is packed as `denominator << 16 | numerator`, and stands on
/// a bar. With it comes the metronome pattern each signature sets, by its bar: `ABBB`. The
/// string is what REAPER plays (it writes `bits` from it, and an unknown letter back as `.`),
/// whether or not flag 8 says the pattern was set by hand.
fn tempo(root: &Chunk, report: &mut Vec<String>) -> (TempoMap, Vec<(u32, Option<String>)>) {
    let base = root.get("TEMPO").unwrap_or_default();
    let (bpm, num0, den0) = (num(&base, 0, 120.0), int(&base, 1).max(1) as u32, int(&base, 2).max(1) as u32);
    let mut pts: Vec<(f64, f64, i64, i64, Option<String>)> = root
        .chunk("TEMPOENVEX")
        .map(|env| {
            env.get_all("PT")
                .map(|p| {
                    let pattern = p.get(11).filter(|s| !s.is_empty()).cloned();
                    (num(&p, 0, 0.0), num(&p, 1, bpm), int(&p, 2), int(&p, 3), pattern)
                })
                .collect()
        })
        .unwrap_or_default();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if pts.first().is_none_or(|p| p.0 > 1e-9) {
        pts.insert(0, (0.0, bpm, 1, 0, None));
    }
    let mut points = Vec::new();
    let mut signatures = vec![Signature { bar: 0, beats_per_bar: num0, beat_unit: den0 }];
    let mut patterns = vec![(0, None)];
    let mut beat = 0.0;
    // The bar and beat the signature in force starts on.
    let (mut sig_bar, mut sig_beat) = (0u32, 0.0);
    for (i, (secs, bpm, shape, sig, pattern)) in pts.iter().enumerate() {
        let (secs, bpm, shape, sig) = (*secs, *bpm, *shape, *sig);
        if i > 0 {
            let (prev_secs, prev_bpm, prev_shape, ..) = pts[i - 1];
            let dt = secs - prev_secs;
            beat += if prev_shape == 0 { dt * (prev_bpm + bpm) / 120.0 } else { dt * prev_bpm / 60.0 };
        }
        let ramp = shape == 0 && i + 1 < pts.len();
        // Summed in seconds, a beat comes out a hair off its bar: kept to a millionth of one.
        let beat = (beat * 1e6).round() / 1e6;
        points.push(TempoPoint { beat, bpm: bpm.clamp(20.0, 400.0), ramp, per_second: ramp });
        if sig > 0 {
            let s = *signatures.last().unwrap_or(&signatures[0]);
            let bars = ((beat - sig_beat) / s.bar_beats()).round().max(0.0) as u32;
            let bar = sig_bar + bars;
            let new = Signature { bar, beats_per_bar: (sig & 0xffff) as u32, beat_unit: (sig >> 16).max(1) as u32 };
            signatures.retain(|s| s.bar != bar);
            signatures.push(new);
            patterns.retain(|(b, _)| *b != bar);
            patterns.push((bar, pattern.clone()));
            (sig_bar, sig_beat) = (bar, sig_beat + bars as f64 * s.bar_beats());
        }
    }
    let map = TempoMap::new(points, signatures).unwrap_or_else(|e| {
        report.push(format!("The tempo map could not be kept ({e}): the project is at {bpm} bpm throughout."));
        patterns.truncate(1);
        TempoMap::constant(bpm.clamp(20.0, 400.0), num0, den0).unwrap_or_default()
    });
    (map, patterns)
}

/// A `<SOURCE CLICK` as a click region of `len` seconds from `start`. Its clicks follow the
/// project's tempo map (`AUTO 1`), each beat as the metronome pattern of the time signature
/// marker in force says (the source's own `PATTERNSTR` and `MULT` are not heard: REAPER 7.86
/// plays neither). The region plays the pattern of its first bar, and every bar that plays
/// otherwise has its own. Found against REAPER's renders (`tests/files/reaper/README.md`).
fn click(source: &Chunk, start: f64, len: f64, label: &str, track: &str, cx: &mut Cx) -> Item {
    let what = format!("The click {label} on {track}");
    if source.get("AUTO").is_some_and(|v| int(&v, 0) == 0) {
        let bpm = source.get("BPM").map_or(120.0, |v| num(&v, 0, 120.0));
        let bpi = source.get("BPI").unwrap_or_default();
        cx.report.push(format!(
            "{what} keeps a tempo of its own in Reaper ({bpm} bpm in {}/{}); in Moody it follows the song's.",
            int(&bpi, 0),
            int(&bpi, 1)
        ));
    }
    cx.report.push(format!("{what} sounds as Moody's beep, not as Reaper's own click sound."));
    let tempo = &cx.project.props.tempo;
    let patterns = &cx.patterns;
    let pattern_at = |bar: u32| patterns.iter().rev().find(|(at, _)| *at <= bar).and_then(|(_, p)| p.as_deref());
    let levels = |bar: u32| reaper_click_levels(pattern_at(bar), tempo.signature_at_bar(bar).beats_per_bar);
    let first = tempo.bar_at_secs(start).max(0.0).floor() as u32;
    let last = (tempo.bar_at_secs(start + len).max(0.0).ceil() as u32).max(first + 1);
    if (first..last).any(|bar| pattern_at(bar).is_some_and(|p| p.contains(['C', 'D']))) {
        cx.report.push(format!("{what} plays Reaper's third and fourth click sounds (C and D) as quiet beats."));
    }
    let mut pattern = ClickPattern { accents: levels(first), ..ClickPattern::default() };
    for bar in first..last {
        let want = levels(bar);
        if pattern.bar_levels(bar, tempo.signature_at_bar(bar).beats_per_bar) != (1, want.clone()) {
            pattern.bars.push(BarClick { bar, subdivision: 1, levels: want, ..BarClick::default() });
        }
    }
    Item::click(pattern, start, len)
}

/// The peak of Moody's accent at full level (`moody-engine/src/click.rs`): a click source's
/// accent volume, `VOL accent beat`, is reached by the region's gain.
const CLICK_ACCENT_PEAK: f64 = 0.8;

/// The level of each beat of a bar of `beats` as a Reaper metronome pattern has them: `A`
/// the accent, `B` a beat, `C` and `D` (sounds of their own in Reaper) quieter, `.` a rest;
/// a pattern longer than the bar is cut, a shorter one repeats. With none, the bar's first
/// beat is the accent.
fn reaper_click_levels(pattern: Option<&str>, beats: u32) -> Vec<f64> {
    let default = format!("A{}", "B".repeat(beats.saturating_sub(1) as usize));
    let chars: Vec<char> = pattern.filter(|p| !p.is_empty()).unwrap_or(&default).chars().collect();
    (0..beats as usize)
        .map(|n| match chars[n % chars.len()] {
            'A' => CLICK_LEVELS[0],
            'B' => CLICK_LEVELS[1],
            'C' | 'D' => CLICK_LEVELS[2],
            _ => CLICK_LEVELS[3],
        })
        .collect()
}

/// Markers and regions: `MARKER index seconds name flags colour …`, flag 1 a region, whose
/// end is a second line with the same index.
fn sections(root: &Chunk, windows: bool) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut open: HashMap<i64, usize> = HashMap::new();
    for m in root.get_all("MARKER") {
        let (index, at, region) = (int(&m, 0), num(&m, 1, 0.0), int(&m, 3) & 1 == 1);
        if region && let Some(i) = open.remove(&index) {
            out[i].len = (at - out[i].start).max(0.0);
            continue;
        }
        let mut s = Section::new(m.get(2).cloned().unwrap_or_default(), at, 0.0);
        s.colour = colour(int(&m, 4), windows);
        if region {
            open.insert(index, out.len());
        }
        out.push(s);
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// The tracks, in the file's order, made into a tree by their folder depths (`ISBUS 1 1` opens
/// a folder, `ISBUS 2 -n` closes n), then their sends, which the receiving track holds as
/// `AUXRECV source-index mode volume pan …`.
fn tracks(root: &Chunk, cx: &mut Cx) {
    let chunks: Vec<&Chunk> = root.chunks("TRACK").collect();
    let mut made: Vec<Track> = Vec::new();
    let mut depths = Vec::new();
    let mut depth = 0i64;
    for (n, chunk) in chunks.iter().enumerate() {
        made.push(track(chunk, n, cx));
        depths.push(depth);
        depth = (depth + root_depth_change(chunk)).max(0);
    }
    let ids: Vec<TrackId> = made.iter().map(|t| t.id).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        for recv in chunk.get_all("AUXRECV") {
            let Some(&from) = usize::try_from(int(&recv, 0)).ok().and_then(|s| made.get(s)).map(|t| &t.id) else { continue };
            let mut send = Send::new(ids[i], db(num(&recv, 2, 1.0)));
            let mode = int(&recv, 1);
            send.pre = mode != 0;
            send.mute = int(&recv, 4) != 0;
            let to = made[i].props.name.clone();
            let sender = made.iter().position(|t| t.id == from).unwrap_or(0);
            if mode == 1 {
                cx.report.push(format!(
                    "The send from {} to {to} is taken before its effects in Reaper, before its fader in Moody.",
                    made[sender].props.name
                ));
            }
            if num(&recv, 3, 0.0) != 0.0 {
                cx.report
                    .push(format!("The send from {} to {to} has a pan, which Moody's sends do not.", made[sender].props.name));
            }
            made[sender].props.sends.push(send);
        }
    }
    // A track sent neither to its parent nor anywhere else is silent in Reaper (a frozen
    // folder's tracks are: the folder plays their render). Moody sends every track to its
    // parent, so it is muted instead, which sounds the same.
    for (chunk, t) in chunks.iter().zip(&mut made) {
        if !chunk.get("MAINSEND").is_some_and(|v| int(&v, 0) == 0) {
            continue;
        }
        let name = &t.props.name;
        if t.props.sends.is_empty() && chunk.get("HWOUT").is_none() {
            if !t.props.mute {
                cx.report.push(format!(
                    "{name} goes nowhere in Reaper (no parent send, no sends), so it is silent there: it is muted in Moody."
                ));
            }
            t.props.mute = true;
        } else {
            cx.report.push(format!("{name} is not sent to its parent in Reaper; in Moody it is."));
        }
    }
    cx.project.tracks = nest(made.into_iter().zip(depths).collect());
}

fn root_depth_change(chunk: &Chunk) -> i64 {
    chunk.get("ISBUS").map_or(0, |v| int(&v, 1))
}

/// Tracks with their depths, in order, as a tree.
fn nest(flat: Vec<(Track, i64)>) -> Vec<Track> {
    fn take(flat: &mut std::iter::Peekable<std::vec::IntoIter<(Track, i64)>>, depth: i64) -> Vec<Track> {
        let mut out = Vec::new();
        while let Some((_, d)) = flat.peek() {
            if *d < depth {
                break;
            }
            let Some((mut track, d)) = flat.next() else { break };
            if flat.peek().is_some_and(|(_, next)| *next > d) {
                track.children = take(flat, d + 1);
            }
            out.push(track);
        }
        out
    }
    take(&mut flat.into_iter().peekable(), 0)
}

/// The track at `index` in the file (from 0).
fn track(chunk: &Chunk, index: usize, cx: &mut Cx) -> Track {
    // Reaper shows a track with no name by its number.
    let name = chunk
        .get("NAME")
        .and_then(|v| v.into_iter().next())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("Track {}", index + 1));
    let mut t = Track::new(name.clone());
    let p = &mut t.props;
    p.colour = chunk.get("PEAKCOL").and_then(|v| colour(int(&v, 0), true));
    if let Some(v) = chunk.get("VOLPAN") {
        p.gain_db = db(num(&v, 0, 1.0));
        p.pan = num(&v, 1, 0.0).clamp(-1.0, 1.0);
    }
    if let Some(v) = chunk.get("MUTESOLO") {
        p.mute = int(&v, 0) != 0;
        p.solo = int(&v, 1) != 0;
    }
    p.phase = chunk.get("IPHASE").is_some_and(|v| int(&v, 0) != 0);
    if let Some(v) = chunk.get("REC") {
        let input = int(&v, 1);
        // Mono inputs count from 0; stereo pairs from 1024; MIDI from 4096.
        p.input = match input {
            0..1024 => Some(Input { first: input as u16 + 1, count: 1 }),
            1024..2048 => Some(Input { first: (input - 1024) as u16 + 1, count: 2 }),
            _ => None,
        };
        if input >= 4096 {
            p.midi_in = Some(MidiIn::default());
        }
    }
    if chunk.get("NCHAN").is_some_and(|v| int(&v, 0) > 2) {
        cx.report.push(format!("{name} has more than two channels in Reaper; Moody's track is stereo."));
    }
    let frozen = frozen(chunk);
    if frozen.is_none() && chunk.chunk("FREEZE").is_some() {
        cx.report.push(format!("{name} is frozen in Reaper: its frozen render comes across as what it plays."));
    }
    if chunk.get("HWOUT").is_some() {
        cx.report.push(format!("{name} goes to hardware outputs of its own in Reaper; they are left out."));
    }
    // A frozen track's own items and fx are kept in its `FREEZE`; its render is its item.
    let kept = frozen.as_ref().map_or(chunk, |f| f.kept);
    if let Some(chain) = kept.chunk("FXCHAIN") {
        t.props.fx = fx::chain(&name, chain, cx.bpm, &mut cx.report);
    }
    for env in ["VOLENV2", "PANENV2", "MUTEENV", "VOLENV", "PANENV", "PARMENV"] {
        if chunk.chunk(env).is_some_and(|e| e.get("PT").is_some()) {
            cx.report.push(format!("The automation of {name} ({env}) is left out: envelopes come across in a later step."));
        }
    }
    items(chunk, kept, &mut t, cx);
    if let Some(f) = frozen {
        t.props.freeze = Some(Freeze::new(SourceId::new(), ""));
        cx.renders.push(Render { track: t.id, file: cx.path(&f.file), at: f.at });
    }
    t
}

/// A track frozen in Reaper as Moody freezes one: before its fader (`FREEZE 0`), with its
/// items and fx kept in `FREEZE`, its render as its one item and no fx after the freeze.
/// A folder's freeze keeps its children's sends instead, and plays as an item.
struct Frozen<'a> {
    kept: &'a Chunk,
    file: String,
    /// Where the render's start is on the timeline.
    at: f64,
}

fn frozen(chunk: &Chunk) -> Option<Frozen<'_>> {
    let kept = chunk.chunk("FREEZE").filter(|f| f.args().first().is_some_and(|a| a == "0"))?;
    kept.chunks("ITEM").next()?;
    let after = chunk.chunk("FXCHAIN").is_some_and(|c| c.body.iter().any(|n| matches!(n, Node::Chunk(_))));
    let mut items = chunk.chunks("ITEM");
    let render = items.next().filter(|i| i.get("FREEZE").is_some() && !after)?;
    if items.next().is_some() {
        return None;
    }
    let file = render.chunk("SOURCE")?.get("FILE")?.into_iter().next()?;
    let at = render.number("POSITION")? - render.number("SOFFS").unwrap_or(0.0);
    Some(Frozen { kept, file, at })
}

/// The items of a track onto its lanes. In fixed lanes (Reaper 7) an item's lane is in
/// `YPOS top height`, and `LANESOLO` is a mask of the lanes that play. Otherwise an item's
/// takes go onto lanes of their own, the one chosen playing and the others muted. The items
/// are those of `held`: the track's own, or what its freeze kept.
fn items(chunk: &Chunk, held: &Chunk, t: &mut Track, cx: &mut Cx) {
    let fixed =
        chunk.get("FIXEDLANES").is_some() && held.chunks("ITEM").any(|i| i.get("YPOS").is_some_and(|y| num(&y, 1, 0.0) > 0.0));
    let playing = chunk.get("LANESOLO").map_or(0, |v| int(&v, 0));
    let names: Vec<String> = chunk.get("LANENAME").unwrap_or_default();
    let mut placed: Vec<(usize, Item)> = Vec::new();
    for item in held.chunks("ITEM") {
        let takes = takes(item);
        let chosen = takes.iter().position(|t| t.chosen).unwrap_or(0);
        if fixed {
            let lane = item.get("YPOS").map_or(0, |y| (num(&y, 0, 0.0) / num(&y, 1, 1.0).max(1e-9)).round().max(0.0) as usize);
            if let Some(mut made) = takes.get(chosen).and_then(|tk| make(item, tk, chosen == 0, &t.props.name, cx)) {
                made.mute |= playing != 0 && lane < 63 && playing & (1 << lane) == 0;
                placed.push((lane, made));
            }
            if takes.len() > 1 {
                cx.report
                    .push(format!("An item on {} has takes in a fixed lane: only the chosen one comes across.", t.props.name));
            }
        } else {
            for (k, tk) in takes.iter().enumerate() {
                if let Some(mut made) = make(item, tk, k == 0, &t.props.name, cx) {
                    made.mute |= k != chosen;
                    placed.push((k, made));
                }
            }
        }
    }
    let lanes = placed.iter().map(|(l, _)| l + 1).max().unwrap_or(1);
    let midi = placed.iter().any(|(_, i)| matches!(i.content, Content::Midi(_)));
    t.lanes = (0..lanes)
        .map(|n| {
            let given = names.get(n).filter(|s| !s.is_empty());
            let mut lane = Lane::new(
                given.cloned().unwrap_or_else(|| if fixed { format!("Lane {}", n + 1) } else { format!("Take {}", n + 1) }),
            );
            if n > 0 {
                lane.colour = Some((n % 8) as u8);
            }
            lane
        })
        .collect();
    if lanes == 1 && !fixed {
        t.lanes[0].name = "Lane 1".into();
    }
    for (lane, item) in placed {
        t.lanes[lane].items.push(item);
    }
    for lane in &mut t.lanes {
        lane.items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    }
    if midi && t.props.midi_in.is_none() {
        t.props.midi_in = Some(MidiIn::default());
    }
}

/// One take of an item: its own lines and source chunk, cut from the item's body at its
/// `TAKE` lines. The first take's lines follow the item's own.
struct Take<'a> {
    lines: Vec<&'a crate::rpp::Line>,
    source: Option<&'a Chunk>,
    fx: Option<&'a Chunk>,
    chosen: bool,
}

fn takes(item: &Chunk) -> Vec<Take<'_>> {
    let mut out = vec![Take { lines: Vec::new(), source: None, fx: None, chosen: false }];
    for node in &item.body {
        match node {
            Node::Line(l) if l.key() == "TAKE" => {
                let tokens = l.tokens();
                out.push(Take { lines: Vec::new(), source: None, fx: None, chosen: tokens.iter().any(|t| t == "SEL") })
            }
            Node::Line(l) => out.last_mut().unwrap_or_else(|| unreachable!()).lines.push(l),
            Node::Chunk(c) if c.name() == "SOURCE" => out.last_mut().unwrap_or_else(|| unreachable!()).source = Some(c),
            Node::Chunk(c) if c.name() == "TAKEFX" => out.last_mut().unwrap_or_else(|| unreachable!()).fx = Some(c),
            Node::Chunk(_) => {}
        }
    }
    out
}

impl Take<'_> {
    fn get(&self, key: &str) -> Option<Vec<String>> {
        self.lines.iter().find(|l| l.key() == key).map(|l| l.tokens().split_off(1))
    }
}

/// The item for one of its takes, or none when it has nothing Moody can play.
fn make(item: &Chunk, take: &Take, first: bool, track: &str, cx: &mut Cx) -> Option<Item> {
    let start = item.number("POSITION").unwrap_or(0.0);
    let len = item.number("LENGTH").unwrap_or(0.0).max(moody_model::MIN_ITEM_LEN);
    let source = take.source?;
    let soffs = take.get("SOFFS").map_or(0.0, |v| num(&v, 0, 0.0));
    let name = take.get("NAME").and_then(|v| v.into_iter().next());
    let label = name.clone().unwrap_or_else(|| format!("at {start:.3} s"));
    let speed = Speed::of(take);
    if let Some(chain) = take.fx {
        fx::report_take_fx(&label, track, chain, &mut cx.report);
    }
    // A click's own volume, on top of the item's.
    let mut click_db = 0.0;
    let mut made = match source.args().first().map(String::as_str) {
        Some("CLICK") => {
            click_db = db(source.get("VOL").map_or(1.0, |v| num(&v, 0, 1.0)) / CLICK_ACCENT_PEAK);
            click(source, start, len, &label, track, cx)
        }
        Some("MIDI") => {
            if speed.rate != 1.0 || speed.semitones != 0.0 {
                cx.report
                    .push(format!("The MIDI item {label} on {track} plays at another speed or pitch in Reaper; not in Moody."));
            }
            midi(source, start, len, soffs, &label, track, cx)?
        }
        Some("SECTION") => {
            let inner = source.chunk("SOURCE")?;
            let file = inner.get("FILE")?.into_iter().next()?;
            let (id, secs) = cx.source(&file)?;
            let mode = source.number("MODE").unwrap_or(0.0) as i64;
            if source.number("STARTPOS").unwrap_or(0.0) != 0.0 || mode & 2 == 0 {
                cx.report.push(format!(
                    "The item {label} on {track} plays a section of its file, which comes across as the whole file."
                ));
            }
            let reversed = mode & 2 != 0;
            // A reversed take's offset is counted from the end of its file.
            let offset = if reversed { (secs - soffs - len).max(0.0) } else { soffs };
            let mut made = Item::new(id, start, len, offset);
            made.reversed = reversed;
            if reversed && (speed.rate != 1.0 || speed.semitones != 0.0 || !speed.markers.is_empty()) {
                cx.report.push(format!(
                    "The item {label} on {track} is reversed and plays at another speed or pitch in Reaper; in Moody at its own."
                ));
            } else if !reversed {
                speed.apply(&mut made, soffs, len, &format!("The item {label} on {track}"), &mut cx.report);
            }
            made
        }
        // VIDEO: its sound, where the caller can read it (an MPEG file, `Media::file`).
        Some("WAVE" | "FLAC" | "MP3" | "VORBIS" | "OPUS" | "WAVPACK" | "VIDEO") | None => {
            let file = source.get("FILE")?.into_iter().next()?;
            let (id, _) = cx.source(&file)?;
            let mut made = Item::new(id, start, len, soffs);
            speed.apply(&mut made, soffs, len, &format!("The item {label} on {track}"), &mut cx.report);
            made
        }
        Some(kind) => {
            cx.report.push(format!("The item {label} on {track} plays a {kind} source, which Moody cannot: it is left out."));
            return None;
        }
    };
    made.name = name;
    made.colour = item.get("COLOR").and_then(|v| colour(int(&v, 0), cx.windows));
    made.mute = item.get("MUTE").is_some_and(|v| int(&v, 0) != 0);
    // `VOLPAN item-volume take-pan take-volume …` on the first take; `TAKEVOLPAN pan volume …`
    // on the others.
    let volpan = item.get("VOLPAN").unwrap_or_default();
    let item_vol = num(&volpan, 0, 1.0);
    let (pan, take_vol) = if first {
        (num(&volpan, 1, 0.0), num(&volpan, 2, 1.0))
    } else {
        take.get("TAKEVOLPAN").map_or((0.0, 1.0), |v| (num(&v, 0, 0.0), num(&v, 1, 1.0)))
    };
    made.gain_db = db(item_vol * take_vol) + click_db;
    if pan != 0.0 {
        cx.report.push(format!("The item {label} on {track} has a pan of its own, which Moody's items do not."));
    }
    made.fade_in = fade(item.get("FADEIN"), true, len);
    made.fade_out = fade(item.get("FADEOUT"), false, len);
    // Reaper's snap offset is Moody's anchor (R-10): where a snapped move meets the grid.
    made.anchor = item.number("SNAPOFFS").filter(|at| *at > 0.0 && *at < len);
    Some(made)
}

/// How a take plays its source in time: `PLAYRATE rate preserve-pitch semitones …` and its
/// stretch markers, `SM take-seconds source-seconds + …`. A marker's first number is in the
/// take's time (the item's seconds times the rate), its second the second of the file;
/// before the first marker and after the last the take plays at the rate, as it does with
/// none (from `SOFFS` at the item's start).
struct Speed {
    rate: f64,
    keep_pitch: bool,
    semitones: f64,
    markers: Vec<(f64, f64)>,
}

impl Speed {
    fn of(take: &Take) -> Speed {
        let v = take.get("PLAYRATE").unwrap_or_default();
        let rate = num(&v, 0, 1.0);
        // A rate a few parts in a billion off 1 is Reaper's rounding, not a stretch.
        let rate = if (rate - 1.0).abs() < 1e-7 || rate <= 0.0 { 1.0 } else { rate };
        let numbers: Vec<f64> =
            take.get("SM").unwrap_or_default().iter().filter(|t| *t != "+").filter_map(|t| t.parse().ok()).collect();
        let mut markers: Vec<(f64, f64)> = numbers.as_chunks::<2>().0.iter().map(|&[a, b]| (a, b)).collect();
        markers.sort_by(|a, b| a.0.total_cmp(&b.0));
        Speed { rate, keep_pitch: int(&v, 1) != 0, semitones: num(&v, 2, 0.0), markers }
    }

    /// The second of the file played at `p` seconds of the take's time.
    fn source(&self, soffs: f64, p: f64) -> f64 {
        let m = &self.markers;
        let i = m.partition_point(|&(at, _)| at <= p);
        if i == 0 {
            m.first().map_or(soffs + p, |&(at, src)| src - (at - p))
        } else if i == m.len() {
            let (at, src) = m[i - 1];
            src + (p - at)
        } else {
            let ((a, sa), (b, sb)) = (m[i - 1], m[i]);
            sa + (p - a) * (sb - sa) / (b - a)
        }
    }

    /// Sets `item`'s warp, varispeed and transpose to play as the take does, from the
    /// offset `soffs`, for `len` seconds; what Moody cannot play is reported.
    fn apply(&self, item: &mut Item, soffs: f64, len: f64, what: &str, report: &mut Vec<String>) {
        if self.semitones != 0.0 {
            if self.keep_pitch || self.rate == 1.0 {
                item.transpose = self.semitones;
            } else {
                report
                    .push(format!("{what} is pitched {} semitones on top of its speed in Reaper; not in Moody.", self.semitones));
            }
        }
        if self.rate == 1.0 && self.markers.is_empty() {
            return;
        }
        // In Moody's unwarped frame the item's second `t` is `soffs + t`; in the take's time,
        // `t * rate`. Markers outside the item play nothing; its edges are pinned, since Moody
        // carries the outer pieces' stretch on past the last marker where Reaper plays at the rate.
        let r = self.rate;
        let mut points = vec![WarpMarker { at: soffs, src: self.source(soffs, 0.0) }];
        let mut joined = false;
        for &(p, src) in &self.markers {
            let t = p / r;
            if t <= MARKER_GAP || t >= len - MARKER_GAP {
                continue;
            }
            if t - (points.last().map_or(0.0, |m| m.at) - soffs) < MARKER_GAP {
                joined = true;
                continue;
            }
            points.push(WarpMarker { at: soffs + t, src });
        }
        if joined {
            report
                .push(format!("{what} has stretch markers closer than {} ms: the later of each is left out.", MARKER_GAP * 1e3));
        }
        points.push(WarpMarker { at: soffs + len, src: self.source(soffs, len * r) });
        let warp = Warp(points);
        if !warp.is_valid() {
            report.push(format!(
                "{what} is stretched further than Moody's warp goes (a quarter to four times the speed): it plays unstretched."
            ));
            return;
        }
        item.warp = warp;
        item.varispeed = !self.keep_pitch;
    }
}

/// `FADEIN shape length … curvature`: the shape first, the curvature sixth. Shapes 3 and 4
/// are 0 with a curvature, as Reaper renders them; the bend is the curvature turned to
/// Moody's sense (`FadeShape::ReaperLinear`).
fn fade(values: Option<Vec<String>>, rising: bool, len: f64) -> Fade {
    let Some(v) = values else { return Fade::default() };
    let shape = match int(&v, 0) {
        1 => FadeShape::ReaperFastStart,
        2 => FadeShape::ReaperSlowStart,
        5 => FadeShape::ReaperSCurve,
        6 => FadeShape::ReaperSteep,
        7 => FadeShape::ReaperEqualPower,
        _ => FadeShape::ReaperLinear,
    };
    let c = num(&v, 5, 0.0).clamp(-1.0, 1.0);
    // `0.0 - c` would make a curvature of 0 into -0.
    let bend = if c == 0.0 {
        0.0
    } else if rising {
        -c
    } else {
        c
    };
    Fade { len: num(&v, 1, 0.0).clamp(0.0, len), shape, bend }
}

/// A note sounding, by its channel and pitch: where it started, its velocity, whether muted.
type Held = (i64, u8, bool);

/// A MIDI take: `HASDATA 1 ticks QN`, then events `E delta status data data` (`e` selected,
/// `m` muted), counted in ticks from the take's start in the source, whose offset `SOFFS` is.
fn midi(source: &Chunk, start: f64, len: f64, soffs: f64, label: &str, track: &str, cx: &mut Cx) -> Option<Item> {
    let ppq = source.get("HASDATA").map_or(960, |v| int(&v, 1)).max(1);
    let scale = |t: i64| (t as f64 * PPQ as f64 / ppq as f64).round() as i64;
    let mut tick = 0i64;
    let mut notes = Vec::new();
    let mut controls = Vec::new();
    let mut held: HashMap<(u8, u8), Vec<Held>> = HashMap::new();
    let mut sysex = 0;
    for node in &source.body {
        let line = match node {
            Node::Line(line) => line,
            // `<X delta …>` holds an event that is not a channel message, as base64, and
            // counts its delta like any other: a meta event (`FF`: the name or key of a MIDI
            // file the take was made from, which the take's name already says) or system
            // exclusive (`F0 … F7`), which Moody's MIDI items have no place for.
            Node::Chunk(x) if x.name() == "X" => {
                tick += int(&x.args(), 0);
                let text: String = x.lines().map(|l| l.tokens().concat()).collect();
                sysex += usize::from(moody_model::base64::decode(&text).map_or(true, |b| b.first() != Some(&0xff)));
                continue;
            }
            Node::Chunk(_) => continue,
        };
        let key = line.key();
        if !(key.starts_with('E') || key.starts_with('e')) || key.starts_with("ENV") {
            continue;
        }
        let v = line.tokens();
        tick += int(&v, 1);
        let byte = |i: usize| v.get(i).and_then(|b| u8::from_str_radix(b, 16).ok()).unwrap_or(0);
        let (status, d1, d2) = (byte(2), byte(3), byte(4));
        let (ch, at, mute) = (status & 0x0f, scale(tick), key.contains('m'));
        match status & 0xf0 {
            0x90 if d2 > 0 => held.entry((ch, d1)).or_default().push((at, d2, mute)),
            0x80 | 0x90 => {
                if let Some((on, vel, mute)) = held.get_mut(&(ch, d1)).filter(|h| !h.is_empty()).map(|h| h.remove(0)) {
                    let mut n = Note::new(on, at - on, d1, vel);
                    n.ch = ch;
                    n.mute = mute;
                    n.off_vel = if status & 0xf0 == 0x80 { d2 } else { 64 };
                    notes.push(n);
                }
            }
            // Reaper ends a source with an all-notes-off, which is its length, not an event.
            0xb0 if d1 == 123 && d2 == 0 => {}
            0xb0 => controls.push(Control { at, ch, kind: ControlKind::Cc(d1), value: d2 as u16 }),
            0xc0 => controls.push(Control { at, ch, kind: ControlKind::Program { bank: None }, value: d1 as u16 }),
            0xd0 => controls.push(Control { at, ch, kind: ControlKind::Pressure, value: d1 as u16 }),
            0xe0 => controls.push(Control { at, ch, kind: ControlKind::PitchBend, value: d1 as u16 | (d2 as u16) << 7 }),
            _ => {}
        }
    }
    if sysex > 0 {
        let s = if sysex == 1 { "" } else { "s" };
        cx.report.push(format!(
            "The MIDI item {label} on {track} holds {sysex} system exclusive message{s}, which Moody's MIDI items cannot: left out."
        ));
    }
    let mut made = Item::new_midi(Clip::new(notes, controls), start, len);
    if let Content::Midi(m) = &mut made.content {
        *m = Midi { offset: soffs, clip: Arc::clone(&m.clip) };
    }
    Some(made)
}
