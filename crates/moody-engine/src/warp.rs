//! Warped items (D-10): the plan of grains an item plays its source through, made when the
//! plan is compiled and kept between compiles.
//!
//! Counterparts in an edit group (the same place and length on the group's other tracks,
//! the same map) share one plan, made from the sum of all their sources by the first of
//! them by id: the grains are where the kit as a whole lines up, and every mic reads its
//! own file at exactly those places, so the mics stay in phase however the audio is
//! stretched (D-9: "phase-locked within an edit group").

use crate::media::{Audio, Media};
use crate::tune::TuneCache;
use moody_analysis::{DEFAULT_SENSITIVITY, detect, threshold};
use moody_dsp::stretch::{Grains, Input, Stretcher, Wsola};
use moody_dsp::vocoder::{Made, Vocoder};
use moody_model::{Item, ItemId, LaneId, Piece, Project, SourceId, StretchMode, TrackId, Warp};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Mutex, mpsc};

/// The stretcher every warped item is played with: one setting for playback and renders,
/// so a render, a freeze and render in place hear what playback does.
pub(crate) const STRETCHER: Wsola = Wsola::GENERAL;
/// The most that stretches made ahead and played no more are kept for, bytes: an undo or a
/// switch back is then heard at once.
const KEPT: usize = 256 << 20;
/// Where the span's two ends stand in a key's `numbers`.
const SPAN: usize = 2;
/// How far past what a tuned member's span reads its shifted sound is made for the plan,
/// seconds: past the attacks around the span, where its chain of grains is held, unless the
/// nearest is further than this.
const GUIDE_MARGIN: f64 = 1.5;

/// How a warped item is played: the grains, planned in the frame of the item that made
/// them, where this item's `x` is `x + ahead` (a counterpart's offset may differ). Read at
/// `x * rate + shift` of its own file all the same.
///
/// A transposed item's grains are planned for the item stretched by its `ratio` (the
/// frame times `ratio`, pitch kept) and read `ratio` times as fast: its length is kept and
/// its pitch goes up by the ratio. Only a stretch of the source a grain long is read at
/// the other speed, so the seams are WSOLA's own.
///
/// Stretched as a voice or as chords it has no grains: its sound is made ahead, in the lead's
/// stretched frame, and read there at the ratio's speed.
#[derive(Clone)]
pub(crate) struct PlanWarp {
    pub sound: Stretched,
    /// Which channels of a sound made for a whole group are this item's.
    pub channels: Range<usize>,
    pub ahead: f64,
    pub ratio: f64,
}

/// What a stretch is played from.
#[derive(Clone)]
pub(crate) enum Stretched {
    Grains(Arc<Grains>),
    Made(Arc<Made>),
}

impl Stretched {
    fn bytes(&self) -> usize {
        match self {
            Self::Grains(_) => 0,
            Self::Made(m) => m.channels.iter().map(|c| c.len() * size_of::<f32>()).sum(),
        }
    }

    /// Whether a plan of the engine or an item still holds it, besides the cache.
    fn in_use(&self) -> bool {
        match self {
            Self::Grains(g) => Arc::strong_count(g) > 1,
            Self::Made(m) => Arc::strong_count(m) > 1,
        }
    }
}

impl PlanWarp {
    #[inline]
    pub fn grains(&self) -> Option<&Grains> {
        match &self.sound {
            Stretched::Grains(g) => Some(g),
            Stretched::Made(_) => None,
        }
    }

    #[inline]
    pub fn made(&self) -> Option<&Made> {
        match &self.sound {
            Stretched::Made(m) => Some(m),
            Stretched::Grains(_) => None,
        }
    }

    /// The frame of a sound made ahead that frame `p` of this item's unwarped frame hears.
    #[inline]
    pub fn made_frame(&self, p: f64, src_rate: f64) -> f64 {
        p * self.ratio + (self.ahead * src_rate).round()
    }

    /// The plan's position for frame `p` (source frames) of this item's unwarped frame.
    #[inline]
    pub fn x(&self, p: f64, src_rate: f64) -> f64 {
        (p / src_rate + self.ahead) * self.ratio
    }

    /// The frame of its file the grain `shift` frames ahead reads at frame `p`: as the
    /// lead reads at `x * rate + shift` of its file, which is this item's `ahead` later.
    #[inline]
    pub fn frame(&self, p: f64, shift: f64, src_rate: f64) -> f64 {
        if self.ratio == 1.0 { p + shift } else { p * self.ratio + self.ahead * (self.ratio - 1.0) * src_rate + shift }
    }
}

