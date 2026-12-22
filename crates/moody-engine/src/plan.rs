//! Compiling a project into a plan: an immutable, flat description of what to play,
//! prepared for one engine rate. Built off the audio thread and swapped in whole.

use crate::auto::{Curve, ParamAuto, Touches, TrackAuto};
use crate::click::Voice;
use crate::media::{Audio, Media};
use crate::monitor::{Hear, Monitor};
use crate::rack::{DelayCell, Edge, FxCell, Rack};
use crate::tune::{Tune, TuneCache};
use crate::warp::{GrainCache, Partners, PlanWarp};
use moody_dsp::db_to_gain;
use moody_dsp::resample::{Kernel, Quality};
use moody_model::{
    AutoLane, AutoTarget, Automation, ChannelFormat, Content, Fade, FadeShape, FxSlot, GainLine, Item, LaneId, Output, Piece,
    Project, TempoMap, Track, TrackId, Warp,
};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// The ramp an item edge gets when it has no fade of its own and does not carry straight
/// on from another item (DESIGN §8, rule 4): too short to hear, long enough to take the
/// click out of a cut that lands off a zero crossing.
const ANTI_CLICK: Fade = Fade { len: 0.0015, shape: FadeShape::Linear, bend: 0.0 };

/// A track that is being recorded over: silent from `from` to `until`, or to the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordMute {
    pub track: TrackId,
    pub from: f64,
    pub until: Option<f64>,
}

pub struct Plan {
    pub rate: f64,
    /// The end of the last item, seconds.
    pub end: f64,
    /// Frames from where sound enters the graph to where it leaves the master: what the
    /// fx delay it by, once compensated. A render drops this many from its start.
    pub latency: usize,
    /// Frames the master's own fx add, the last part of `latency`.
    pub(crate) master_latency: usize,
    /// In processing order: every track after the tracks that feed it.
    pub(crate) tracks: Vec<PlanTrack>,
    pub(crate) master: PlanMaster,
    /// The device outputs of tracks that go there instead of to the master (T-5), a bus
    /// each after the master's, in this order.
    pub(crate) hardware: Vec<PlanOut>,
    /// Whether any track hears the input, so that a stopped transport still mixes.
    pub(crate) monitoring: bool,
    /// The monitor fx (X-8), after the monitor section, on the master's outputs only.
    pub(crate) listen_fx: Vec<PlanFx>,
    /// The project's tempo, for what plug-ins are told of the transport.
    pub(crate) tempo: TempoMap,
    /// The song's keys, for what a Modular's Quantize is told of the transport.
    pub(crate) keys: Vec<moody_model::KeyChange>,
    /// Whether an armed track plays the live MIDI through its instrument, so that a
    /// stopped transport still mixes (`midi.rs`).
    pub(crate) thru: bool,
    /// Whether a track has an instrument, so that a stopped transport still mixes: it is
    /// played from its own window too, and some (EZdrummer) call an engine that does not
    /// process them inactive.
    pub(crate) instruments: bool,
    /// How the tracks feed one another, for running them side by side.
    pub(crate) graph: Graph,
    /// A render's stems without their fx (`Settings::stem_fx` off): the same graph with
    /// the chains of those tracks bypassed but for their instruments (`Job::compile`).
    pub(crate) dry: Option<Arc<Plan>>,
}

/// How the tracks of a plan feed one another, so that they can run on several threads
/// (ARCHITECTURE §7): every connection writes a slot of its own, which the bus it goes to
/// sums in the order the tracks would have added to it one after another, so that a mix is
/// the same to the bit however many threads made it.
#[derive(Default)]
pub(crate) struct Graph {
    /// Each track's first slot: its sends' in their order, then its way out.
    pub base: Vec<usize>,
    pub slots: usize,
    /// What goes into each bus (the tracks', the master's, the device outputs'), in order.
    pub inputs: Vec<Vec<Input>>,
    /// How many tracks feed each track, and the tracks each feeds.
    pub deps: Vec<u32>,
    pub feeds: Vec<Vec<usize>>,
    /// Where each track whose instrument is played keeps its block's events.
    pub midi: Vec<Option<usize>>,
    pub midi_tracks: usize,
    /// The tracks that may be rendered ahead (`ahead.rs`): nothing feeds them and they are
    /// not live, so nothing that happens now reaches them.
    pub ahead: Vec<bool>,
}

/// A connection into a bus: the track it comes from, its slot, and whether it is the
/// track's way out rather than a send.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Input {
    pub from: usize,
    pub slot: usize,
    pub out: bool,
}

impl Graph {
    fn of(tracks: &[PlanTrack], buses: usize) -> Graph {
        let n = tracks.len();
        let mut base = Vec::with_capacity(n);
        let mut slots = 0;
        for track in tracks {
            base.push(slots);
            slots += track.sends.len() + 1;
        }
        let (mut inputs, mut deps, mut feeds) = (vec![Vec::new(); buses], vec![0; n], vec![Vec::new(); n]);
        for (from, track) in tracks.iter().enumerate() {
            // As one track after another added to the buses: its sends before the fader, those
            // after it, then its way out.
            for pre in [true, false] {
                for (k, send) in track.sends.iter().enumerate().filter(|(_, s)| s.pre == pre) {
                    inputs[send.to].push(Input { from, slot: base[from] + k, out: false });
                }
            }
            inputs[track.out].push(Input { from, slot: base[from] + track.sends.len(), out: true });
            let mut to: Vec<usize> = track.sends.iter().map(|s| s.to).chain([track.out]).filter(|to| *to < n).collect();
            to.sort_unstable();
            to.dedup();
            for &to in &to {
                deps[to] += 1;
            }
            feeds[from] = to;
        }
        let mut midi_tracks = 0;
        let midi = tracks
            .iter()
            .map(|t| {
                t.midi.as_ref().filter(|m| m.instrument.is_some()).map(|_| {
                    midi_tracks += 1;
                    midi_tracks - 1
                })
            })
            .collect();
        let ahead = tracks.iter().zip(&deps).map(|(t, d)| *d == 0 && !t.live).collect();
        Graph { base, slots, inputs, deps, feeds, midi, midi_tracks, ahead }
    }
}

/// The room a processor needs to run a plan: bus buffers, slots and MIDI event buffers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Room {
    pub buses: usize,
    pub slots: usize,
    pub midi: usize,
}

impl Room {
    pub fn fits(&self, need: Room) -> bool {
        need.buses <= self.buses && need.slots <= self.slots && need.midi <= self.midi
    }

