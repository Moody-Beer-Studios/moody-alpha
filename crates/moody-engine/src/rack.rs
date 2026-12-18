//! The fx instances and delay lines that a series of plans share. Each belongs to the id of
//! what it serves (an `FxId`, a track's output, a send), so that a plan compiled after an
//! edit runs the same instances as the one before it: a reverb's tail and a plug-in's
//! state survive the edit. Instances are made and dropped here, off the audio thread.
//!
//! A rack belongs to the thread that compiles with it (the window's), and so does its
//! factory: a plug-in must be made, activated and destroyed on the thread it calls its
//! main thread.

use crate::plan::{Held, Reached};
use crate::processor::MAX_BLOCK;
use moody_dsp::fx::{Fx, Readout, board as dsp_board, builtin, builtin_or_node, drums};
use moody_model::board::{BOARD, Board, IN, OUT, ValueKey};
use moody_model::{FxId, FxKind, FxSlot, Pad, PadSound, SendId, TrackId};
use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Makes the processor a slot asks for, or `None` when it cannot (an unknown built-in, a
/// missing plug-in): the slot then passes its input through. Called on the thread that
/// compiles, which is the one plug-ins treat as their main thread, hence not `Send`.
pub type FxFactory = Rc<dyn Fn(&FxSlot) -> Option<Box<dyn Fx>>>;

/// The factory of Moody's own processors.
pub fn builtins() -> FxFactory {
    Rc::new(|slot: &FxSlot| make_builtin_slot(slot))
}

/// A built-in processor for `slot`, given the file it names (read here, off the audio
/// thread): a sound file, or the bytes of an amp's `.nam` capture. A file that cannot be
/// read leaves it without one: a convolution, a cab or an amp then says so in its picture.
pub fn make_builtin_slot(slot: &FxSlot) -> Option<Box<dyn Fx>> {
    if slot.kind.name() == BOARD && matches!(slot.kind, FxKind::Builtin { .. }) {
        return Some(make_board(&slot.board(), &|_, node| make_builtin_slot(node)));
    }
    if slot.kind.name() == DRUMS && matches!(slot.kind, FxKind::Builtin { .. }) {
        return Some(Box::new(drums::DrumMachine::new(pad_specs(&slot.pads))));
    }
    let mut fx = make_builtin(&slot.kind)?;
    if let Some(path) = &slot.file {
        let path = std::path::Path::new(path);
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nam")) {
            if let Ok(bytes) = std::fs::read(path) {
                fx.take_bytes(bytes);
            }
        } else if let Ok(audio) = crate::Audio::load(path) {
            let rate = audio.rate as f64;
            fx.take_file(audio.into_vecs(), rate);
        }
    }
    Some(fx)
}

/// What `track.add_instrument` and the document call the Drum machine.
pub const DRUMS: &str = "drums";

/// A Drum machine's pads as it plays them, each sample read here (off the audio thread). No
/// pads is the Moody kit; a file that cannot be read leaves its pad silent.
pub fn pad_specs(pads: &[Pad]) -> Vec<drums::PadSpec> {
    if pads.is_empty() {
        return drums::moody_kit();
    }
    pads.iter()
        .map(|p| {
            let sound = match &p.sound {
                None => drums::Sound::None,
                Some(PadSound::Voice(name)) => drums::Voice::of(name).map_or(drums::Sound::None, drums::Sound::Voice),
                Some(PadSound::File(path)) => match crate::Audio::load(std::path::Path::new(path)) {
                    Ok(audio) => {
                        let rate = audio.rate as f64;
                        drums::Sound::Sample { channels: audio.into_vecs(), rate }
                    }
                    Err(_) => drums::Sound::None,
                },
                Some(PadSound::Slice { file, from, to }) => match crate::Audio::load(std::path::Path::new(file)) {
                    Ok(audio) => {
                        let rate = audio.rate as f64;
                        let cut = |c: Vec<f32>| {
                            let end = (*to as usize).min(c.len());
                            c[(*from as usize).min(end)..end].to_vec()
                        };
                        drums::Sound::Sample { channels: audio.into_vecs().into_iter().map(cut).collect(), rate }
                    }
                    Err(_) => drums::Sound::None,
                },
            };
            drums::PadSpec { key: p.key, sound, choke: p.choke, out: p.out.is_some() }
        })
        .collect()
}