/// The sum the attacks of a plan are found in: each source's frame 0 stands at the frame
/// given. The sources as they were recorded, also of a tuned item: its attacks are where they
/// were, and need not be looked for again when its tuning changes.
type Heard = Vec<(Arc<Audio>, i64)>;
/// Which sounds a `Heard` is.
type HeardKey = Vec<(SourceId, usize, i64)>;

/// Frames of a chunk that attacks are looked for in at a time, from where the sum begins, and
/// how much around it is heard to find them. A chunk's attacks depend on the sound alone, not
/// on what was asked for, so the halves of a split item are held at the same ones; and only
/// the chunks an item plays are looked through. Whole steps of the finder's, so that two
/// chunks see the hits near their border alike.
const CHUNK: i64 = 1 << 19;
const CHUNK_MARGIN: i64 = 1 << 15;

/// The attacks found so far, by the sound and the chunk: a marker dragged about asks for the
/// same ones every frame. In frames of the sum. Shared with the planner's thread.
#[derive(Clone, Default)]
struct Attacks(Arc<Mutex<HashMap<HeardKey, Chunks>>>);

/// The attacks of each chunk looked through, by its number.
type Chunks = HashMap<i64, Arc<Vec<i64>>>;

impl Attacks {
    /// The attacks of `heard`, at `rate`, between `from` and `to`, seconds, in order: those the
    /// Editor shows as transients until an item is given a sensitivity of its own.
    fn between(&self, key: &HeardKey, heard: &Heard, rate: u32, from: f64, to: f64) -> Vec<f64> {
        let rate_hz = rate as f64;
        let (start, end) = ends(heard);
        let from_frame = ((from * rate_hz).floor() as i64).max(start);
        let to_frame = ((to * rate_hz).ceil() as i64).min(end);
        if from_frame > to_frame {
            return Vec::new();
        }
        let mut out: Vec<i64> = Vec::new();
        for n in (from_frame - start) / CHUNK..=(to_frame - start) / CHUNK {
            let known = self.0.lock().unwrap().get(key).and_then(|chunks| chunks.get(&n)).cloned();
            let found = known.unwrap_or_else(|| {
                let found = Arc::new(attacks_of_chunk(heard, rate, n));
                let mut all = self.0.lock().unwrap();
                if all.len() > 256 {
                    all.clear();
                }
                all.entry(key.clone()).or_default().insert(n, found.clone());
                found
            });
            out.extend(found.iter());
        }
        out.retain(|u| (from_frame..=to_frame).contains(u));
        out.into_iter().map(|u| u as f64 / rate_hz).collect()
    }
}

/// The frames of the sum where `heard` begins and ends.
fn ends(heard: &Heard) -> (i64, i64) {
    let start = heard.iter().map(|(_, at)| *at).min().unwrap_or(0);
    (start, heard.iter().map(|(a, at)| at + a.frames() as i64).max().unwrap_or(0))
}

/// The attacks in chunk `n` of the sum of `heard`, frames of the sum.
fn attacks_of_chunk(heard: &Heard, rate: u32, n: i64) -> Vec<i64> {
    let (start, end) = ends(heard);
    let first = start + n * CHUNK;
    // Where the sound itself begins and ends, the finder knows what an edge is.
    let from = (first - CHUNK_MARGIN).max(start);
    let to = (first + CHUNK + CHUNK_MARGIN).min(end);
    if to <= from {
        return Vec::new();
    }
    let mut sum = vec![0.0f32; (to - from) as usize];
    for (audio, at) in heard {
        let (a, b) = ((*at).max(from), (at + audio.frames() as i64).min(to));
        if a >= b {
            continue;
        }
        for channel in &audio.channels {
            let part = &channel[(a - at) as usize..(b - at) as usize];
            sum[(a - from) as usize..(b - from) as usize].iter_mut().zip(part).for_each(|(s, v)| *s += v);
        }
    }
    let clear = threshold(DEFAULT_SENSITIVITY);
    (detect(rate, &[sum]).into_iter())
        .filter(|o| o.strength >= clear)
        .map(|o| from + o.frame as i64)
        .filter(|u| (first..first + CHUNK).contains(u))
        .collect()
}

/// What a plan of grains depends on.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    mode: StretchMode,
    guide: Vec<(SourceId, usize, i64)>,
    numbers: Vec<u64>,
}