    /// Room for `need` and more, so that a few edits that add a track do not each ask for it.
    pub fn grown(&self, need: Room) -> Room {
        let grow = |have: usize, need: usize| if need <= have { have } else { need.max(2 * have) };
        Room { buses: grow(self.buses, need.buses), slots: grow(self.slots, need.slots), midi: grow(self.midi, need.midi) }
    }

    pub fn max(&self, other: Room) -> Room {
        Room { buses: self.buses.max(other.buses), slots: self.slots.max(other.slots), midi: self.midi.max(other.midi) }
    }
}

/// Device channels: `count`, one or two, from `first`, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlanOut {
    pub first: usize,
    pub count: usize,
}

impl Default for PlanOut {
    fn default() -> Self {
        Self::MAIN
    }
}

impl PlanOut {
    pub const MAIN: PlanOut = PlanOut { first: 0, count: 2 };

    fn of(output: Output) -> Self {
        Self { first: output.first.saturating_sub(1) as usize, count: output.count.clamp(1, 2) as usize }
    }
}

/// Whether a device of `channels` outputs has `output`; with none named (a render), every
/// output is there.
pub fn has_output(output: Output, channels: Option<u16>) -> bool {
    channels.is_none_or(|c| output.last() <= c)
}

/// A track is a bus: what it plays and hears, what its children and the sends to it
/// bring, through its polarity, fx, fader, pan and mute (ARCHITECTURE §7).
pub(crate) struct PlanTrack {
    pub id: TrackId,
    /// How much later its own content is read than the transport, seconds, so that it
    /// lines up with the latent signals that reach the same bus.
    pub shift: f64,
    /// Whether it plays its items at all: not when it is muted or left out by a solo. They
    /// are in the plan all the same, so that a track silenced by hand while it plays can
    /// go on playing them for as long as its gain takes to glide down.
    pub own: bool,
    pub items: Vec<PlanItem>,
    /// Items rendered through its fx already (D-12): added after them, read `post_shift`
    /// late, as late as what leaves the chain, so that they line up with it.
    pub post: Vec<PlanItem>,
    pub post_shift: f64,
    /// The input this track hears, if it monitors one.
    pub monitor: Option<PlanMonitor>,
    pub phase: bool,
    /// A mono track (E-8): what it hears is summed to one channel before its polarity
    /// and fx, and its fader and pan place that channel.
    pub mono: bool,
    pub fx: Vec<PlanFx>,
    /// Left and right gain of the fader and pan; 0 when muted.
    pub gain: [f32; 2],
    /// Those that make a sound, in the track's order.
    pub sends: Vec<PlanSend>,
    /// The bus it goes to: a later track, or the master (`tracks.len()`).
    pub out: usize,
    pub out_delay: Option<(DelayCell, usize)>,
    /// Frames of latency the track's output has once it leaves (its way out delayed up
    /// to the bus it goes to): what a render of it alone drops from its start.
    pub out_latency: usize,
    /// Where the audio thread leaves the track's level.
    pub meter: Arc<Meter>,
    /// Its fader, pan and mute as automated, in place of `gain` (X-7).
    pub auto: Option<TrackAuto>,
    /// What its instrument plays, when its chain has one (`midi.rs`).
    pub midi: Option<crate::midi::PlanMidi>,
    /// It answers what happens now: it is armed, hears the input, plays live MIDI or to a
    /// port, or is recorded over. Never rendered ahead (`ahead.rs`).
    pub live: bool,
    /// `track_key` of it, where a Modular in its chain sends MIDI out to other tracks.
    pub midi_key: Option<u64>,
}

pub(crate) struct PlanFx {
    pub cell: FxCell,
    pub bypass: bool,
    /// How much of it is heard, from 0 (bypassed) to 1: where the audio thread has got to
    /// in switching it in or out, the instance's own across plans.
    pub wet: Arc<Reached<1>>,
    /// The notes the plans started on it and have not ended, the instance's own across
    /// plans and across the processors that run it (`midi.rs`).
    pub held: Arc<Held>,
    /// The parameters set in the document, but for those automated.
    pub params: Vec<(u32, f64)>,
    /// Its automated parameters (X-7).
    pub autos: Vec<ParamAuto>,
    /// It plays notes: an instrument.
    pub notes: bool,
    /// It only measures (`Fx::only_measures`).
    pub meter: bool,
}

pub(crate) struct PlanSend {
    /// A later track.
    pub to: usize,
    pub gain: f32,
    /// Its level as automated, in place of `gain` (X-7).
    pub auto: Option<Curve>,
    pub pre: bool,
    pub delay: Option<(DelayCell, usize)>,
}

#[derive(Default)]
pub(crate) struct PlanMaster {
    pub fx: Vec<PlanFx>,
    pub gain: f32,
    /// Its fader as automated, in place of `gain` (X-7).
    pub auto: Option<Curve>,
    /// Where the mix goes on the device.
    pub out: PlanOut,
}

/// Gains as the audio thread last applied them, kept across plans so that one changed by
/// hand (a fader, a pan, a mute, a solo, a bypass) glides from where it was instead of
/// jumping: f32 bits. Unset (not a number) until a block has run and after every start,
/// when the gain asked for is taken at once.
pub(crate) struct Reached<const N: usize>([AtomicU32; N]);

impl<const N: usize> Default for Reached<N> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits())))
    }
}

impl<const N: usize> Reached<N> {
    pub fn get(&self) -> [f32; N] {
        std::array::from_fn(|i| f32::from_bits(self.0[i].load(Relaxed)))
    }

    pub fn set(&self, to: [f32; N]) {
        for (slot, to) in self.0.iter().zip(to) {
            slot.store(to.to_bits(), Relaxed);
        }
    }

    pub fn forget(&self) {
        self.set([f32::NAN; N]);
    }
}

/// The notes, by channel and pitch, that the plans started on an instrument and that have
/// not ended. Kept with the instance, not with the processor that ran it, because an
/// instrument rendered ahead goes over to the device's processor (`ahead.rs`): the one that
/// runs it next ends what the other left sounding.
#[derive(Default)]
pub(crate) struct Held([AtomicU64; 32]);

impl Held {
    pub fn get(&self) -> [u128; 16] {
        std::array::from_fn(|ch| {
            let (lo, hi) = (self.0[2 * ch].load(Relaxed), self.0[2 * ch + 1].load(Relaxed));
            lo as u128 | (hi as u128) << 64
        })
    }