/// What makes a board's node: from its id and a slot of its own.
pub type MakeNode<'a> = dyn Fn(u32, &FxSlot) -> Option<Box<dyn Fx>> + 'a;

/// A pedal board of `board`'s graph, each node made by `make` from its id and a slot of its
/// own (one that cannot be made passes what comes in). Its values are set as the board's, after.
pub fn make_board(board: &Board, make: &MakeNode) -> Box<dyn Fx> {
    let nodes = board
        .nodes
        .iter()
        .map(|n| {
            let own = matches!(n.kind, FxKind::Builtin { .. });
            let part = match n.kind.name() {
                "split" if own => dsp_board::Part::Split,
                "mix" if own => dsp_board::Part::Mix,
                name => match own.then(|| dsp_board::Part::of(name)).flatten() {
                    Some(module) => module,
                    None => {
                        let slot = FxSlot { file: n.file.clone(), ..FxSlot::new(n.kind.clone()) };
                        make(n.id, &slot).map_or(dsp_board::Part::Missing, dsp_board::Part::Fx)
                    }
                },
            };
            dsp_board::NodeSpec { id: n.id, part, on: n.on, values: Vec::new() }
        })
        .collect();
    let cables = board.cables.iter().map(|c| (c.from, c.out, c.to, c.input)).collect();
    let order = board.order().unwrap_or_else(|| vec![IN, OUT]);
    // Every cable keeps its place, which numbers its amount; one onto a value the node does
    // not have (a plug-in's, for now) moves nothing.
    let wires = board
        .wires
        .iter()
        .map(|w| {
            let desc = match board.node(w.to).map(|n| &n.kind) {
                Some(FxKind::Builtin { name, .. }) => builtin_or_node(name).and_then(|b| b.param(&w.value)).copied(),
                _ => None,
            };
            let value = desc.map_or(u32::MAX, |d| d.id);
            dsp_board::WireSpec { from: w.from, out: w.out, to: w.to, value, amount: w.amount as f32, desc }
        })
        .collect();
    let midi = board.midi.iter().map(|m| (m.from, m.to)).collect();
    let controls = board.nodes.iter().map(|n| (n.id, board.all_ports(n.id).controls.len() as u8)).collect();
    Box::new(dsp_board::Board::new(dsp_board::Spec { nodes, cables, order, wires, midi, controls }))
}

/// A built-in processor, or `None` for a plug-in or a built-in this build does not have.
pub fn make_builtin(kind: &FxKind) -> Option<Box<dyn Fx>> {
    match kind {
        FxKind::Builtin { name, .. } => builtin(name).map(|b| b.make()),
        FxKind::Plugin { .. } => None,
    }
}

/// State that only the audio thread touches once a plan holding it is published. The
/// main thread makes it and sets it up before it is published, and the last reference is
/// dropped off the audio thread (retired plans come back to be freed), so the two never
/// touch it at the same time; within a plan each cell appears once.
pub(crate) struct Rt<T>(UnsafeCell<T>);

// SAFETY: see the type's comment: one thread at a time, handed over through the command
// and garbage rings, which order the accesses.
unsafe impl<T: std::marker::Send> Sync for Rt<T> {}

impl<T> Rt<T> {
    fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// # Safety
    /// Only the thread that runs the plan holding this cell calls it, and never while
    /// another reference from it is alive.
    #[allow(clippy::mut_from_ref)]
    pub(crate) unsafe fn get(&self) -> &mut T {
        // SAFETY: the caller keeps to the contract above.
        unsafe { &mut *self.0.get() }
    }