/// Plans kept between compiles: a plan takes a while to make and depends only on the
/// sources, the map and the stretch of it played.
#[derive(Default)]
pub(crate) struct GrainCache {
    plans: HashMap<Key, Stretched>,
    /// The keys of the sounds made ahead, the oldest first.
    made: VecDeque<Key>,
    attacks: Attacks,
    /// Where plans not made yet are made, when not on the compiling thread.
    planner: Option<Planner>,
    /// The plan each item last played, which it plays on while its new one is made.
    played: HashMap<ItemId, PlanWarp>,
}

/// An item's stretch is being planned, and it has no plan to play meanwhile.
pub(crate) struct Planning;

/// A plan to make, for the item that leads it.
struct Job {
    key: Key,
    lead: ItemId,
    make: Box<dyn FnOnce() -> Stretched + Send>,
}

/// Makes plans on a thread of its own, so that a compile never waits for one: a song's
/// five-minute warped take took over a second, and the window stood still that long.
struct Planner {
    jobs: mpsc::Sender<Job>,
    /// Each plan asked for, once made, or none when a later one for its item came first.
    done: mpsc::Receiver<(Key, Option<Stretched>)>,
    asked: HashSet<Key>,
}

impl Planner {
    fn new() -> Self {
        let (jobs, todo) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("moody-stretch".into())
            .spawn(move || {
                while let Ok(first) = todo.recv() {
                    // Of the plans waiting, only the last asked for each item is still
                    // wanted: a map dragged about asks for one each frame.
                    let mut jobs = vec![first];
                    jobs.extend(todo.try_iter());
                    let mut wanted: Vec<Job> = Vec::new();
                    for job in jobs {
                        if let Some(old) = wanted.iter_mut().find(|w| w.lead == job.lead) {
                            let old = std::mem::replace(old, job);
                            if finished.send((old.key, None)).is_err() {
                                return;
                            }
                        } else {
                            wanted.push(job);
                        }
                    }
                    for job in wanted {
                        if finished.send((job.key, Some((job.make)()))).is_err() {
                            return;
                        }
                    }
                }
            })
            .expect("a thread for planning stretches");
        Self { jobs, done, asked: HashSet::new() }
    }
}

impl GrainCache {
    /// From now on, a plan not made yet is made on a thread of its own, and an item plays
    /// the plan it had (or nothing) until it is in: see `take_planned`.
    pub fn plan_in_background(&mut self) {
        self.planner.get_or_insert_with(Planner::new);
    }

    /// Whether a plan is being made.
    pub fn planning(&self) -> bool {
        self.planner.as_ref().is_some_and(|p| !p.asked.is_empty())
    }

    /// Keeps the plans made since the last call; whether there were any, when the plan of
    /// the engine should be compiled again to play them.
    pub fn take_planned(&mut self) -> bool {
        let Some(planner) = &mut self.planner else { return false };
        let done: Vec<_> = planner.done.try_iter().collect();
        let mut any = false;
        for (key, sound) in done {
            if let Some(planner) = &mut self.planner {
                planner.asked.remove(&key);
            }
            if let Some(sound) = sound {
                self.keep(key, sound);
                any = true;
            }
        }
        any
    }

    fn keep(&mut self, key: Key, sound: Stretched) {
        if self.plans.len() > 512 {
            self.plans.clear();
            self.made.clear();
        }
        if matches!(sound, Stretched::Made(_)) {
            self.made.push_back(key.clone());
        }
        self.plans.insert(key, sound);
        self.let_go();
    }

    /// A sound made ahead for `key` but for a longer span, which it is a part of: what a
    /// split or a trim inwards leaves of an item plays on without being made again.
    fn covering(&self, key: &Key) -> Option<&Stretched> {
        const NEAR: f64 = 1e-6;
        let span = |k: &Key| (f64::from_bits(k.numbers[SPAN]), f64::from_bits(k.numbers[SPAN + 1]));
        let rest = |k: &Key| (k.numbers[..SPAN].to_vec(), k.numbers[SPAN + 2..].to_vec());
        let (from, to) = span(key);
        let covers = |k: &&Key| {
            let (a, b) = span(k);
            k.mode == key.mode && k.guide == key.guide && a <= from + NEAR && b >= to - NEAR && rest(k) == rest(key)
        };
        self.made.iter().rev().find(covers).and_then(|k| self.plans.get(k))
    }