    pub fn set(&self, bits: &[u128; 16]) {
        for (ch, b) in bits.iter().enumerate() {
            self.0[2 * ch].store(*b as u64, Relaxed);
            self.0[2 * ch + 1].store((*b >> 64) as u64, Relaxed);
        }
    }
}

/// What the audio thread keeps of a track from plan to plan. `peak` is its left and right
/// peak since it was last read: f32 bits, raised by the audio thread and swapped to 0 by
/// the reader. `gain` is where its fader, pan and mute have got to. `busy` is the time
/// the audio thread spent on the track since it was last read, in nanoseconds.
#[derive(Default)]
pub(crate) struct Meter {
    peak: [AtomicU32; 2],
    busy: AtomicU64,
    pub gain: Reached<2>,
}

impl Meter {
    pub fn raise(&self, peak: [f32; 2]) {
        for (slot, now) in self.peak.iter().zip(peak) {
            let old = f32::from_bits(slot.load(Relaxed));
            if now > old {
                slot.store(now.to_bits(), Relaxed);
            }
        }
    }

    pub fn take(&self) -> [f32; 2] {
        [f32::from_bits(self.peak[0].swap(0, Relaxed)), f32::from_bits(self.peak[1].swap(0, Relaxed))]
    }

    /// Counts `ns` spent on the track. Real-time safe.
    pub fn spend(&self, ns: u64) {
        self.busy.fetch_add(ns, Relaxed);
    }
}

/// The meters of every track of the project, in the order of the track tree. Kept by
/// the engine across compiles and keyed by track, so that a plan swapped in on an edit
/// writes to the same atomics as the one before and no metering is lost.
#[derive(Default)]
pub(crate) struct Meters {
    by_id: HashMap<TrackId, Arc<Meter>>,
    order: Vec<(TrackId, Arc<Meter>)>,
}

impl Meters {
    fn get(&mut self, id: TrackId) -> Arc<Meter> {
        let meter = self.by_id.entry(id).or_default().clone();
        self.order.push((id, meter.clone()));
        meter
    }

    /// Every track's left and right peak since the last call. A folder is a bus, so its
    /// level is its own.
    pub fn take(&self) -> Vec<(TrackId, [f32; 2])> {
        self.order.iter().map(|(id, meter)| (*id, meter.take())).collect()
    }

    /// The seconds the audio thread spent on each track since the last call, in the order
    /// of the track tree: its items, instrument, fx, fader and sends, not its children's.
    pub fn take_busy(&self) -> Vec<(TrackId, f64)> {
        self.order.iter().map(|(id, meter)| (*id, meter.busy.swap(0, Relaxed) as f64 / 1e9)).collect()
    }
}

/// A track's monitored input: channels from `first` (counted from 0), one or two.
#[derive(Clone, Copy)]
pub(crate) struct PlanMonitor {
    pub first: usize,
    pub stereo: bool,
    pub when: Hear,
}

pub(crate) struct PlanItem {
    pub start: f64,
    pub end: f64,
    pub gain: f32,
    pub fade_in: Fade,
    pub fade_out: Fade,
    pub content: PlanContent,
    /// Frozen or rendered audio, whose fx tails are in it: once begun, it plays on past
    /// the end of a render's range.
    pub frozen: bool,
    /// The item's gain line (16a), when it has one.
    pub gain_line: Option<PlanGainLine>,
}

/// An audio item's gain line as it plays: the line is kept by source second, so each time
/// is read through the item's direction and warp to the second played there.
pub(crate) struct PlanGainLine {
    start: f64,
    end: f64,
    offset: f64,
    reversed: bool,
    warp: Warp,
    line: GainLine,
}

impl PlanGainLine {
    fn new(item: &Item) -> Option<Self> {
        let offset = item.source().and(item.offset())?;
        (!item.gain_line.is_empty()).then(|| Self {
            start: item.start,
            end: item.end(),
            offset,
            reversed: item.reversed,
            warp: item.warp.clone(),
            line: item.gain_line.clone(),
        })
    }

    /// The factor at `t` on the timeline, as `Item::source_at` finds the second there.
    pub fn gain_at(&self, t: f64) -> f32 {
        let x = if self.reversed { self.offset + self.end - t } else { self.offset + t - self.start };
        self.line.gain_at(self.warp.source(x))
    }
}

pub(crate) enum PlanContent {
    Audio {
        audio: Arc<Audio>,
        /// None when the source is already at the engine rate: the resampler is bypassed.
        kernel: Option<Arc<Kernel>>,
        offset: f64,
        /// Its stretch of the source is read from the end back (D-13).
        reversed: bool,
        /// Played through these grains, from its unwarped frame (D-10).
        warp: Option<PlanWarp>,
        /// Played at the speed of its map instead, pitch and all; never with `warp`.
        speed: Option<PlanSpeed>,
        /// Its pitch edits (16a): every read of the source is a read of it shifted.
        tune: Option<Arc<Tune>>,
    },
    /// The clicks the item lets through, in order. A click that starts before the item is
    /// kept when its tail reaches into it, so that a split does not cut it short. Only
    /// the times are listed: a long region costs bytes per click, not per sample.
    Click {
        clicks: Vec<PlanClick>,
        /// How long a click sounds, seconds.
        tail: f64,
    },
}

pub(crate) struct PlanClick {
    pub secs: f64,
    pub level: f32,
    pub samples: Arc<Vec<f32>>,
}

/// The rate a source at `src_rate` seems to have read at `speed`, for its kernel: in steps
/// of a quarter tone upwards from the engine's `rate`, so that dragging a marker makes a
/// few kernels, not one per pixel. At or below the engine's rate one kernel reads them all.
fn seeming(src_rate: u32, speed: f64, rate: f64) -> u32 {
    let steps = ((src_rate as f64 * speed / rate).log2() * 24.0).ceil().max(0.0);
    (rate * (steps / 24.0).exp2()).round() as u32
}

/// A varispeed item's map, each piece with the kernel that reads at its speed: one that
/// plays faster than the engine's rate allows is filtered down, as a faster source is.
#[derive(Clone)]
pub(crate) struct PlanSpeed(Vec<SpeedPiece>);

#[derive(Clone)]
struct SpeedPiece {
    /// Where it starts, in the unwarped frame and in the source, seconds.
    at: f64,
    src: f64,
    /// Source seconds per second heard.
    speed: f64,
    kernel: Arc<Kernel>,
}