    /// The value, when this is the only reference to the cell: then no plan, sent or
    /// retired, holds it, and the audio thread cannot be using it.
    fn get_alone(cell: &mut Arc<Self>) -> Option<&mut T> {
        Arc::get_mut(cell).map(|rt| rt.0.get_mut())
    }
}

pub(crate) type FxCell = Arc<Rt<Box<dyn Fx>>>;

/// What asking the rack to lend an instance gives (`Rack::lend`).
pub enum Lend {
    /// The rack has no instance for that id: the slot is not played.
    Absent,
    /// Kept out of the plans from the next compile; asked again once the audio thread has
    /// given back every plan that holds it, or once whoever has it gives it back.
    Waiting,
    /// The instance, until it is given back (`Rack::give_back`), and how it is laid out.
    Lent(Box<dyn Fx>, Layout),
}

/// How an instance is laid out: the channels it runs with, and which it can (`[mono,
/// stereo]`). A rack given it for an instance (`Rack::laid_out`) does not try the instance
/// with one and two channels, which lays out again (and so activates again) one that plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub channels: usize,
    pub can: [bool; 2],
}

/// A plug-in on a pedal board: an instance of the rack's own (`FxSlot::node_slot`), loaded,
/// kept and laid out as one in a chain is, that the board runs in its place. The rack has
/// prepared it; the board only plays it.
struct OnBoard(FxCell);

impl OnBoard {
    fn fx(&mut self) -> &mut Box<dyn Fx> {
        // SAFETY: the cell is in no plan but through this board's, which runs it on the
        // thread that runs the board (`Rt`'s contract).
        unsafe { self.0.get() }
    }
}

impl Fx for OnBoard {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.fx().process(l, r);
    }
    fn latency(&self) -> usize {
        // SAFETY: as `fx`; read where the board is prepared, before it plays.
        unsafe { self.0.get() }.latency()
    }
    fn tail(&self) -> f64 {
        // SAFETY: as `latency`.
        unsafe { self.0.get() }.tail()
    }
    fn reset(&mut self) {
        self.fx().reset();
    }
    fn set_param(&mut self, id: u32, value: f64) {
        self.fx().set_param(id, value);
    }
    fn idle(&mut self) {
        self.fx().idle();
    }
}

/// What stands in a cell while its instance is lent: no plan runs it.
struct Away;

impl Fx for Away {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, _: &mut [f32], _: &mut [f32]) {}
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}
pub(crate) type DelayCell = Arc<Rt<Delay>>;

/// A stereo delay line for plug-in delay compensation.
pub(crate) struct Delay {
    l: Vec<f32>,
    r: Vec<f32>,
    at: usize,
}

impl Delay {
    fn new(frames: usize) -> Self {
        let cap = (frames + 1).next_power_of_two();
        Self { l: vec![0.0; cap], r: vec![0.0; cap], at: 0 }
    }

    /// Delays `l` and `r` by `frames` in place; `frames` is below the capacity.
    pub fn run(&mut self, l: &mut [f32], r: &mut [f32], frames: usize) {
        let mask = self.l.len() - 1;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            self.l[self.at] = *x;
            self.r[self.at] = *y;
            let from = (self.at + self.l.len() - frames) & mask;
            *x = self.l[from];
            *y = self.r[from];
            self.at = (self.at + 1) & mask;
        }
    }

    pub fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
    }
}

/// What a delay line sits on: a track's way out to its parent, or a send.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Edge {
    Out(TrackId),
    Send(SendId),
}