    /// Lets go of the sounds made ahead that items deleted from `project`, or stretched no
    /// more, played last.
    pub fn let_go_of_gone(&mut self, project: &Project) {
        if self.made.is_empty() {
            return;
        }
        let stretched = |i: &&Item| !i.warp.is_empty() || i.transpose != 0.0;
        let items: HashSet<ItemId> = project
            .all_tracks()
            .into_iter()
            .flat_map(|t| t.items().filter(stretched).map(|i| i.id).collect::<Vec<_>>())
            .collect();
        self.played.retain(|id, _| items.contains(id));
        self.let_go();
    }

    /// Drops the oldest sounds made ahead that nothing plays, down to `KEPT`: a marker
    /// dragged about makes one at every place it rests. The last is not played yet.
    fn let_go(&mut self) {
        let idle = |plans: &HashMap<Key, Stretched>, k: &Key| plans.get(k).filter(|s| !s.in_use()).map(Stretched::bytes);
        let before = self.made.len().saturating_sub(1);
        let mut kept: usize = self.made.iter().take(before).filter_map(|k| idle(&self.plans, k)).sum();
        let mut i = 0;
        while kept > KEPT && i + 1 < self.made.len() {
            match idle(&self.plans, &self.made[i]) {
                Some(bytes) => {
                    kept -= bytes;
                    if let Some(key) = self.made.remove(i) {
                        self.plans.remove(&key);
                    }
                }
                None => i += 1,
            }
        }
    }
}

/// The pieces each track of an edit group plays, for finding counterparts.
pub(crate) struct Partners {
    group: HashMap<TrackId, usize>,
    pieces: HashMap<TrackId, Vec<Piece>>,
}

impl Partners {
    pub fn new(project: &Project, audition: Option<LaneId>) -> Self {
        let mut group = HashMap::new();
        let mut pieces = HashMap::new();
        let tracks = project.tracks_flat();
        for (n, g) in project.edit_groups().iter().enumerate() {
            for id in &g.tracks {
                let Some((track, _)) = tracks.iter().find(|(t, _)| t.id == *id) else { continue };
                // Only tracks that play something warped need their pieces.
                if track.lanes.iter().any(|l| l.items.iter().any(|i| !i.warp.is_empty())) {
                    group.insert(*id, n);
                    pieces.insert(*id, track.played(audition));
                }
            }
        }
        Self { group, pieces }
    }

    /// The items that play with `item` (on `track`) as one: itself and its counterparts
    /// with the same map, each with how much later its frame is than `item`'s.
    fn of(&self, track: TrackId, item: &Item) -> Vec<(Item, f64)> {
        const NEAR: f64 = 1e-6;
        let mut out = vec![(item.clone(), 0.0)];
        // A transposed item reads its grains at another speed than its mics would: it is
        // planned alone.
        if item.transpose != 0.0 {
            return out;
        }
        let Some(g) = self.group.get(&track) else { return out };
        let offset = item.offset().unwrap_or(0.0);
        for (other, pieces) in &self.pieces {
            if *other == track || self.group.get(other) != Some(g) {
                continue;
            }
            for p in pieces {
                let i = &p.item;
                let Some(o) = i.offset() else { continue };
                let d = o - offset;
                let same = (i.start - item.start).abs() < NEAR
                    && (i.len - item.len).abs() < NEAR
                    && i.reversed == item.reversed
                    && !i.varispeed
                    && i.transpose == 0.0
                    && i.stretch_mode == item.stretch_mode
                    && !i.mute
                    && same_map(&item.warp.shifted(d), &i.warp);
                if same {
                    out.push((i.clone(), d));
                }
            }
        }
        out
    }
}

fn same_map(a: &Warp, b: &Warp) -> bool {
    const NEAR: f64 = 1e-9;
    let (a, b) = (a.markers(), b.markers());
    a.len() == b.len() && a.iter().zip(b).all(|(m, n)| (m.at - n.at).abs() < NEAR && (m.src - n.src).abs() < NEAR)
}