impl PlanSpeed {
    fn new(warp: &moody_model::Warp, src_rate: u32, rate: f64, quality: Quality, kernels: &mut KernelCache) -> Self {
        let m = warp.markers();
        let pieces = (0..m.len().max(2) - 1).map(|i| {
            let (at, src) = m.get(i).map_or((0.0, 0.0), |m| (m.at, m.src));
            let speed = warp.speed_at(at + 1e-9);
            SpeedPiece { at, src, speed, kernel: kernels.get(seeming(src_rate, speed, rate), rate, quality) }
        });
        Self(pieces.collect())
    }

    /// The source second played at `x` of the unwarped frame and the kernel to read it
    /// with. `hint` is the piece of the last call. Past the outer markers the outer pieces
    /// carry on, as `Warp::source` does.
    #[inline]
    pub fn at(&self, x: f64, hint: &mut usize) -> (f64, &Kernel) {
        let p = &self.0;
        let mut i = (*hint).min(p.len() - 1);
        while i + 1 < p.len() && p[i + 1].at <= x {
            i += 1;
        }
        while i > 0 && p[i].at > x {
            i -= 1;
        }
        *hint = i;
        (p[i].src + (x - p[i].at) * p[i].speed, &p[i].kernel)
    }
}

/// Resampling kernels are costly to build and depend only on the two rates, so they are
/// kept between compiles.
#[derive(Default)]
pub struct KernelCache(HashMap<(u32, u64, Quality), Arc<Kernel>>, GrainCache, TuneCache);

impl KernelCache {
    /// Lets go of what only items no longer in `project` played.
    pub(crate) fn let_go_of_gone(&mut self, project: &Project) {
        self.1.let_go_of_gone(project);
    }

    /// Stretches are planned on a thread of their own from now on (`GrainCache`).
    pub(crate) fn plan_in_background(&mut self) {
        self.1.plan_in_background();
    }

    pub(crate) fn planning(&self) -> bool {
        self.1.planning()
    }

    pub(crate) fn take_planned(&mut self) -> bool {
        self.1.take_planned()
    }

    fn get(&mut self, src_rate: u32, rate: f64, quality: Quality) -> Arc<Kernel> {
        let build = || Arc::new(Kernel::new(src_rate as f64, rate, quality));
        self.0.entry((src_rate, rate.to_bits(), quality)).or_insert_with(build).clone()
    }
}

impl Plan {
    pub fn empty(rate: f64) -> Self {
        Self {
            rate,
            end: 0.0,
            latency: 0,
            master_latency: 0,
            tracks: Vec::new(),
            master: PlanMaster { fx: Vec::new(), gain: 1.0, auto: None, out: PlanOut::MAIN },
            hardware: Vec::new(),
            monitoring: false,
            listen_fx: Vec::new(),
            tempo: TempoMap::default(),
            keys: Vec::new(),
            thru: false,
            instruments: false,
            graph: Graph::of(&[], 1),
            dry: None,
        }
    }

    /// The room a processor needs to run it.
    pub(crate) fn room(&self) -> Room {
        Room { buses: self.buses(), slots: self.graph.slots, midi: self.graph.midi_tracks }
    }

    /// How many bus buffers a processor needs to run it: one per track, the master and
    /// one per device output a track goes to.
    pub(crate) fn buses(&self) -> usize {
        self.tracks.len() + 1 + self.hardware.len()
    }

    /// Every fx of the plan, the master's, then the monitor's, last.
    pub(crate) fn fx(&self) -> impl Iterator<Item = &PlanFx> {
        self.tracks.iter().flat_map(|t| t.fx.iter()).chain(self.master.fx.iter()).chain(self.listen_fx.iter())
    }

    /// Every delay line of the plan.
    pub(crate) fn delays(&self) -> impl Iterator<Item = &DelayCell> {
        let tracks = self.tracks.iter();
        tracks.flat_map(|t| {
            t.out_delay.iter().map(|(d, _)| d).chain(t.sends.iter().filter_map(|s| s.delay.as_ref().map(|(d, _)| d)))
        })
    }
}

/// Left and right gain for a pan position: unity at the centre, and turning to one side
/// only lowers the other.
pub(crate) fn balance(pan: f64) -> [f32; 2] {
    [(1.0 - pan).clamp(0.0, 1.0) as f32, (1.0 + pan).clamp(0.0, 1.0) as f32]
}

/// A track of the tree, with what the tree says about it.
struct Node<'a> {
    track: &'a Track,
    parent: Option<usize>,
    /// Muted, by itself or a folder above, and not soloed.
    muted: bool,
    /// Soloed, by itself or a folder above.
    solo: bool,
    /// A track below it is soloed: a muted folder still passes that.
    solo_below: bool,
}

struct Compiler<'a> {
    media: &'a Media,
    rate: f64,
    quality: Quality,
    kernels: &'a mut KernelCache,
    /// The lane that plays alone and whole on its track (C-6).
    audition: Option<LaneId>,
    mutes: &'a [RecordMute],
    monitors: &'a [Monitor],
    tempo: &'a TempoMap,
    /// The click sounds at this rate, made once per compile.
    sounds: HashMap<Voice, Arc<Vec<f32>>>,
    /// How many outputs the device has; `None` for a render, which has every output.
    channels: Option<u16>,
    /// The tracks of edit groups that play warped items, whose counterparts share a plan.
    partners: Partners,
    /// The track whose items are being compiled.
    track: Option<TrackId>,
    /// The tracks inside frozen folders (`freeze::iced`): their way out goes nowhere.
    nowhere: Option<&'a std::collections::HashSet<TrackId>>,
    /// Tracks whose fx are bypassed but for their instrument: stems without their fx.
    dry: &'a [TrackId],
}