struct Instance {
    kind: FxKind,
    /// The file it was made with: another is another instance.
    file: Option<String>,
    /// A Drum machine's pads: others are another instance.
    pads: Vec<Pad>,
    cell: FxCell,
    /// How far it is switched in (`PlanFx::wet`).
    wet: Arc<Reached<1>>,
    /// The notes the plans started on it (`PlanFx::held`).
    held: Arc<Held>,
    latency: usize,
    /// What it shows the window, taken when it was made; a board's nodes' too.
    readout: Option<Arc<Readout>>,
    nodes: Vec<(u32, Arc<Readout>)>,
    /// A board's graph (`Board::shape`): another is another instance.
    shape: Option<String>,
    /// It plays notes (`Fx::takes_notes`), asked when it was made.
    notes: bool,
    /// It only measures (`Fx::only_measures`), asked when it was made.
    meter: bool,
    /// The channels it runs with, and which it can (E-8): `[mono, stereo]`.
    channels: usize,
    can: [bool; 2],
    /// The channels it is held for, to be laid out with them once no plan holds it.
    relayout: Option<usize>,
}

/// The channels a processor that `can` take one or two runs with on a track of `channels`:
/// as many when it can, else what it has.
fn layout(channels: usize, can: [bool; 2]) -> usize {
    match (channels, can) {
        (1, [true, _]) => 1,
        (_, [_, true]) => 2,
        (_, [true, false]) => 1,
        _ => 2,
    }
}

/// A running instance as a plan uses it.
pub(crate) struct Made {
    pub cell: FxCell,
    pub wet: Arc<Reached<1>>,
    pub held: Arc<Held>,
    pub latency: usize,
    pub params: Vec<(u32, f64)>,
    pub notes: bool,
    pub meter: bool,
}

pub struct Rack {
    factory: FxFactory,
    rate: f64,
    fx: HashMap<FxId, Instance>,
    /// Each line with the most frames it can delay by.
    delays: HashMap<Edge, (DelayCell, usize)>,
    used_fx: HashSet<FxId>,
    used_delays: HashSet<Edge>,
    /// Instances kept out of the plans until they are prepared again (`restart`).
    held: HashSet<FxId>,
    /// Instances lent to a render, kept out of the plans: `true` once handed over.
    lent: HashMap<FxId, bool>,
    /// How instances not made here are laid out, for when they are taken in (`laid_out`).
    known: HashMap<FxId, Layout>,
    /// The monitor fx (X-8), which only the engine's plans run.
    pub(crate) listen: Vec<FxSlot>,
}

impl Default for Rack {
    fn default() -> Self {
        Self::new(builtins())
    }
}

impl Rack {
    pub fn new(factory: FxFactory) -> Self {
        Self {
            factory,
            rate: 0.0,
            fx: HashMap::new(),
            delays: HashMap::new(),
            used_fx: HashSet::new(),
            used_delays: HashSet::new(),
            held: HashSet::new(),
            lent: HashMap::new(),
            known: HashMap::new(),
            listen: Vec::new(),
        }
    }

    /// Makes processors with `factory` from now on; the instances made so far go.
    pub fn set_factory(&mut self, factory: FxFactory) {
        self.factory = factory;
        self.fx.clear();
        self.held.clear();
        self.lent.clear();
    }

    /// Lends the instance of `id` to a render, which runs it on a thread of its own: so that a
    /// plug-in that holds much is not made twice. The first call leaves it out of the plans
    /// compiled from then on (its slot passes its input through) and returns `Waiting`; a call
    /// once no plan holds it hands it over. Compile after the first.
    pub fn lend(&mut self, id: FxId) -> Lend {
        let Some(instance) = self.fx.get_mut(&id) else { return Lend::Absent };
        match self.lent.get(&id) {
            None => {
                self.lent.insert(id, false);
                return Lend::Waiting;
            }
            // Lent already, to another render.
            Some(true) => return Lend::Waiting,
            Some(false) => {}
        }
        let Some(fx) = Rt::get_alone(&mut instance.cell) else { return Lend::Waiting };
        self.lent.insert(id, true);
        let layout = Layout { channels: instance.channels, can: instance.can };
        Lend::Lent(std::mem::replace(fx, Box::new(Away)), layout)
    }

    /// The instance the factory makes for `id` is laid out as `layout` already (one lent by
    /// another rack): it is taken as it is, not tried with one and two channels.
    pub fn laid_out(&mut self, id: FxId, layout: Layout) {
        self.known.insert(id, layout);
    }