/// How `item` (on `track`, with `audio`) is played through its warp; none when it has
/// none, or its map only slips it (`Warp::plain`, played as before), and it is not
/// transposed. A tuned member (16a) guides the plan by its shifted sound, which is what
/// its grains will read. `Planning` while its plan is made in the background and it has
/// none to play meanwhile: it is not heard until then.
pub(crate) fn plan(
    cache: &mut GrainCache,
    tunes: &mut TuneCache,
    media: &Media,
    partners: &Partners,
    track: TrackId,
    item: &Item,
    audio: &Arc<Audio>,
) -> Result<Option<PlanWarp>, Planning> {
    let ratio = item.transpose_ratio();
    let slip = item.warp.plain();
    if slip.is_some() && ratio == 1.0 {
        return Ok(None);
    }
    let mut members = partners.of(track, item);
    // Every member plays the plan of the first by id, so all make the same one.
    members.sort_by_key(|(i, _)| i.id);
    let (lead_item, lead) = members[0].clone();
    let rate = audio.rate as f64;
    // Each member's audio, where it stands in the lead's frame, and its tuning.
    let mut parts = Vec::new();
    let mode = item.stretch_mode;
    let mut channels = 0..0;
    let mut count = 0;
    let mut key = Key { mode, guide: Vec::new(), numbers: Vec::new() };
    let mut tuned = Vec::new();
    let (mut heard, mut heard_key) = (Heard::new(), HeardKey::new());
    for (member, d) in &members {
        let Some((source, a)) = member.source().and_then(|s| Some((s, media.get(s)?))) else { continue };
        if a.rate != audio.rate {
            continue;
        }
        // The member reads `d - lead` later in its file than the lead does.
        let at = -((d - lead) * rate).round() as i64;
        let tune = crate::tune::plan(tunes, media, member, a);
        match &tune {
            Some(t) => {
                key.guide.push((source, usize::MAX, at));
                tuned.extend(t.key.iter().copied());
            }
            None => (0..a.channels.len()).for_each(|c| key.guide.push((source, Arc::as_ptr(a) as usize + c, at))),
        }
        if member.id == item.id {
            channels = count..count + a.channels.len();
        }
        count += a.channels.len();
        heard.push((a.clone(), at));
        heard_key.push((source, Arc::as_ptr(a) as usize, at));
        parts.push((member.clone(), a.clone(), at, tune));
    }
    let warp = lead_item.warp.clone();
    // A map that only slips is played from the slipped frame (the plan's offset has the
    // slip), where it is no map at all.
    let offset = lead_item.offset().unwrap_or(0.0) + slip.unwrap_or(0.0);
    let span = (offset * ratio, (offset + lead_item.len) * ratio);
    key.numbers = [rate, ratio, span.0, span.1]
        .into_iter()
        .chain(warp.markers().iter().flat_map(|m| [m.at, m.src]))
        .map(f64::to_bits)
        .chain(tuned)
        .collect();
    let (attacks, frames_a_second) = (cache.attacks.clone(), audio.rate);
    let make = move || {
        let markers = if slip.is_some() { &[][..] } else { warp.markers() };
        let anchors: Vec<f64> = markers.iter().map(|m| m.at * ratio).collect();
        let map = |x: f64| if slip.is_some() { x / ratio } else { warp.source(x / ratio) };
        let inverse = |s: f64| if slip.is_some() { s * ratio } else { warp.position(s) * ratio };
        let (start, end) = ends(&heard);
        let ends = (start as f64 / rate, end as f64 / rate);
        let attacks = |from: f64, to: f64| attacks.between(&heard_key, &heard, frames_a_second, from, to);
        let input = Input { guide: &[], rate, map: &map, inverse: &inverse, anchors: &anchors, attacks: &attacks, ends, span };
        let vocoder = match mode {
            StretchMode::General => {
                let guide = sounds(&parts, &|(member, a, ..), tune| {
                    // A tuned member's shifted sound over what its span reads, and a margin
                    // for where the plan looks around it.
                    let o = member.offset().unwrap_or(0.0);
                    let ends = [member.warp.source(o), member.warp.source(o + member.len)];
                    let frame = |s: f64| ((s * rate).max(0.0) as usize).min(a.frames());
                    let (from, to) = (frame(ends[0].min(ends[1]) - GUIDE_MARGIN), frame(ends[0].max(ends[1]) + GUIDE_MARGIN));
                    (vec![crate::tune::guide(tune, a, from, to)], from)
                });
                return Stretched::Grains(Arc::new(STRETCHER.plan(&Input { guide: &slices(&guide), ..input })));
            }
            StretchMode::Voice => Vocoder::VOICE,
            StretchMode::Chords => Vocoder::CHORDS,
        };
        // Tuned members are stretched as they are tuned.
        let reads = vocoder.reads(&input);
        let sound = sounds(&parts, &|(_, a, at, _), tune| {
            let frame = |u: i64| ((u - at).max(0) as usize).min(a.frames());
            let (from, to) = (frame(reads.0), frame(reads.1));
            (crate::tune::shifted(tune, a, from, to), from)
        });
        let sound = slices(&sound);
        Stretched::Made(Arc::new(vocoder.make(&Input { guide: &sound, ..input }, &sound)))
    };
    let warp = |sound: Stretched| PlanWarp { sound, channels: channels.clone(), ahead: lead, ratio };
    let known = cache.plans.get(&key).or_else(|| cache.covering(&key)).cloned();
    let sound = match (known, &mut cache.planner) {
        (Some(s), _) => s,
        (None, None) => {
            let sound = make();
            cache.keep(key, sound.clone());
            sound
        }
        (None, Some(planner)) => {
            if planner.asked.insert(key.clone()) {
                let _ = planner.jobs.send(Job { key, lead: lead_item.id, make: Box::new(make) });
            }
            // Played as before meanwhile, or not at all.
            let before = cache.played.get(&item.id).ok_or(Planning)?;
            return Ok(Some(PlanWarp { ahead: lead, ratio, ..before.clone() }));
        }
    };
    let warp = warp(sound);
    if cache.planner.is_some() {
        if cache.played.len() > 4096 {
            cache.played.clear();
        }
        cache.played.insert(item.id, warp.clone());
    }
    Ok(Some(warp))
}