impl Compiler<'_> {
    /// What the track plays itself: its items and its monitored input.
    /// Items rendered in place (D-12) come apart from the rest: they play after the fx.
    fn own(&mut self, track: &Track) -> (Vec<PlanItem>, Vec<PlanItem>, Option<PlanMonitor>) {
        // The unmuted items of all its lanes, as one row (`Track::played`, C-5).
        let pieces = match self.mutes.iter().find(|m| m.track == track.id) {
            Some(m) => track.played_silent(self.audition, m.from, m.until),
            None => track.played(self.audition),
        };
        let (mut items, mut post) = (Vec::new(), Vec::new());
        self.track = Some(track.id);
        for piece in pieces.iter().filter(|piece| !piece.item.mute) {
            let Some(item) = self.item(piece, &pieces) else { continue };
            if piece.item.rendered { post.push(item) } else { items.push(item) }
        }
        let monitor = self.monitors.iter().find(|m| m.track == track.id).map(|m| PlanMonitor {
            first: m.input.first.saturating_sub(1) as usize,
            stereo: m.input.count >= 2,
            when: m.when,
        });
        (items, post, monitor)
    }

    fn item(&mut self, piece: &Piece, pieces: &[Piece]) -> Option<PlanItem> {
        let item = &piece.item;
        // Where a rendered item reaches its file's own start or end (D-12): the render
        // began and ended there, so a ramp would only change what was heard.
        let mut file_edges = (false, false);
        let content = match &item.content {
            Content::Audio { source, offset } => {
                let audio = self.media.get(*source)?.clone();
                const NEAR: f64 = 1e-9;
                // A map that only slips the item plays as an unwarped one would.
                let offset = &(offset + item.warp.plain().unwrap_or(0.0));
                let ends = [item.start, item.end()].map(|t| item.source_at(t).unwrap_or(0.0));
                let (first, last) = (ends[0].min(ends[1]) <= NEAR, ends[0].max(ends[1]) >= audio.secs() - NEAR);
                let (start, end) = if item.reversed { (last, first) } else { (first, last) };
                file_edges = (start && item.rendered, end && item.rendered);
                // A transposed item reads its grains faster or slower: always through the
                // resampler, filtered down as a faster source is.
                let kernel = match item.transpose {
                    0.0 => (audio.rate as f64 != self.rate).then(|| self.kernels.get(audio.rate, self.rate, self.quality)),
                    _ => Some(self.kernels.get(seeming(audio.rate, item.transpose_ratio(), self.rate), self.rate, self.quality)),
                };
                let sped = item.varispeed && item.warp.plain().is_none() && item.transpose == 0.0;
                let cache = &mut *self.kernels;
                let warp = match self.track {
                    Some(track) if !sped => {
                        // Left out until its plan is made (`GrainCache::plan_in_background`).
                        crate::warp::plan(&mut cache.1, &mut cache.2, self.media, &self.partners, track, item, &audio).ok()?
                    }
                    _ => None,
                };
                let tune = crate::tune::plan(&mut self.kernels.2, self.media, item, &audio);
                let speed = sped.then(|| PlanSpeed::new(&item.warp, audio.rate, self.rate, self.quality, self.kernels));
                PlanContent::Audio { audio, kernel, offset: *offset, reversed: item.reversed, warp, speed, tune }
            }
            Content::Click(pattern) => {
                let rate = self.rate;
                let tail = crate::click::secs(rate);
                let clicks = pattern.clicks(self.tempo, item.start - tail, item.end());
                let mut samples = |c: &moody_model::Click| {
                    let voice = Voice { sound: pattern.sound, accent: c.accent, pitch: c.pitch };
                    self.sounds.entry(voice).or_insert_with(|| Arc::new(crate::click::synth(voice, rate))).clone()
                };
                let clicks =
                    clicks.iter().map(|c| PlanClick { secs: c.secs, level: c.level as f32, samples: samples(c) }).collect();
                PlanContent::Click { clicks, tail }
            }
            // Notes go to the track's instrument (`midi.rs`), not into its bus.
            Content::Midi(_) => return None,
        };
        // Clicks decay on their own, and an edge that continues the audio of its
        // neighbour (a split) is not an edge at all.
        let ramp = |fade: Fade, joined: bool| match (&item.content, fade.len > 0.0 || joined) {
            (Content::Audio { .. }, false) => Fade { len: ANTI_CLICK.len.min(item.len * 0.5), ..ANTI_CLICK },
            _ => fade,
        };
        let joined = |before: bool| pieces.iter().any(|other| continues_on(piece, other, before));
        Some(PlanItem {
            start: item.start,
            end: item.end(),
            gain: db_to_gain(item.gain_db),
            fade_in: ramp(item.fade_in, joined(true) || file_edges.0),
            fade_out: ramp(item.fade_out, joined(false) || file_edges.1),
            content,
            frozen: item.rendered,
            gain_line: PlanGainLine::new(item),
        })
    }

    /// What a frozen track plays: its frozen file from the start, as it is (T-7). Nothing
    /// until the file is in `media`.
    fn frozen(&mut self, id: moody_model::SourceId) -> Vec<PlanItem> {
        let Some(audio) = self.media.get(id).cloned() else { return Vec::new() };
        let kernel = (audio.rate as f64 != self.rate).then(|| self.kernels.get(audio.rate, self.rate, self.quality));
        let edge = Fade { len: 0.0, ..ANTI_CLICK };
        let (end, content) = (
            audio.secs(),
            PlanContent::Audio { audio, kernel, offset: 0.0, reversed: false, warp: None, speed: None, tune: None },
        );
        vec![PlanItem { start: 0.0, end, gain: 1.0, fade_in: edge, fade_out: edge, content, frozen: true, gain_line: None }]
    }
}

/// The tracks of the tree in tree order, with their mute and solo as the tree passes them
/// down (solo wins over mute; a track inside a soloed folder keeps its own mute).
fn nodes(tracks: &[Track]) -> Vec<Node<'_>> {
    fn walk<'a>(tracks: &'a [Track], parent: Option<usize>, out: &mut Vec<Node<'a>>) {
        for track in tracks {
            let (muted, solo) = match parent {
                Some(p) => (out[p].muted, out[p].solo),
                None => (false, false),
            };
            let props = &track.props;
            let index = out.len();
            out.push(Node {
                track,
                parent,
                muted: !props.solo && (muted || own_mute(track)),
                solo: solo || props.solo,
                solo_below: false,
            });
            walk(&track.children, Some(index), out);
        }
    }
    let mut out = Vec::new();
    walk(tracks, None, &mut out);
    // Children come after their folder, so going backwards finishes each child first.
    for i in (0..out.len()).rev() {
        if let Some(p) = out[i].parent {
            out[p].solo_below |= out[i].solo_below || out[i].track.props.solo;
        }
    }
    out
}

/// Whether a track's own mute button mutes it: not when its mute is automated, which is
/// then the lane's to say (X-7).
fn own_mute(track: &Track) -> bool {
    track.props.mute && !automated(&track.automation, &AutoTarget::Mute)
}

/// Whether `target` plays from a lane: the owner reads, the lane is not bypassed, and it
/// has points or may be written (touch, latch).
fn automated(automation: &Automation, target: &AutoTarget) -> bool {
    lane_of(automation, target).is_some()
}

/// The lane of `target` that plays, if it does.
fn lane_of<'a>(automation: &'a Automation, target: &AutoTarget) -> Option<&'a AutoLane> {
    automation.read(target).filter(|l| !l.points.is_empty() || automation.mode.writes())
}