    /// Takes back what `lend` handed over, or with `None` lets go of a lend not handed over
    /// yet: prepared again for the plans, laid out as it was, and let back in from the next
    /// compile. False when its slot went meanwhile, or another instance has its place: then
    /// `fx` is dropped here.
    pub fn give_back(&mut self, id: FxId, fx: Option<Box<dyn Fx>>) -> bool {
        let rate = self.rate;
        let handed = self.lent.remove(&id);
        let (Some(true), Some(mut fx), Some(instance)) = (handed, fx, self.fx.get_mut(&id)) else {
            return handed == Some(false);
        };
        let Some(cell) = Rt::get_alone(&mut instance.cell) else { return false };
        fx.set_channels(instance.channels);
        fx.prepare(rate, MAX_BLOCK);
        fx.reset();
        instance.latency = fx.latency();
        *cell = fx;
        true
    }

    /// Whether an instance is lent, or waits to be.
    pub fn lending(&self) -> bool {
        !self.lent.is_empty()
    }

    /// Whether the instance of `id` is lent, or waits to be.
    pub fn lending_of(&self, id: FxId) -> bool {
        self.lent.contains_key(&id)
    }

    /// Takes the instance of `id` out of the rack, once no plan holds it: how a render gives
    /// back the instances it was lent.
    pub fn take(&mut self, id: FxId) -> Option<Box<dyn Fx>> {
        let instance = self.fx.remove(&id)?;
        Arc::try_unwrap(instance.cell).ok().map(|rt| rt.0.into_inner())
    }

    /// Prepares the instance of `id` again, as a plug-in that asked for a restart needs,
    /// and takes in the latency it reports then. It must not be in use while that
    /// happens, so the first call leaves it out of the plans compiled from then on (its
    /// slot passes its input through) and returns false; a call once no plan holds it any
    /// more prepares it, lets it back in and returns true. True too when there is no such
    /// instance. Compile after either.
    pub fn restart(&mut self, id: FxId) -> bool {
        let rate = self.rate;
        let Some(instance) = self.fx.get_mut(&id) else {
            self.held.remove(&id);
            return true;
        };
        if self.held.insert(id) {
            return false;
        }
        let Some(fx) = Rt::get_alone(&mut instance.cell) else { return false };
        if let Some(channels) = instance.relayout.take() {
            fx.set_channels(channels);
            instance.channels = channels;
        }
        fx.prepare(rate, MAX_BLOCK);
        fx.reset();
        instance.latency = fx.latency();
        self.held.remove(&id);
        true
    }

    /// Lets go of the instance of `id`: the next compile asks the factory for a new one, as
    /// for a slot that is new. For a hosted plug-in that is no longer what it was (the
    /// process that hosted it died, and another has been started). The plans that hold the
    /// old instance play it until they are retired; it is dropped with the last of them.
    pub fn forget(&mut self, id: FxId) {
        self.fx.remove(&id);
        self.held.remove(&id);
        self.lent.remove(&id);
    }

    /// What the instance of `id` measures for the window, while there is one.
    pub fn readout(&self, id: FxId) -> Option<Arc<Readout>> {
        self.fx.get(&id).and_then(|i| i.readout.clone())
    }

    /// The readout of node `node` of the board `id`.
    pub fn node_readout(&self, id: FxId, node: u32) -> Option<Arc<Readout>> {
        self.fx.get(&id)?.nodes.iter().find(|(n, _)| *n == node).map(|(_, r)| r.clone())
    }

    /// The rate the instances were prepared for.
    pub(crate) fn rate(&self) -> f64 {
        self.rate
    }

    /// The instances held to be laid out for another channel format, which `restart`
    /// finishes once no plan holds them.
    pub fn relayouts(&self) -> Vec<FxId> {
        self.fx.iter().filter(|(_, i)| i.relayout.is_some()).map(|(id, _)| *id).collect()
    }