/// A member of a stretch: the item, its audio, where that stands in the lead's frame, and how
/// it is tuned.
type Part = (Item, Arc<Audio>, i64, Option<Arc<crate::tune::Tune>>);

/// The channels of a tuned member, and the frame of the source they begin at.
type Shifted = (Vec<Vec<f32>>, usize);

/// The channels of each of `parts`, and where their first sample stands: the source's own, or
/// where it is tuned what `shifted` makes of it, from the frame of the source it says.
fn sounds<'a>(parts: &'a [Part], shifted: &dyn Fn(&Part, &crate::tune::Tune) -> Shifted) -> Vec<(Cow<'a, [f32]>, i64)> {
    let of = |part: &'a Part| -> Vec<(Cow<'a, [f32]>, i64)> {
        let (_, audio, at, tune) = part;
        match tune {
            Some(tune) => {
                let (channels, from) = shifted(part, tune);
                channels.into_iter().map(|c| (Cow::Owned(c), at + from as i64)).collect()
            }
            None => audio.channels.iter().map(|c| (Cow::Borrowed(&c[..]), *at)).collect(),
        }
    };
    parts.iter().flat_map(of).collect()
}

fn slices<'a>(sounds: &'a [(Cow<'_, [f32]>, i64)]) -> Vec<(&'a [f32], i64)> {
    sounds.iter().map(|(c, at)| (&c[..], *at)).collect()
}

/// Makes `solo` the render of `track` of `project` alone: `own` (the track, or the layers
/// that stand for it) and its guides. Their edit group is kept as one made by hand, since
/// a folder's goes with the folder; the other groups go with their tracks.
pub(crate) fn set_alone(solo: &mut Project, project: &Project, track: TrackId, own: Vec<moody_model::Track>) {
    solo.props.groups = match project.edit_group_of(track) {
        Some((_, group)) => {
            let layers = own.iter().map(|t| t.id).filter(|id| !group.tracks.contains(id));
            let tracks = group.tracks.iter().copied().chain(layers).collect();
            vec![moody_model::EditGroup::new(group.name, tracks)]
        }
        None => Vec::new(),
    };
    solo.tracks = [own, guides(project, track)].concat();
}

/// The other tracks of `track`'s edit group, muted and with nothing of their own but their
/// lanes, for a render of `track` alone (freeze, render in place): they make no sound, but
/// the warped items they share a plan with are there to make it, so the render hears the
/// grains playback does.
pub(crate) fn guides(project: &Project, track: TrackId) -> Vec<moody_model::Track> {
    let Some((_, group)) = project.edit_group_of(track) else { return Vec::new() };
    let flat = project.tracks_flat();
    let warped = |t: &moody_model::Track| t.lanes.iter().any(|l| l.items.iter().any(|i| !i.warp.is_empty()));
    flat.iter()
        .filter(|(t, _)| t.id != track && group.tracks.contains(&t.id) && warped(t))
        .map(|(t, _)| {
            let mut quiet = (*t).clone();
            quiet.children.clear();
            quiet.automation = Default::default();
            let props = &mut quiet.props;
            (props.mute, props.solo, props.output, props.freeze, props.input, props.armed) =
                (true, false, None, None, None, false);
            props.fx.clear();
            props.sends.clear();
            quiet
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A low string (55 Hz) struck at each of `at`, seconds, ringing on under the next.
    fn strings(secs: f64, at: &[f64]) -> Arc<Audio> {
        let mut x = vec![0.0f32; (secs * RATE as f64) as usize];
        for t in at {
            for (i, v) in x[(t * RATE as f64) as usize..].iter_mut().enumerate().take(RATE as usize) {
                let u = i as f64 / RATE as f64;
                let partials: f64 = (1..16).map(|h| (std::f64::consts::TAU * 55.0 * h as f64 * u).sin() / h as f64).sum();
                *v += (0.2 * partials * (1.0 - u).powi(2)) as f32;
            }
        }
        Arc::new(Audio::new(RATE, vec![x]))
    }

    #[test]
    fn a_low_string_struck_again_while_it_rings_is_an_attack_each_time_in_whatever_part_is_asked_for() {
        // Past the first chunk's end (10.9 s), with a hit right by it.
        let border = CHUNK as f64 / RATE as f64;
        let mut at: Vec<f64> = (0..32).map(|n| 0.2 + 0.45 * n as f64).filter(|t| (t - border).abs() > 0.2).collect();
        at.push(border + 0.001);
        at.sort_by(f64::total_cmp);
        let heard: Heard = vec![(strings(15.0, &at), 0)];
        let key = vec![(SourceId::new(), 0, 0)];
        let whole = Attacks::default().between(&key, &heard, RATE, 0.0, 15.0);
        assert_eq!(whole.len(), at.len(), "{whole:?}");
        assert!(whole.iter().zip(&at).all(|(f, a)| (f - a).abs() < 0.003), "{whole:?} for {at:?}");
        for (from, to) in [(3.0, 5.0), (10.0, 12.0), (11.0, 14.0)] {
            let part = Attacks::default().between(&key, &heard, RATE, from, to);
            let theirs: Vec<f64> = whole.iter().copied().filter(|u| *u >= from && *u <= to).collect();
            assert_eq!(part, theirs, "{from} to {to}");
        }
    }

    #[test]
    fn attacks_are_found_in_the_frame_of_the_sum_and_once_for_mics_that_hear_the_same() {
        let near = strings(4.0, &[0.5, 1.5, 2.5]);
        // The other mic's file starts half a second earlier, and hears each hit 3 ms late.
        let far = strings(4.5, &[1.003, 2.003, 3.003]);
        let heard: Heard = vec![(near, 0), (far, -24_000)];
        let key = vec![(SourceId::new(), 0, 0), (SourceId::new(), 0, -24_000)];
        let found = Attacks::default().between(&key, &heard, RATE, -1.0, 5.0);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found.iter().zip([0.5, 1.5, 2.5]).all(|(f, a)| (f - a).abs() < 0.004), "{found:?}");
    }

    fn key(n: u64) -> Key {
        Key { mode: StretchMode::Voice, guide: Vec::new(), numbers: vec![n; 4] }
    }

    fn made(bytes: usize) -> Stretched {
        Stretched::Made(Arc::new(Made { from: 0, channels: vec![vec![0.0; bytes / 4]] }))
    }

    #[test]
    fn sounds_made_ahead_are_kept_to_a_bound_but_for_those_an_item_plays_until_it_is_gone() {
        let mut cache = GrainCache::default();
        let played = made(KEPT / 2);
        let warp = PlanWarp { sound: played.clone(), channels: 0..1, ahead: 0.0, ratio: 1.0 };
        cache.played.insert(ItemId::new(), warp);
        cache.keep(key(0), played);
        for n in 1..6 {
            cache.keep(key(n), made(KEPT / 2));
        }
        let kept = |cache: &GrainCache| (0..6).filter(|n| cache.plans.contains_key(&key(*n))).collect::<Vec<_>>();
        assert_eq!(kept(&cache), [0, 3, 4, 5], "the one played, two of the rest and the last made");
        cache.let_go_of_gone(&Project::new());
        assert_eq!(kept(&cache), [3, 4, 5]);
        assert_eq!(cache.made.len(), 3);
    }
}