/// The sends that are followed, as (from, send, to) in tree order: those to a track of
/// the project that do not close a loop. Actions refuse loops; a document that has
/// one anyway loses the sends that close it, the later ones in tree order.
fn sends<'a>(nodes: &[Node<'a>]) -> Vec<(usize, &'a moody_model::Send, usize)> {
    let index: HashMap<TrackId, usize> = nodes.iter().enumerate().map(|(i, n)| (n.track.id, i)).collect();
    let mut next: Vec<Vec<usize>> = nodes.iter().map(|n| n.parent.into_iter().collect()).collect();
    let reaches = |next: &[Vec<usize>], from: usize, to: usize| {
        let mut seen = vec![false; next.len()];
        let mut todo = vec![from];
        while let Some(at) = todo.pop() {
            if at == to {
                return true;
            }
            if !std::mem::replace(&mut seen[at], true) {
                todo.extend(&next[at]);
            }
        }
        false
    };
    let mut out = Vec::new();
    for (from, node) in nodes.iter().enumerate() {
        for send in &node.track.props.sends {
            let Some(&to) = index.get(&send.to) else { continue };
            if to != from && !reaches(&next, to, from) {
                next[from].push(to);
                out.push((from, send, to));
            }
        }
    }
    out
}

/// The tree's tracks in an order where every track comes after all that feed it,
/// children and senders; otherwise as close to tree order as that allows.
fn order(nodes: &[Node], sends: &[(usize, &moody_model::Send, usize)]) -> Vec<usize> {
    let mut waiting = vec![0usize; nodes.len()];
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let edges = nodes.iter().enumerate().filter_map(|(i, n)| n.parent.map(|p| (i, p)));
    for (from, to) in edges.chain(sends.iter().map(|(from, _, to)| (*from, *to))) {
        waiting[to] += 1;
        next[from].push(to);
    }
    let mut ready: BinaryHeap<Reverse<usize>> = (0..nodes.len()).filter(|i| waiting[*i] == 0).map(Reverse).collect();
    let mut out = Vec::with_capacity(nodes.len());
    while let Some(Reverse(at)) = ready.pop() {
        out.push(at);
        for &to in &next[at] {
            waiting[to] -= 1;
            if waiting[to] == 0 {
                ready.push(Reverse(to));
            }
        }
    }
    out
}

/// Whether `other`, another piece that plays, runs into `piece` (`before`) or on from it
/// without a gap and without a jump in the source: a cut that says nothing is not heard.
fn continues_on(piece: &Piece, other: &Piece, before: bool) -> bool {
    const NEAR: f64 = 1e-6;
    let (a, b) = if before { (&other.item, &piece.item) } else { (&piece.item, &other.item) };
    if other.item.id == piece.item.id {
        return false;
    }
    (a.end() - b.start).abs() < NEAR && a.runs_into(b)
}

/// Compiles the project for an engine running at `rate`. Items whose source has no
/// audio in `media` are left out; fx are Moody's built-ins, made for this plan alone.
pub fn compile(project: &Project, media: &Media, rate: f64, quality: Quality, kernels: &mut KernelCache) -> Plan {
    compile_auditioning(project, media, rate, quality, kernels, None)
}

/// As `compile`, with the track that has the lane `audition` playing all of that lane
/// alone, in place of what plays.
pub fn compile_auditioning(
    project: &Project,
    media: &Media,
    rate: f64,
    quality: Quality,
    kernels: &mut KernelCache,
    audition: Option<LaneId>,
) -> Plan {
    compile_with(project, media, rate, quality, kernels, audition, &[])
}

/// As `compile_auditioning`, with the tracks of `mutes` silent where they are recorded over.
#[allow(clippy::too_many_arguments)]
pub fn compile_with(
    project: &Project,
    media: &Media,
    rate: f64,
    quality: Quality,
    kernels: &mut KernelCache,
    audition: Option<LaneId>,
    mutes: &[RecordMute],
) -> Plan {
    let mut rack = Rack::default();
    compile_metered(
        project,
        media,
        rate,
        quality,
        kernels,
        audition,
        mutes,
        &[],
        &mut Meters::default(),
        &mut Touches::default(),
        &mut rack,
        None,
        &[],
    )
}

/// As `compile`, with the fx instances and delay lines of `rack`: a plan compiled after
/// an edit with the same rack carries on where the one before it was.
pub fn compile_in(
    project: &Project,
    media: &Media,
    rate: f64,
    quality: Quality,
    kernels: &mut KernelCache,
    rack: &mut Rack,
) -> Plan {
    let (meters, touches) = (&mut Meters::default(), &mut Touches::default());
    compile_metered(project, media, rate, quality, kernels, None, &[], &[], meters, touches, rack, None, &[])
}

/// As `compile_in`, with the chains of the tracks of `dry` bypassed but for their
/// instruments (the first fx that takes notes), and so without their latency: stems
/// rendered without their fx, in time with the rest.
pub fn compile_dry(
    project: &Project,
    media: &Media,
    rate: f64,
    quality: Quality,
    kernels: &mut KernelCache,
    rack: &mut Rack,
    dry: &[TrackId],
) -> Plan {
    let (meters, touches) = (&mut Meters::default(), &mut Touches::default());
    compile_metered(project, media, rate, quality, kernels, None, &[], &[], meters, touches, rack, None, dry)
}

/// As `compile_with`, with the tracks of `monitors` hearing the input (never in a render),
/// the tracks' levels going to `meters`, the lanes held through `touches`, the fx kept in `rack`, and the device's
/// `channels`: a track whose outputs it does not have plays through the master, as does
/// the master on 1–2 (T-5). A render has no device (`None`): a track with outputs of its
/// own is then not in the master at all.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_metered(
    project: &Project,
    media: &Media,
    rate: f64,
    quality: Quality,
    kernels: &mut KernelCache,
    audition: Option<LaneId>,
    mutes: &[RecordMute],
    monitors: &[Monitor],
    meters: &mut Meters,
    touches: &mut Touches,
    rack: &mut Rack,
    channels: Option<u16>,
    dry: &[TrackId],
) -> Plan {
    meters.order.clear();
    rack.begin(rate);
    // Under a frozen folder nothing is computed (T-7): the tracks in it play at most a file.
    let iced = crate::freeze::iced(project);
    let (project, nowhere) = match &iced {
        Some((project, inside)) => (project, Some(inside)),
        None => (project, None),
    };
    let tempo = &project.props.tempo;
    let partners = Partners::new(project, audition);
    let sounds = HashMap::new();
    let compiler = Compiler {
        media,
        rate,
        quality,
        kernels,
        audition,
        mutes,
        monitors,
        tempo,
        sounds,
        channels,
        partners,
        track: None,
        nowhere,
        dry,
    };
    let mut plan = build(project, compiler, meters, &mut Lanes { touches, rate }, rack);
    plan.keys = project.props.keys.clone();
    // The monitor fx (X-8): the rack's own, never a render's.
    plan.listen_fx = chain(rack, &rack.listen.clone(), false, false, 2, None).0;
    rack.end();
    // Forget the tracks that are gone.
    let Meters { by_id, order } = meters;
    by_id.retain(|id, _| order.iter().any(|(o, _)| o == id));
    plan
}