    /// Whether `id` is kept out of the plans while it waits to be prepared again.
    pub fn holding(&self, id: FxId) -> bool {
        self.held.contains(&id)
    }

    /// Starts a compile at `rate`. Instances prepared for another rate are dropped.
    pub(crate) fn begin(&mut self, rate: f64) {
        if rate != self.rate {
            self.fx.clear();
            self.delays.clear();
            self.held.clear();
            self.lent.clear();
            self.rate = rate;
        }
        self.used_fx.clear();
        self.used_delays.clear();
    }

    /// Ends a compile: what it did not use goes.
    pub(crate) fn end(&mut self) {
        let (used_fx, used_delays) = (&self.used_fx, &self.used_delays);
        self.fx.retain(|id, _| used_fx.contains(id));
        self.delays.retain(|edge, _| used_delays.contains(edge));
        self.held.retain(|id| used_fx.contains(id));
        let fx = &self.fx;
        self.lent.retain(|id, _| fx.contains_key(id));
    }

    /// The instance for `slot` on a track of `channels`: the one it had, or a new one,
    /// prepared and set up. A slot whose id was already used in this compile (a document
    /// that copied one) gets an instance of its own that is not kept; a hosted plug-in's
    /// passes its input through, as plug-ins load in the background for the slot that owns
    /// the id. One that runs with other channels than the track now wants, and can run
    /// with them, is held out of the plans (its slot passes its input through) until
    /// `restart` lays it out again: the same instance, so its settings stay as they are.
    pub(crate) fn fx(&mut self, slot: &FxSlot, channels: usize) -> Option<Made> {
        let params = param_ids(slot);
        let mut shape = slot.board.as_ref().map(|b| b.shape());
        // A board's plug-ins are instances of their own; the board is made again when one
        // that was loading comes.
        let mut on_board: Vec<(u32, FxCell)> = Vec::new();
        if let (Some(board), Some(shape)) = (&slot.board, &mut shape) {
            for node in board.nodes.iter().filter(|n| matches!(n.kind, FxKind::Plugin { .. })) {
                if let Some(made) = self.fx(&slot.node_slot(node), 2) {
                    shape.push_str(&format!("+{}", node.id));
                    on_board.push((node.id, made.cell));
                }
            }
        }
        let twice = !self.used_fx.insert(slot.id);
        if twice && matches!(slot.kind, FxKind::Plugin { .. }) {
            return None;
        }
        if !twice && (self.held.contains(&slot.id) || self.lent.contains_key(&slot.id)) {
            return None;
        }
        if !twice
            && let Some(instance) = self
                .fx
                .get_mut(&slot.id)
                .filter(|i| i.kind.same_processor(&slot.kind) && i.file == slot.file && i.pads == slot.pads && i.shape == shape)
        {
            let want = layout(channels, instance.can);
            if want != instance.channels {
                instance.relayout = Some(want);
                self.held.insert(slot.id);
                return None;
            }
            instance.relayout = None;
            let (cell, wet, held) = (instance.cell.clone(), instance.wet.clone(), instance.held.clone());
            let (latency, notes, meter) = (instance.latency, instance.notes, instance.meter);
            return Some(Made { cell, wet, held, latency, params, notes, meter });
        }
        let mut fx = match &slot.board {
            Some(board) if slot.kind.name() == BOARD => make_board(board, &|id, node| match node.kind {
                FxKind::Plugin { .. } => {
                    let cell = on_board.iter().find(|(n, _)| *n == id)?.1.clone();
                    Some(Box::new(OnBoard(cell)) as Box<dyn Fx>)
                }
                FxKind::Builtin { .. } => make_builtin_slot(node),
            }),
            _ => (self.factory)(slot)?,
        };
        let (can, now) = match self.known.remove(&slot.id) {
            Some(known) => (known.can, known.channels),
            None => ([fx.set_channels(1), fx.set_channels(2)], 2),
        };
        let runs = layout(channels, can);
        if runs != now {
            fx.set_channels(runs);
        }
        fx.prepare(self.rate, MAX_BLOCK);
        for (id, value) in &params {
            fx.set_param(*id, *value);
        }
        fx.reset();
        let latency = fx.latency();
        let readout = fx.readout();
        let nodes = fx.node_readouts();
        let (notes, meter) = (fx.takes_notes(), fx.only_measures());
        let (cell, wet, held) = (Arc::new(Rt::new(fx)), Arc::new(Reached::default()), Arc::new(Held::default()));
        if !twice {
            let (kind, cell, wet, held) = (slot.kind.clone(), cell.clone(), wet.clone(), held.clone());
            let file = slot.file.clone();
            let instance = Instance {
                kind,
                file,
                pads: slot.pads.clone(),
                cell,
                wet,
                held,
                latency,
                readout,
                nodes,
                shape,
                notes,
                meter,
                channels: runs,
                can,
                relayout: None,
            };
            self.fx.insert(slot.id, instance);
        }
        Some(Made { cell, wet, held, latency, params, notes, meter })
    }