/// The chain of `slots` on a bus of `channels` as a plan runs it, and the latency it
/// adds. A bypassed slot, or one that could not be made, adds none. With `off` the whole
/// chain is bypassed, each slot as by its own switch: no latency, its tail faded out.
/// With `auto`, its owner's automation, the lanes that play it and how late (frames) its
/// signal reaches the chain: each fx's parameters are automated as the signal reaches it.
/// With `dry` only its instrument, the first slot that takes notes, is not bypassed.
fn chain(
    rack: &mut Rack,
    slots: &[FxSlot],
    off: bool,
    dry: bool,
    channels: usize,
    mut auto: Option<(&Automation, &mut Lanes, usize)>,
) -> (Vec<PlanFx>, usize) {
    let mut latency = 0;
    let mut out = Vec::new();
    let mut instrument = false;
    for slot in slots {
        let Some(made) = rack.fx(slot, channels) else { continue };
        let mut autos = Vec::new();
        if let Some((automation, lanes, arrive)) = auto.as_mut() {
            for lane in automation.lanes.iter().filter(|l| l.target.fx() == Some(slot.id)) {
                let AutoTarget::Param { param, .. } = &lane.target else { continue };
                let (Some(id), Some(lane)) = (param_id(slot, param), lane_of(automation, &lane.target)) else { continue };
                autos.push(ParamAuto::new(id, lanes.curve(lane, *arrive + latency)));
            }
        }
        let played = made.notes && !instrument;
        instrument |= made.notes;
        let bypass = off || slot.bypass || (dry && !played);
        if !bypass {
            latency += made.latency;
        }
        // An automated parameter is the lane's: the document's value would fight it.
        let params = made.params.into_iter().filter(|(id, _)| autos.iter().all(|a| a.id != *id)).collect();
        let (cell, wet, held, notes, meter) = (made.cell, made.wet, made.held, made.notes, made.meter);
        out.push(PlanFx { cell, bypass, wet, held, params, autos, notes, meter });
    }
    (out, latency)
}

/// What `Fx::set_param` calls the parameter a lane names: a built-in's by its name, a
/// plug-in's its number.
fn param_id(slot: &FxSlot, param: &str) -> Option<u32> {
    match &slot.kind {
        moody_model::FxKind::Builtin { name, .. } if name == moody_model::board::BOARD => {
            crate::rack::board_param_id(&slot.board(), param)
        }
        moody_model::FxKind::Builtin { name, .. } => moody_dsp::fx::builtin(name)?.param(param).map(|d| d.id),
        moody_model::FxKind::Plugin { .. } => param.parse().ok(),
    }
}

/// Makes the curves of a plan.
struct Lanes<'a> {
    touches: &'a mut Touches,
    rate: f64,
}

impl Lanes<'_> {
    /// `lane` as it plays on a signal `late` frames behind the transport.
    fn curve(&mut self, lane: &AutoLane, late: usize) -> Curve {
        Curve { lane: Arc::new(lane.clone()), touch: self.touches.get(lane.id), late: late as f64 / self.rate }
    }

    /// The lane of `target` in `automation`, if it plays.
    fn of(&mut self, automation: &Automation, target: &AutoTarget, late: usize) -> Option<Curve> {
        lane_of(automation, target).map(|lane| self.curve(lane, late))
    }
}