    /// The delay line on `edge`, long enough for `frames`; none when nothing is delayed.
    pub(crate) fn delay(&mut self, edge: Edge, frames: usize) -> Option<DelayCell> {
        if frames == 0 {
            return None;
        }
        self.used_delays.insert(edge);
        if self.delays.get(&edge).is_none_or(|(_, most)| *most < frames) {
            let line = Delay::new(frames);
            let most = line.l.len() - 1;
            self.delays.insert(edge, (Arc::new(Rt::new(line)), most));
        }
        self.delays.get(&edge).map(|(line, _)| line.clone())
    }
}

/// Every parameter of a processor as `set_param` takes it. A built-in Moody knows gets
/// all of its parameters, stored or default, so that one taken out of the document goes
/// back to its default; a board its nodes' too, and their lights. One it does not know (a
/// test's) numbers its stored parameters in name order.
pub(crate) fn param_ids(slot: &FxSlot) -> Vec<(u32, f64)> {
    match &slot.kind {
        FxKind::Builtin { name, params } => {
            match builtin(name) {
                Some(b) => {
                    let mut all: Vec<(u32, f64)> =
                        b.params.iter().map(|p| (p.id, params.get(p.name).copied().unwrap_or(p.default))).collect();
                    if name == BOARD {
                        for node in &slot.board().nodes {
                            all.push((dsp_board::node_param(node.id, dsp_board::ON), if node.on { 1.0 } else { 0.0 }));
                            let FxKind::Builtin { name, params } = &node.kind else { continue };
                            let Some(b) = builtin_or_node(name) else { continue };
                            all.extend(b.params.iter().map(|p| {
                                (dsp_board::node_param(node.id, p.id), params.get(p.name).copied().unwrap_or(p.default))
                            }));
                        }
                        // The control cables' amounts, by their place among the board's.
                        for (place, w) in slot.board().wires.iter().enumerate() {
                            all.push((dsp_board::node_param(dsp_board::WIRES, place as u32), w.amount));
                        }
                    }
                    all
                }
                None => params.values().enumerate().map(|(i, v)| (i as u32, *v)).collect(),
            }
        }
        // A plug-in's settings are in its state, which its host restores.
        FxKind::Plugin { .. } => Vec::new(),
    }
}

/// What `Fx::set_param` calls the parameter of a board's that `key` names: one of its own,
/// a node's value, or a node's light.
pub fn board_param_id(board: &Board, key: &str) -> Option<u32> {
    match Board::parse_key(key) {
        ValueKey::Own(name) => builtin(BOARD)?.param(name).map(|d| d.id),
        ValueKey::Node(node, "on") => board.node(node).map(|_| dsp_board::node_param(node, dsp_board::ON)),
        ValueKey::Node(node, value) => {
            let FxKind::Builtin { name, .. } = &board.node(node)?.kind else { return None };
            builtin_or_node(name)?.param(value).map(|d| dsp_board::node_param(node, d.id))
        }
    }
}