fn build(project: &Project, mut compiler: Compiler, meters: &mut Meters, lanes: &mut Lanes, rack: &mut Rack) -> Plan {
    let rate = compiler.rate;
    let nodes = nodes(&project.tracks);
    let any_solo = nodes.iter().any(|n| n.track.props.solo);
    let sends = sends(&nodes);
    let order = order(&nodes, &sends);
    let n = nodes.len();
    // Whether a track's output carries something to hear, in processing order: under a
    // solo, a track sounds when it is soloed, holds or receives from what sounds.
    let mut live = vec![false; n];
    let mut own_on = vec![false; n];
    let mut open = vec![false; n];
    // Latency where a bus sums its inputs, and where it leaves the track.
    let (mut arrive, mut leave) = (vec![0usize; n], vec![0usize; n]);
    let mut chains: Vec<Option<(Vec<PlanFx>, usize)>> = (0..n).map(|_| None).collect();
    for &i in &order {
        let node = &nodes[i];
        let props = &node.track.props;
        let fed = sends.iter().any(|(from, send, to)| *to == i && live[*from] && !send.mute);
        own_on[i] = !node.muted && (!any_solo || node.solo || fed);
        let pass = !own_mute(node.track) || node.solo || node.solo_below;
        let child_live = nodes.iter().enumerate().any(|(c, child)| child.parent == Some(i) && live[c]);
        live[i] = pass && (own_on[i] || child_live || fed);
        open[i] = pass && (!any_solo || live[i]);
        // A frozen track's fx are in its file, and are not made: their plug-ins go.
        let auto = Some((&node.track.automation, &mut *lanes, arrive[i]));
        let (fx, latency) = match props.freeze {
            Some(_) => (Vec::new(), 0),
            None => {
                let dry = compiler.dry.contains(&node.track.id);
                chain(rack, &props.fx, props.fx_bypass, dry, props.format.channels(), auto)
            }
        };
        leave[i] = arrive[i] + latency;
        chains[i] = Some((fx, latency));
        // What it feeds sums later; each input is delayed up to the latest.
        let mut to: Vec<usize> = sends.iter().filter(|(from, ..)| *from == i).map(|(_, _, to)| *to).collect();
        to.extend(node.parent);
        for t in to {
            arrive[t] = arrive[t].max(leave[i]);
        }
    }
    let master_arrive = nodes.iter().enumerate().filter(|(_, n)| n.parent.is_none()).map(|(i, _)| leave[i]).max().unwrap_or(0);
    let master_auto = &project.props.master.automation;
    let (master_fx, master_latency) =
        chain(rack, &project.props.master.fx, false, false, 2, Some((master_auto, &mut *lanes, master_arrive)));
    // Top-level tracks with outputs of their own that the device has, and those outputs:
    // a bus each, after the master's, reached as late as the master's output so that
    // every output plays in time.
    let channels = compiler.channels;
    let routed = |node: &Node| node.parent.is_none().then_some(node.track.props.output?).filter(|o| has_output(*o, channels));
    let mut hardware: Vec<PlanOut> = Vec::new();
    for out in nodes.iter().filter_map(routed).map(PlanOut::of) {
        if !hardware.contains(&out) {
            hardware.push(out);
        }
    }
    // Tracks in tree order get their meters there, so that the meters read in that order.
    let tree_meters: Vec<Arc<Meter>> = nodes.iter().map(|node| meters.get(node.track.id)).collect();
    let mut bus = vec![0usize; n];
    for (place, &i) in order.iter().enumerate() {
        bus[i] = place;
    }
    let mut tracks = Vec::with_capacity(n);
    for &i in &order {
        let node = &nodes[i];
        let props = &node.track.props;
        let (items, post, monitor) = match &props.freeze {
            Some(freeze) => (compiler.frozen(freeze.id), Vec::new(), None),
            None => compiler.own(node.track),
        };
        let monitor = monitor.filter(|_| own_on[i]);
        let (fx, _) = chains[i].take().expect("every track has its chain");
        let heard = own_on[i] && props.freeze.is_none();
        let midi = crate::midi::plan(node.track, &fx, heard, compiler.audition, compiler.mutes, compiler.tempo);
        let automation = &node.track.automation;
        // Its fader, pan and sends act on what leaves its chain.
        let (gain_lane, pan_lane, mute_lane) = (
            lanes.of(automation, &AutoTarget::Gain, leave[i]),
            lanes.of(automation, &AutoTarget::Pan, leave[i]),
            lanes.of(automation, &AutoTarget::Mute, leave[i]),
        );
        let auto = (gain_lane.is_some() || pan_lane.is_some() || mute_lane.is_some()).then(|| TrackAuto {
            gain: gain_lane,
            pan: pan_lane,
            mute: mute_lane,
            gain_db: props.gain_db,
            pan_at: props.pan,
            open: open[i],
        });
        let gain = if open[i] {
            let (fader, pan) = (db_to_gain(props.gain_db), balance(props.pan));
            [fader * pan[0], fader * pan[1]]
        } else {
            [0.0; 2]
        };
        let inside = compiler.nowhere.is_some_and(|ids| ids.contains(&node.track.id));
        let (out, target_arrive) = match (node.parent, routed(node)) {
            // In the frozen folder's file already: no bus sums it.
            (Some(_), _) if inside => (n + 1 + hardware.len(), leave[i]),
            (Some(p), _) => (bus[p], arrive[p]),
            (None, Some(output)) => {
                let at = hardware.iter().position(|h| *h == PlanOut::of(output)).expect("every output has its bus");
                (n + 1 + at, master_arrive + master_latency)
            }
            (None, None) => (n, master_arrive),
        };
        let out_delay = rack.delay(Edge::Out(node.track.id), target_arrive - leave[i]).map(|d| (d, target_arrive - leave[i]));
        let mut plan_sends = Vec::new();
        for (_, send, to) in sends.iter().filter(|(from, ..)| *from == i) {
            let level = if open[i] && !send.mute { db_to_gain(send.gain_db) } else { 0.0 };
            let curve = lanes.of(automation, &AutoTarget::Send { send: send.id }, leave[i]).filter(|_| open[i] && !send.mute);
            // A send whose mute is automated may sound though it is silent now.
            let gated = auto.as_ref().is_some_and(|a| a.mute.is_some()) && open[i] && !send.mute;
            if level == 0.0 && curve.is_none() && !gated {
                continue;
            }
            let frames = arrive[*to] - leave[i];
            let delay = rack.delay(Edge::Send(send.id), frames).map(|d| (d, frames));
            plan_sends.push(PlanSend { to: bus[*to], gain: level, auto: curve, pre: send.pre, delay });
        }
        let midi_key = (props.freeze.is_none()
            && props.fx.iter().any(|f| {
                // A Modular's MIDI out, or a Drum machine's pads played on tracks of their own.
                !props.fx_out(f) && (f.board.as_ref().is_some_and(|b| b.sends_midi()) || f.pads.iter().any(|p| p.out.is_some()))
            }))
        .then(|| crate::midi::track_key(node.track.id));
        tracks.push(PlanTrack {
            id: node.track.id,
            out_latency: target_arrive,
            shift: arrive[i] as f64 / rate,
            own: own_on[i],
            items,
            post,
            post_shift: leave[i] as f64 / rate,
            monitor,
            phase: props.phase && props.freeze.is_none(),
            mono: props.format == ChannelFormat::Mono,
            fx,
            gain,
            sends: plan_sends,
            out,
            out_delay,
            meter: tree_meters[i].clone(),
            auto,
            midi_key,
            live: props.armed
                || monitor.is_some()
                || midi_key.is_some()
                || midi.as_ref().is_some_and(|m| m.thru.is_some() || m.port.is_some() || m.from.is_some())
                || compiler.mutes.iter().any(|m| m.track == node.track.id),
            midi,
        });
    }
    let monitoring = tracks.iter().any(|t| t.monitor.is_some());
    let master_out = project.props.master.output.filter(|o| has_output(*o, channels)).map_or(PlanOut::MAIN, PlanOut::of);
    let master_gain = lanes.of(master_auto, &AutoTarget::Gain, master_arrive + master_latency);
    let gain = db_to_gain(project.props.master.gain_db);
    let master = PlanMaster { fx: master_fx, gain, auto: master_gain, out: master_out };
    let latency = master_arrive + master_latency;
    let (tempo, thru) = (compiler.tempo.clone(), tracks.iter().any(|t| t.midi.as_ref().is_some_and(|m| m.thru.is_some())));
    let instruments = tracks.iter().any(|t| t.midi.as_ref().is_some_and(|m| m.instrument.is_some()));
    let end = project.end();
    let listen_fx = Vec::new();
    // One bus more than is run: where the tracks inside frozen folders go.
    let graph = Graph::of(&tracks, tracks.len() + 2 + hardware.len());
    Plan {
        rate,
        end,
        latency,
        master_latency,
        tracks,
        master,
        hardware,
        monitoring,
        listen_fx,
        tempo,
        keys: Vec::new(),
        thru,
        instruments,
        graph,
        dry: None,
    }
}
