//! A hosted VST3 plug-in, split as Moody splits every plug-in: [`Vst3Handle`] on the main
//! thread holds the controller and does everything VST3 asks of the UI thread; [`Vst3Fx`] is
//! the processor's audio half. Values go to the processor as parameter changes in its next
//! block, through a lock-free queue; values the processor reports come back to `tick`, which
//! gives them to the controller as VST3 leaves to the host.
//!
//! The values Moody shows and sets are VST3's normalised ones, times the step count of a
//! parameter that has steps (see `ParamInfo`). The plug-in's own text is shown for them.
//!
//! The state Moody keeps is the component's and the controller's together (`pack`): a
//! controller keeps what is not sound, such as an editor's size or page.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rtrb::{Consumer, Producer, RingBuffer};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{ComPtr, ComWrapper};

use super::com::{EventList, Handler, HostApp, Link, ParamChanges, ParamEvent, Stream};
use super::view::Editor;
use super::{AUDIO_MODULE, Module, iid, parse_id, string16};
use crate::editor::{EditorBar, Place};
use crate::handle::{AudioHalf, Backend, PluginFx, from_port, to_port};
use crate::host::{Requests, Waker, as_audio, thread_tag};
use crate::loaded::Loaded;
use crate::{ParamChange, ParamInfo, PluginError, PluginInfo, PortInfo, Tick};
use moody_dsp::fx::Fx;

/// Parameter values one block can carry from the host; more wait for the next block.
const EVENT_CAPACITY: usize = 512;
/// MIDI one block can carry: all the engine sends (`pending`), and of it the notes
/// (`events`).
const NOTE_CAPACITY: usize = moody_dsp::midi::MOST_EVENTS;
/// A channel's controllers in VST3's numbering: 0–127, aftertouch (128), pitch bend (129).
const MIDI_SLOTS: usize = 130;
/// Parameters the processor can report in one block.
const OUTPUT_CAPACITY: usize = 1024;
/// Parameter changes that can wait for `tick` before the newest are dropped.
const CHANGE_CAPACITY: usize = 4096;
/// Frames of silence processed when activated, after which the latency is read.
const PRIME: usize = 64;

/// What tells Moody's state of a VST3 plug-in from bytes of the plug-in's own.
const STATE_MAGIC: &[u8; 4] = b"MVS3";
const STATE_VERSION: u8 = 1;

/// The component's state and the controller's in one: the magic and version, then each as a
/// little-endian `u32` length and its bytes.
fn pack(component: &[u8], controller: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(13 + component.len() + controller.len());
    out.extend_from_slice(STATE_MAGIC);
    out.push(STATE_VERSION);
    for part in [component, controller] {
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
    }
    out
}

/// What `pack` packed. Bytes without its magic are taken as a component's state alone, as a
/// plug-in's own preset would be.
fn unpack(bytes: &[u8]) -> Result<(&[u8], &[u8]), PluginError> {
    let Some(rest) = bytes.strip_prefix(STATE_MAGIC) else { return Ok((bytes, &[])) };
    let bad = || PluginError("its state is cut short".into());
    let (&version, mut rest) = rest.split_first().ok_or_else(bad)?;
    if version != STATE_VERSION {
        return Err(PluginError(format!("its state was saved by a newer Moody (version {version})")));
    }
    let mut part = || -> Result<&[u8], PluginError> {
        let len = u32::from_le_bytes(rest.get(..4).ok_or_else(bad)?.try_into().expect("four bytes")) as usize;
        let bytes = rest.get(4..4 + len).ok_or_else(bad)?;
        rest = &rest[4 + len..];
        Ok(bytes)
    };
    Ok((part()?, part()?))
}

/// The instance both halves share. Dropped with the last half: deactivated by `Vst3Fx`, then
/// disconnected and terminated here.
pub(crate) struct Instance {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: Option<ComPtr<IEditController>>,
    /// The controller is the component itself, so it is initialised and terminated once.
    single: bool,
    /// The component's and the controller's, connected to each other.
    points: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    _host: ComWrapper<HostApp>,
    _handler: ComWrapper<Handler>,
    pub link: Arc<Link>,
    pub info: PluginInfo,
    main_thread: usize,
    /// Activated, so values reach the processor through the audio thread.
    active: AtomicBool,
    /// Rendered offline (`kOffline`), as a render's own instance is; set before `prepare`.
    offline: AtomicBool,
    latency: AtomicUsize,
    /// Seconds as f64 bits.
    tail: AtomicU64,
    /// Each parameter's id and step count (1 for none), sorted, as last listed: what the
    /// audio half takes at `prepare`.
    scales: Mutex<Vec<(u32, f64)>>,
    /// Last, so that the module goes after everything made from it.
    _module: Loaded<Module>,
}

// SAFETY: VST3 plug-ins are made to be called from a UI thread and an audio thread; this crate
// keeps to which call is made where (UI-thread calls only through the !Send handle and
// `prepare` and `Drop`, audio-thread calls only through `Vst3Fx`). The host's objects are only
// called by the plug-in, which may do so from either.
unsafe impl Send for Instance {}
// SAFETY: as for Send.
unsafe impl Sync for Instance {}

/// An object the factory makes, as the interface asked for.
fn create<I: vst3::Interface>(module: &Module, cid: &TUID) -> Option<ComPtr<I>> {
    let mut obj = std::ptr::null_mut();
    // SAFETY: createInstance on the live factory with a class id and an interface id; what it
    // returns is an owned reference or null.
    unsafe {
        if module.factory().createInstance(cid.as_ptr(), iid::<I>(), &mut obj) != kResultOk {
            return None;
        }
        ComPtr::from_raw(obj as *mut I)
    }
}

/// A VST3 plug-in being made on the UI thread from a module opened already (on another
/// thread: VST3 sets no thread for the module's entry and factory), one phase a `step`, so
/// that the window can draw in between: the component created by the factory, then
/// initialised, then its controller made and connected. Creating and initialising are
/// UI-thread calls, and a plug-in may take long over each.
pub(crate) struct Vst3Build {
    module: Loaded<Module>,
    id: String,
    name: String,
    host: Option<ComWrapper<HostApp>>,
    component: Option<ComPtr<IComponent>>,
    initialised: bool,
    _main_thread: PhantomData<*const ()>,
}

impl Vst3Build {
    pub fn new(module: Loaded<Module>, id: &str) -> Vst3Build {
        Vst3Build {
            module,
            id: id.to_owned(),
            name: id.to_owned(),
            host: None,
            component: None,
            initialised: false,
            _main_thread: PhantomData,
        }
    }

    /// The next phase; the handle once the last is done.
    pub fn step(&mut self) -> Result<Option<Vst3Handle>, PluginError> {
        let Some(component) = &self.component else {
            let cid = parse_id(&self.id).ok_or_else(|| PluginError(format!("“{}” is not a VST3 class id", self.id)))?;
            let class = self.module.classes().into_iter().find(|c| c.cid == cid && c.category == AUDIO_MODULE);
            let class = class.ok_or_else(|| PluginError(format!("{} has no plug-in {}", self.module.path.display(), self.id)))?;
            self.name = class.name;
            let host = ComWrapper::new(HostApp);
            self.module.set_host_context(&host);
            let component = create::<IComponent>(&self.module, &cid)
                .ok_or_else(|| PluginError(format!("“{}” could not be created", self.name)))?;
            self.host = Some(host);
            self.component = Some(component);
            return Ok(None);
        };
        let host = self.host.as_ref().expect("made with the component");
        if !self.initialised {
            let context = host.as_com_ref::<FUnknown>().map_or(std::ptr::null_mut(), |c| c.as_ptr());
            // SAFETY: initialize on a component just made, on its UI thread, with our host as
            // its context, which outlives it.
            if unsafe { component.initialize(context) } != kResultOk {
                // Released without terminate, as VST3 has it for a failed initialize.
                self.component = None;
                return Err(PluginError(format!("“{}” failed to initialise", self.name)));
            }
            self.initialised = true;
            return Ok(None);
        }
        let (host, component) = (self.host.take().expect("made"), self.component.take().expect("made"));
        Vst3Handle::wrap(self.module.clone(), &self.id, &self.name, host, component).map(Some)
    }
}

impl Drop for Vst3Build {
    /// A component initialised and never made into an instance is terminated, on its UI
    /// thread.
    fn drop(&mut self) {
        if let Some(component) = self.component.take().filter(|_| self.initialised) {
            // SAFETY: the last use of a component initialised on this thread.
            unsafe { component.terminate() };
        }
    }
}

impl Instance {
    /// The instance around a component made and initialised on this thread: its controller
    /// made, the two connected, and what it is read.
    fn finish(
        module: Loaded<Module>,
        id: &str,
        name: &str,
        host: ComWrapper<HostApp>,
        component: ComPtr<IComponent>,
        link: Arc<Link>,
    ) -> Result<Instance, PluginError> {
        let context = host.as_com_ref::<FUnknown>().map_or(std::ptr::null_mut(), |c| c.as_ptr());
        let (controller, single) = match component.cast::<IEditController>() {
            Some(controller) => (Some(controller), true),
            None => (Self::make_controller(&module, &component, context), false),
        };
        let points = if single {
            None
        } else {
            let pair =
                controller.as_ref().and_then(|c| Some((component.cast::<IConnectionPoint>()?, c.cast::<IConnectionPoint>()?)));
            if let Some((a, b)) = &pair {
                // SAFETY: both sides live, connected on the UI thread; disconnected in Drop.
                unsafe {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                }
            }
            pair
        };
        let handler = ComWrapper::new(Handler { link: link.clone() });
        if let (Some(c), Some(h)) = (&controller, handler.as_com_ref::<IComponentHandler>()) {
            // SAFETY: the controller holds a reference to the handler for as long as it wants.
            unsafe { c.setComponentHandler(h.as_ptr()) };
        }
        let processor = component.cast::<IAudioProcessor>();
        let info = module.plugins().into_iter().find(|p| p.id == id).expect("the class was found");
        let mut instance = Instance {
            processor: match processor {
                Some(p) => p,
                None => {
                    // The instance below would terminate it; without a processor there is none.
                    // SAFETY: as in Drop.
                    unsafe { Self::teardown(&component, controller.as_ref(), single, points.as_ref()) };
                    return Err(PluginError(format!("“{name}” has no audio processor")));
                }
            },
            component,
            controller,
            single,
            points,
            _host: host,
            _handler: handler,
            link,
            info,
            main_thread: thread_tag(),
            active: AtomicBool::new(false),
            offline: AtomicBool::new(false),
            latency: AtomicUsize::new(0),
            tail: AtomicU64::new(0f64.to_bits()),
            scales: Mutex::new(Vec::new()),
            _module: module,
        };
        instance.sync_controller();
        instance.info.audio_inputs = instance.buses(MediaTypes_::kAudio, BusDirections_::kInput);
        instance.info.audio_outputs = instance.buses(MediaTypes_::kAudio, BusDirections_::kOutput);
        instance.info.note_inputs = instance.bus_count(MediaTypes_::kEvent, BusDirections_::kInput);
        instance.info.note_outputs = instance.bus_count(MediaTypes_::kEvent, BusDirections_::kOutput);
        instance.info.judge();
        Ok(instance)
    }

    /// The separate controller the component names, initialised. A plug-in without one has no
    /// parameters or editor for Moody, but still sounds.
    fn make_controller(
        module: &Module,
        component: &ComPtr<IComponent>,
        context: *mut FUnknown,
    ) -> Option<ComPtr<IEditController>> {
        let mut cid: TUID = [0; 16];
        // SAFETY: the component writes its controller's class id into `cid`.
        if unsafe { component.getControllerClassId(&mut cid) } != kResultOk || cid == [0; 16] {
            return None;
        }
        let controller = create::<IEditController>(module, &cid)?;
        // SAFETY: as for the component.
        (unsafe { controller.initialize(context) } == kResultOk).then_some(controller)
    }

    /// Gives the controller the component's state, as VST3 has the host do once both exist.
    fn sync_controller(&self) {
        let Some(controller) = &self.controller else { return };
        let stream = ComWrapper::new(Stream::default());
        let Some(s) = stream.as_com_ref::<IBStream>() else { return };
        // SAFETY: getState and setComponentState on the UI thread with our stream, alive for
        // both calls.
        unsafe {
            if self.component.getState(s.as_ptr()) == kResultOk {
                stream.rewind();
                controller.setComponentState(s.as_ptr());
            }
        }
    }

    pub fn controller_exists(&self) -> bool {
        self.controller.is_some()
    }

    /// The controller's editor view, if it makes one.
    pub fn create_view(&self) -> Option<ComPtr<IPlugView>> {
        let controller = self.controller.as_ref()?;
        // SAFETY: createView on the UI thread; it returns an owned reference or null.
        unsafe { ComPtr::from_raw(controller.createView(ViewType::kEditor)) }
    }

    pub fn is_main_thread(&self) -> bool {
        thread_tag() == self.main_thread && !crate::host::in_audio()
    }

    fn bus_count(&self, media: MediaTypes, dir: BusDirections) -> u32 {
        // SAFETY: getBusCount on the UI thread.
        unsafe { self.component.getBusCount(media as MediaType, dir as BusDirection) }.clamp(0, 64) as u32
    }

    /// The audio buses one way, as they are now.
    fn buses(&self, media: MediaTypes, dir: BusDirections) -> Vec<PortInfo> {
        (0..self.bus_count(media, dir) as i32)
            .filter_map(|i| {
                // SAFETY: getBusInfo on the UI thread with an index below the count and a
                // zeroed struct it fills.
                let mut bus: BusInfo = unsafe { std::mem::zeroed() };
                // SAFETY: as above.
                let ok = unsafe { self.component.getBusInfo(media as MediaType, dir as BusDirection, i, &mut bus) } == kResultOk;
                ok.then(|| PortInfo {
                    name: string16(&bus.name),
                    channels: bus.channelCount.max(0) as u32,
                    main: bus.busType == BusTypes_::kMain as BusType,
                    port_type: match bus.channelCount {
                        1 => Some("mono".into()),
                        2 => Some("stereo".into()),
                        _ => None,
                    },
                })
            })
            .collect()
    }

    /// Asks for mono or stereo (`channels`) on the main buses, keeping the others as they
    /// are. A plug-in that cannot keeps its own, and is met with a mix down or a copy.
    fn arrange(&self, ins: &[PortInfo], outs: &[PortInfo], channels: usize) {
        let arrangements = |dir: BusDirections, ports: &[PortInfo]| -> Vec<SpeakerArrangement> {
            ports
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if p.main {
                        return if channels == 1 { SpeakerArr::kMono } else { SpeakerArr::kStereo };
                    }
                    let mut a: SpeakerArrangement = 0;
                    // SAFETY: getBusArrangement on the UI thread into a value it writes.
                    let ok = unsafe { self.processor.getBusArrangement(dir as BusDirection, i as i32, &mut a) } == kResultOk;
                    if ok { a } else { (1u64 << p.channels.min(63)) - 1 }
                })
                .collect()
        };
        let mut a_in = arrangements(BusDirections_::kInput, ins);
        let mut a_out = arrangements(BusDirections_::kOutput, outs);
        let ptr = |v: &mut Vec<SpeakerArrangement>| if v.is_empty() { std::ptr::null_mut() } else { v.as_mut_ptr() };
        // SAFETY: setBusArrangements on the UI thread while inactive, with arrays of the
        // lengths given.
        unsafe { self.processor.setBusArrangements(ptr(&mut a_in), a_in.len() as i32, ptr(&mut a_out), a_out.len() as i32) };
    }

    /// The parameter each MIDI controller of the first event bus moves, by channel and
    /// controller (128 controllers, pressure, pitch bend: VST3's numbering), as the
    /// controller maps them (`IMidiMapping`); `u32::MAX` for none. UI thread.
    fn midi_map(&self) -> Vec<u32> {
        let mut map = vec![u32::MAX; 16 * MIDI_SLOTS];
        let Some(mapping) = self.controller.as_ref().and_then(|c| c.cast::<IMidiMapping>()) else { return map };
        for ch in 0..16 {
            for cc in 0..MIDI_SLOTS {
                let mut id: ParamID = 0;
                // SAFETY: getMidiControllerAssignment on the UI thread, writing to `id`.
                if unsafe { mapping.getMidiControllerAssignment(0, ch as i16, cc as i16, &mut id) } == kResultOk {
                    map[ch * MIDI_SLOTS + cc] = id;
                }
            }
        }
        map
    }

    /// Turns on the first event input bus, which an instrument plays from. UI thread,
    /// while inactive.
    fn activate_events(&self) -> bool {
        if self.bus_count(MediaTypes_::kEvent, BusDirections_::kInput) == 0 {
            return false;
        }
        // SAFETY: activateBus on the UI thread while inactive.
        unsafe { self.component.activateBus(MediaTypes_::kEvent as MediaType, BusDirections_::kInput as BusDirection, 0, 1) };
        true
    }

    fn activate_bus(&self, dir: BusDirections, index: Option<usize>) {
        if let Some(i) = index {
            // SAFETY: activateBus on the UI thread while inactive.
            unsafe { self.component.activateBus(MediaTypes_::kAudio as MediaType, dir as BusDirection, i as i32, 1) };
        }
    }

    /// # Safety
    /// The last use of these objects, on their UI thread.
    unsafe fn teardown(
        component: &ComPtr<IComponent>,
        controller: Option<&ComPtr<IEditController>>,
        single: bool,
        points: Option<&(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    ) {
        // SAFETY: as the caller promises.
        unsafe {
            if let Some((a, b)) = points {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if let Some(c) = controller {
                c.setComponentHandler(std::ptr::null_mut());
                if !single {
                    c.terminate();
                }
            }
            component.terminate();
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the processor was deactivated by Vst3Fx's drop if it was ever activated; this
        // is the last use of the plug-in, after which its references are released.
        unsafe { Self::teardown(&self.component, self.controller.as_ref(), self.single, self.points.as_ref()) };
    }
}

/// What tells a parameter's value as Moody holds it from the normalised one, by id.
#[derive(Default)]
struct Meta {
    /// Id, step count (1 for none) and units, sorted by id.
    params: Vec<(u32, f64, String)>,
}

impl Meta {
    fn get(&self, id: u32) -> Option<(f64, &str)> {
        let i = self.params.binary_search_by_key(&id, |p| p.0).ok()?;
        Some((self.params[i].1, &self.params[i].2))
    }
}

/// The main-thread half of a hosted VST3 plug-in. Not `Send`: the controller and the setup
/// calls belong to the thread that made it.
pub(crate) struct Vst3Handle {
    pub(super) instance: Arc<Instance>,
    /// Edits the controller reported.
    edits: Consumer<ParamChange>,
    /// Values the processor reported, normalised.
    reported: Consumer<ParamChange>,
    fx: Option<Vst3Fx>,
    meta: RefCell<Meta>,
    pub(super) editor: Option<Editor>,
    /// It said it has no editor when asked for one.
    pub(super) no_editor: Cell<bool>,
}

impl Vst3Handle {
    /// The handle around a component made and initialised on this thread.
    fn wrap(
        module: Loaded<Module>,
        id: &str,
        name: &str,
        host: ComWrapper<HostApp>,
        component: ComPtr<IComponent>,
    ) -> Result<Vst3Handle, PluginError> {
        let (to_audio, from_main) = RingBuffer::new(EVENT_CAPACITY);
        let (edits_in, edits) = RingBuffer::new(CHANGE_CAPACITY);
        let (reports, reported) = RingBuffer::new(CHANGE_CAPACITY);
        let link = Arc::new(Link::new(to_audio, edits_in));
        let instance = Arc::new(Instance::finish(module, id, name, host, component, link)?);
        let fx = Vst3Fx::new(instance.clone(), from_main, reports);
        let handle = Vst3Handle {
            instance,
            edits,
            reported,
            fx: Some(fx),
            meta: RefCell::default(),
            editor: None,
            no_editor: Cell::new(false),
        };
        handle.params();
        Ok(handle)
    }

    fn controller(&self) -> Option<&ComPtr<IEditController>> {
        self.instance.controller.as_ref()
    }

    pub(super) fn link(&self) -> &Arc<Link> {
        &self.instance.link
    }

    /// The step count and units of a parameter, from the last listing.
    fn scale(&self, id: u32) -> Option<(f64, String)> {
        self.meta.borrow().get(id).map(|(s, u)| (s, u.to_owned()))
    }

    /// Each unit's path of names from the root, such as `Oscillators/Osc 1`.
    fn unit_paths(controller: &ComPtr<IEditController>) -> HashMap<UnitID, String> {
        let Some(units) = controller.cast::<IUnitInfo>() else { return HashMap::new() };
        let mut found: HashMap<UnitID, (String, UnitID)> = HashMap::new();
        // SAFETY: IUnitInfo on the UI thread, with indices below its count and a zeroed
        // struct it fills.
        unsafe {
            for i in 0..units.getUnitCount().clamp(0, 4096) {
                let mut unit: UnitInfo = std::mem::zeroed();
                if units.getUnitInfo(i, &mut unit) == kResultOk {
                    found.insert(unit.id, (string16(&unit.name), unit.parentUnitId));
                }
            }
        }
        found
            .keys()
            .map(|&id| {
                let mut names = Vec::new();
                let mut at = id;
                while at != kRootUnitId && names.len() < 16 {
                    let Some((name, parent)) = found.get(&at) else { break };
                    names.push(name.clone());
                    at = *parent;
                }
                names.reverse();
                (id, names.join("/"))
            })
            .collect()
    }
}

impl Backend for Vst3Handle {
    fn info(&self) -> &PluginInfo {
        &self.instance.info
    }

    fn take_fx(&mut self) -> Option<PluginFx> {
        self.fx.take().map(PluginFx::new)
    }

    fn set_offline(&mut self) -> bool {
        self.instance.offline.store(true, Ordering::Relaxed);
        true
    }

    fn params(&self) -> Vec<ParamInfo> {
        let Some(controller) = self.controller() else { return Vec::new() };
        let units = Self::unit_paths(controller);
        use ParameterInfo_::ParameterFlags_::*;
        // SAFETY: the controller's parameter calls on the UI thread, with indices below its
        // count and a zeroed struct it fills.
        let params: Vec<ParamInfo> = unsafe {
            (0..controller.getParameterCount().clamp(0, 1 << 16))
                .filter_map(|i| {
                    let mut p: ParameterInfo = std::mem::zeroed();
                    (controller.getParameterInfo(i, &mut p) == kResultOk).then(|| {
                        let has = |flag: i32| p.flags & flag != 0;
                        let steps = p.stepCount.max(0);
                        let scale = if steps > 0 { steps as f64 } else { 1.0 };
                        ParamInfo {
                            id: p.id,
                            name: string16(&p.title),
                            units: string16(&p.units),
                            module: units.get(&p.unitId).cloned().unwrap_or_default(),
                            min: 0.0,
                            max: scale,
                            default: (p.defaultNormalizedValue.clamp(0.0, 1.0) * scale),
                            stepped: steps > 0,
                            hidden: has(kIsHidden),
                            read_only: has(kIsReadOnly),
                            bypass: has(kIsBypass),
                            automatable: has(kCanAutomate),
                            is_enum: has(kIsList),
                        }
                    })
                })
                .collect()
        };
        let mut meta: Vec<(u32, f64, String)> = params.iter().map(|p| (p.id, p.max, p.units.clone())).collect();
        meta.sort_by_key(|m| m.0);
        meta.dedup_by_key(|m| m.0);
        *self.instance.scales.lock().unwrap_or_else(|e| e.into_inner()) = meta.iter().map(|m| (m.0, m.1)).collect();
        self.meta.borrow_mut().params = meta;
        params
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        let (scale, _) = self.scale(id)?;
        // SAFETY: getParamNormalized on the UI thread.
        Some(unsafe { self.controller()?.getParamNormalized(id) } * scale)
    }

    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        let (scale, units) = self.scale(id)?;
        let mut text: String128 = [0; 128];
        // SAFETY: getParamStringByValue on the UI thread into a String128.
        let ok = unsafe { self.controller()?.getParamStringByValue(id, (value / scale).clamp(0.0, 1.0), &mut text) } == kResultOk;
        let text = ok.then(|| string16(&text))?;
        Some(if units.is_empty() || text.ends_with(units.as_str()) { text } else { format!("{text} {units}") })
    }

    fn param_from_text(&self, id: u32, text: &str) -> Option<f64> {
        let (scale, _) = self.scale(id)?;
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut value = 0.0;
        // SAFETY: getParamValueByString on the UI thread with a nul-terminated string.
        let ok = unsafe { self.controller()?.getParamValueByString(id, wide.as_mut_ptr(), &mut value) } == kResultOk;
        ok.then_some(value * scale)
    }

    /// To the processor's next block, and to the controller at once.
    fn set_param(&mut self, id: u32, value: f64) {
        let scale = self.scale(id).map_or(1.0, |(s, _)| s);
        let normalised = (value / scale).clamp(0.0, 1.0);
        self.link().send(ParamEvent { id, value: normalised });
        if let Some(c) = self.controller() {
            // SAFETY: setParamNormalized on the UI thread; no lock is held, as the plug-in may
            // call back into the handler from it.
            unsafe { c.setParamNormalized(id, normalised) };
        }
    }

    fn save_state(&self) -> Result<Vec<u8>, PluginError> {
        let inst = &self.instance;
        let read = |f: &dyn Fn(*mut IBStream) -> tresult| -> Option<Vec<u8>> {
            let stream = ComWrapper::new(Stream::default());
            let s = stream.as_com_ref::<IBStream>()?;
            (f(s.as_ptr()) == kResultOk).then(|| stream.bytes())
        };
        // SAFETY: getState on the UI thread with a stream alive for the call.
        let component =
            read(&|s| unsafe { inst.component.getState(s) }).ok_or_else(|| PluginError("it failed to save its state".into()))?;
        // A single-component plug-in usually has nothing more to say here.
        let controller = match self.controller() {
            // SAFETY: as above, on the controller.
            Some(c) => read(&|s| unsafe { c.getState(s) }).unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(pack(&component, &controller))
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError> {
        let (component, controller) = unpack(bytes)?;
        let inst = &self.instance;
        let stream = ComWrapper::new(Stream::reading(component));
        let s = stream.as_com_ref::<IBStream>().expect("a stream is an IBStream");
        // SAFETY: setState on the UI thread with a stream alive for the call.
        if unsafe { inst.component.setState(s.as_ptr()) } != kResultOk {
            return Err(PluginError("it could not load that state".into()));
        }
        if let Some(c) = self.controller() {
            stream.rewind();
            // SAFETY: setComponentState and setState on the UI thread with streams alive for
            // the calls.
            unsafe {
                c.setComponentState(s.as_ptr());
                if !controller.is_empty() {
                    let own = ComWrapper::new(Stream::reading(controller));
                    if let Some(o) = own.as_com_ref::<IBStream>() {
                        c.setState(o.as_ptr());
                    }
                }
            }
        }
        Ok(())
    }

    fn latency(&self) -> usize {
        self.instance.latency.load(Ordering::Relaxed)
    }

    fn channels(&self) -> Option<u32> {
        let outs = self.instance.buses(MediaTypes_::kAudio, BusDirections_::kOutput);
        outs.iter().find(|p| p.main).or(outs.first()).map(|p| p.channels)
    }

    fn tick(&mut self) -> Tick {
        let r = &self.instance.link.requests;
        let active = self.instance.active.load(Ordering::Acquire);
        // A latency is read when the processor is activated, so a new one needs a restart.
        let latency_changed = Requests::take(&r.latency_changed);
        if latency_changed && active {
            r.restart.store(true, Ordering::Release);
        }
        let params_changed = r.params_rescan.swap(0, Ordering::AcqRel) != 0;
        if params_changed {
            self.params();
        }
        let mut tick = Tick {
            restart: r.restart.load(Ordering::Acquire),
            latency_changed,
            params_changed,
            state_dirty: Requests::take(&r.state_dirty),
            param_changes: Vec::new(),
            editor_closed: false,
            space: 0,
            bypass: 0,
            keys: Vec::new(),
            replace: None,
        };
        let scaled = |meta: &Meta, change: ParamChange| match change {
            ParamChange::Value { id, value } => ParamChange::Value { id, value: value * meta.get(id).map_or(1.0, |m| m.0) },
            other => other,
        };
        // What the processor reports, the controller is told, as VST3 leaves to the host.
        while let Ok(change) = self.reported.pop() {
            if let (ParamChange::Value { id, value }, Some(c)) = (change, self.instance.controller.as_ref()) {
                // SAFETY: setParamNormalized on the UI thread.
                unsafe { c.setParamNormalized(id, value) };
            }
            tick.param_changes.push(scaled(&self.meta.borrow(), change));
        }
        while let Ok(change) = self.edits.pop() {
            tick.param_changes.push(scaled(&self.meta.borrow(), change));
        }
        self.tick_editor(&mut tick);
        tick
    }

    /// VST3 editors on macOS run on the host's run loop: no timers to fire.
    fn next_timer(&self) -> Option<std::time::Instant> {
        None
    }

    fn set_waker(&self, waker: Option<Waker>) {
        self.instance.link.set_waker(waker);
    }

    fn audio_alive(&self) -> bool {
        self.fx.is_none() && Arc::strong_count(&self.instance) > 1
    }

    /// VST3 has no way to say so.
    fn host_misbehaviour(&self) -> u32 {
        0
    }

    fn has_editor(&self) -> bool {
        Vst3Handle::has_editor(self)
    }

    fn editor_is_open(&self) -> bool {
        self.editor.is_some()
    }

    fn open_editor(&mut self, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<(), PluginError> {
        Vst3Handle::open_editor(self, title, place, bar)
    }

    fn set_editor_bar(&mut self, bar: &EditorBar) {
        Vst3Handle::set_editor_bar(self, bar)
    }

    fn close_editor(&mut self) {
        Vst3Handle::close_editor(self)
    }

    fn editor_place(&self) -> Option<Place> {
        Vst3Handle::editor_place(self)
    }

    fn editor_title(&self) -> Option<&str> {
        self.editor.as_ref().map(|e| e.title.as_str())
    }

    #[cfg(target_os = "macos")]
    fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        Vst3Handle::editor_window(self)
    }
}

impl Drop for Vst3Handle {
    /// The editor goes first: its window must never outlive the plug-in.
    fn drop(&mut self) {
        self.close_editor();
    }
}

/// Buffers for one bus, sized to the largest block.
struct Bus {
    channels: Vec<Vec<f32>>,
    ptrs: Vec<*mut f32>,
}

impl Bus {
    fn new(channels: u32, frames: usize) -> Bus {
        let mut channels: Vec<Vec<f32>> = (0..channels).map(|_| vec![0.0; frames]).collect();
        let ptrs = channels.iter_mut().map(|c| c.as_mut_ptr()).collect();
        Bus { channels, ptrs }
    }

    fn vst(&mut self) -> AudioBusBuffers {
        AudioBusBuffers {
            numChannels: self.ptrs.len() as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 { channelBuffers32: self.ptrs.as_mut_ptr() },
        }
    }
}

/// The audio-thread half of a hosted VST3 plug-in: the processor.
///
/// `prepare` sets it up and activates it, which VST3 asks for on the UI thread: call it from
/// the thread that made the handle. Drop it off the audio thread too.
pub(crate) struct Vst3Fx {
    instance: Arc<Instance>,
    from_main: Consumer<ParamEvent>,
    reports: Producer<ParamChange>,
    /// The instance's step counts, as at `prepare`.
    scales: Vec<(u32, f64)>,
    input: ComWrapper<ParamChanges>,
    output: ComWrapper<ParamChanges>,
    context: ProcessContext,
    rate: f64,
    max_block: usize,
    active: bool,
    processing: bool,
    ins: Vec<Bus>,
    outs: Vec<Bus>,
    in_vst: Vec<AudioBusBuffers>,
    out_vst: Vec<AudioBusBuffers>,
    main_in: Option<usize>,
    main_out: Option<usize>,
    steady_time: i64,
    /// `kRealtime` or `kOffline`, as at `prepare`.
    mode: i32,
    /// The channels asked of its main buses (`set_channels`), and whether they were
    /// asked for again since it was activated.
    channels: usize,
    relaid: bool,
    /// The note events of the next block, and the MIDI waiting for `process`, frames
    /// counted from `from`.
    events: ComWrapper<EventList>,
    pending: Vec<moody_dsp::midi::MidiEvent>,
    from: u32,
    /// It has an event input, turned on at `prepare`.
    takes_notes: bool,
    /// Which parameter each controller moves (`Instance::midi_map`).
    midi_map: Vec<u32>,
}

// SAFETY: the raw pointers are into buffers this struct owns; the change lists are used by
// whichever thread owns this, one at a time; the instance is shared under VST3's threading
// rules (see Instance).
unsafe impl Send for Vst3Fx {}

impl Vst3Fx {
    fn new(instance: Arc<Instance>, from_main: Consumer<ParamEvent>, reports: Producer<ParamChange>) -> Vst3Fx {
        Vst3Fx {
            instance,
            from_main,
            reports,
            scales: Vec::new(),
            input: ComWrapper::new(ParamChanges::new(EVENT_CAPACITY)),
            output: ComWrapper::new(ParamChanges::new(OUTPUT_CAPACITY)),
            // SAFETY: a ProcessContext is plain numbers, for which zero is valid.
            context: unsafe { std::mem::zeroed() },
            rate: 0.0,
            max_block: 0,
            active: false,
            processing: false,
            ins: Vec::new(),
            outs: Vec::new(),
            in_vst: Vec::new(),
            out_vst: Vec::new(),
            main_in: None,
            main_out: None,
            steady_time: 0,
            mode: c_enum(ProcessModes_::kRealtime),
            channels: 2,
            relaid: false,
            events: ComWrapper::new(EventList::new(NOTE_CAPACITY)),
            pending: Vec::with_capacity(NOTE_CAPACITY),
            from: 0,
            takes_notes: false,
            midi_map: Vec::new(),
        }
    }

    fn deactivate(&mut self) {
        let inst = &self.instance;
        if self.processing {
            // SAFETY: setProcessing may be called from either thread; the audio thread is not
            // running this processor now (prepare and drop are not concurrent with process).
            as_audio(|| unsafe { inst.processor.setProcessing(0) });
            self.processing = false;
        }
        if self.active {
            // SAFETY: setActive on the UI thread, after processing stopped.
            unsafe { inst.component.setActive(0) };
            self.active = false;
            inst.active.store(false, Ordering::Release);
        }
    }

    fn start_processing(&mut self) {
        if !self.processing {
            let inst = &self.instance;
            // SAFETY: setProcessing on an active processor. What it answers does not matter:
            // many say they do not implement it, and process all the same.
            as_audio(|| unsafe { inst.processor.setProcessing(1) });
            self.processing = true;
        }
    }

    fn take_from_main(&mut self) {
        while let Ok(e) = self.from_main.pop() {
            self.input.set(e.id, e.value);
        }
    }

    /// Calls `process` for `frames` frames already in the buffers, with the changes in
    /// `input`, and passes on what the processor reports. Whether it went well.
    fn call(&mut self, frames: usize) -> bool {
        let ptr = |v: &mut Vec<AudioBusBuffers>| if v.is_empty() { std::ptr::null_mut() } else { v.as_mut_ptr() };
        // The project time is the transport's (`transport`); the continuous one counts on.
        self.context.continousTimeSamples = self.steady_time;
        self.context.state |= context_state(ProcessContext_::StatesAndFlags_::kContTimeValid);
        let mut data = ProcessData {
            processMode: self.mode,
            symbolicSampleSize: c_enum(SymbolicSampleSizes_::kSample32),
            numSamples: frames as i32,
            numInputs: self.in_vst.len() as i32,
            numOutputs: self.out_vst.len() as i32,
            inputs: ptr(&mut self.in_vst),
            outputs: ptr(&mut self.out_vst),
            inputParameterChanges: self.input.as_com_ref::<IParameterChanges>().map_or(std::ptr::null_mut(), |r| r.as_ptr()),
            outputParameterChanges: self.output.as_com_ref::<IParameterChanges>().map_or(std::ptr::null_mut(), |r| r.as_ptr()),
            inputEvents: match self.events.is_empty() {
                true => std::ptr::null_mut(),
                false => self.events.as_com_ref::<IEventList>().map_or(std::ptr::null_mut(), |r| r.as_ptr()),
            },
            outputEvents: std::ptr::null_mut(),
            processContext: &mut self.context,
        };
        let inst = &self.instance;
        // SAFETY: process on the audio thread of an active, processing plug-in, with buffers of
        // at least `frames` frames for every bus it declared and lists alive for the call.
        let status = as_audio(|| unsafe { inst.processor.process(&mut data) });
        self.input.clear();
        self.events.clear();
        let reports = &mut self.reports;
        self.output.each(|id, value| {
            let _ = reports.push(ParamChange::Value { id, value });
        });
        self.output.clear();
        status == kResultOk
    }

    /// Delivers values that wait for the processor with a block of no frames, as VST3 allows.
    fn flush(&mut self) {
        self.take_from_main();
        if self.input.is_empty() {
            return;
        }
        self.start_processing();
        self.call(0);
    }

    /// A block through the processor: a stereo pair, or one channel when `r` is none.
    fn process_block(&mut self, l: &mut [f32], r: Option<&mut [f32]>, at: usize) {
        let frames = l.len();
        self.take_from_main();
        // This chunk's share of the MIDI: notes as events, controllers as the parameters
        // the plug-in maps them to, from the chunk's start.
        let (from, to) = (self.from as usize + at, self.from as usize + at + frames);
        for e in self.pending.iter().filter(|e| (from..to).contains(&(e.frame as usize))) {
            let (status, ch) = (e.bytes[0] & 0xf0, (e.bytes[0] & 15) as usize);
            let (slot, value) = match status {
                0x80 | 0x90 => {
                    self.events.push_note((e.frame as usize - from) as i32, e.bytes);
                    continue;
                }
                0xb0 => (e.bytes[1] as usize & 127, e.bytes[2] as f64 / 127.0),
                0xd0 => (128, e.bytes[1] as f64 / 127.0),
                0xe0 => (129, (e.bytes[1] as u16 | (e.bytes[2] as u16) << 7) as f64 / 16383.0),
                _ => continue,
            };
            if let Some(&id) = self.midi_map.get(ch * MIDI_SLOTS + slot).filter(|id| **id != u32::MAX) {
                self.input.set(id, value);
            }
        }
        if let Some(i) = self.main_in {
            to_port(&mut self.ins[i].channels, l, r.as_deref());
        }
        for (i, bus) in self.ins.iter_mut().enumerate() {
            if Some(i) != self.main_in {
                bus.channels.iter_mut().for_each(|c| c[..frames].fill(0.0));
            }
        }
        let ok = self.call(frames);
        self.steady_time += frames as i64;
        let out = self.main_out.filter(|_| ok).map(|i| self.outs[i].channels.as_slice());
        from_port(out.unwrap_or(&[]), l, r);
    }
}

impl Fx for Vst3Fx {
    fn prepare(&mut self, rate: f64, max_block: usize) {
        let inst = self.instance.clone();
        debug_assert!(
            inst.is_main_thread(),
            "{} is prepared on a thread other than the one that made it: VST3 sets up on the UI thread",
            inst.info.name
        );
        let restart = Requests::take(&inst.link.requests.restart);
        let relaid = std::mem::take(&mut self.relaid);
        if self.active && !restart && !relaid && rate == self.rate && max_block <= self.max_block {
            return;
        }
        // What waits for the processor reaches it before it goes down: a new latency, say.
        if self.active {
            self.flush();
        }
        self.deactivate();
        let max_block = max_block.max(1);
        let (kin, kout) = (BusDirections_::kInput, BusDirections_::kOutput);
        let ins = inst.buses(MediaTypes_::kAudio, kin);
        let outs = inst.buses(MediaTypes_::kAudio, kout);
        inst.arrange(&ins, &outs, self.channels);
        // The buses as the arrangement left them.
        let ins = inst.buses(MediaTypes_::kAudio, kin);
        let outs = inst.buses(MediaTypes_::kAudio, kout);
        self.main_in = ins.iter().position(|p| p.main).or((!ins.is_empty()).then_some(0));
        self.main_out = outs.iter().position(|p| p.main).or((!outs.is_empty()).then_some(0));
        inst.activate_bus(kin, self.main_in);
        inst.activate_bus(kout, self.main_out);
        self.takes_notes = inst.activate_events();
        self.midi_map = if self.takes_notes { inst.midi_map() } else { Vec::new() };
        self.ins = ins.iter().map(|p| Bus::new(p.channels, max_block)).collect();
        self.outs = outs.iter().map(|p| Bus::new(p.channels, max_block)).collect();
        self.in_vst = self.ins.iter_mut().map(Bus::vst).collect();
        self.out_vst = self.outs.iter_mut().map(Bus::vst).collect();
        self.rate = rate;
        self.max_block = max_block;
        self.mode = match inst.offline.load(Ordering::Relaxed) {
            true => c_enum(ProcessModes_::kOffline),
            false => c_enum(ProcessModes_::kRealtime),
        };
        let mut setup = ProcessSetup {
            processMode: self.mode,
            symbolicSampleSize: c_enum(SymbolicSampleSizes_::kSample32),
            maxSamplesPerBlock: max_block as i32,
            sampleRate: rate,
        };
        // SAFETY: the setup calls on the UI thread while inactive, in the order VST3 gives.
        let ok = unsafe {
            inst.processor.canProcessSampleSize(c_enum(SymbolicSampleSizes_::kSample32)) == kResultOk
                && inst.processor.setupProcessing(&mut setup) == kResultOk
                && inst.component.setActive(1) == kResultOk
        };
        if !ok {
            return;
        }
        self.active = true;
        self.context.sampleRate = rate;
        // Some say their latency only once they have processed, without asking for a restart
        // (Helix Native: 0 when activated, 16 after a block): a block of silence first.
        self.start_processing();
        self.call(PRIME.min(max_block));
        // SAFETY: the latency and tail are read on the UI thread once active.
        let (latency, tail) = unsafe { (inst.processor.getLatencySamples(), inst.processor.getTailSamples()) };
        inst.latency.store(latency as usize, Ordering::Relaxed);
        let tail = if tail == kInfiniteTail { f64::INFINITY } else { tail as f64 / rate };
        inst.tail.store(tail.to_bits(), Ordering::Relaxed);
        // What it said while being set up is what was just read.
        Requests::take(&inst.link.requests.latency_changed);
        self.scales = inst.scales.lock().unwrap_or_else(|e| e.into_inner()).clone();
        self.context.sampleRate = rate;
        inst.active.store(true, Ordering::Release);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if !self.active || l.len() != r.len() {
            return;
        }
        self.start_processing();
        let block = self.max_block;
        for (n, (l, r)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
            self.process_block(l, Some(r), n * block);
        }
        self.pending.clear();
    }

    /// One channel straight to mono buses, or on both sides of stereo ones and summed.
    fn process_mono(&mut self, x: &mut [f32], _: &mut [f32]) {
        if !self.active {
            return;
        }
        self.start_processing();
        let block = self.max_block;
        for (n, x) in x.chunks_mut(block).enumerate() {
            self.process_block(x, None, n * block);
        }
        self.pending.clear();
    }

    fn takes_notes(&self) -> bool {
        self.takes_notes
    }

    fn notes(&mut self, events: &[moody_dsp::midi::MidiEvent], from: u32) {
        self.pending.clear();
        moody_dsp::midi::keep_ends(events, self.pending.capacity(), &mut self.pending);
        self.from = from;
    }

    /// The process context: tempo, signature, where the song is in quarter notes and
    /// where its bar began, playing or not, and the loop.
    fn transport(&mut self, t: &moody_dsp::midi::Transport) {
        use ProcessContext_::StatesAndFlags_::*;
        let c = &mut self.context;
        let mut state = kTempoValid | kTimeSigValid | kProjectTimeMusicValid | kBarPositionValid;
        if t.playing {
            state |= kPlaying;
        }
        if let Some((a, b)) = t.looping {
            state |= kCycleActive | kCycleValid;
            (c.cycleStartMusic, c.cycleEndMusic) = (a, b);
        }
        c.state = context_state(state);
        c.tempo = t.bpm;
        c.projectTimeMusic = t.beat;
        c.barPositionMusic = t.bar_beat;
        c.timeSigNumerator = t.signature.0 as i32;
        c.timeSigDenominator = t.signature.1 as i32;
        c.projectTimeSamples = (t.secs * self.rate).round() as i64;
    }

    /// Mono or stereo main buses through `setBusArrangements`, which VST3 takes only while
    /// inactive: it is deactivated first, and the next `prepare` sets it up again. Whether
    /// the main output bus has `channels` once asked.
    fn set_channels(&mut self, channels: usize) -> bool {
        let inst = self.instance.clone();
        let (kin, kout) = (BusDirections_::kInput, BusDirections_::kOutput);
        let main = |ports: &[PortInfo]| ports.iter().find(|p| p.main).or(ports.first()).map(|p| p.channels as usize);
        let fits = || main(&inst.buses(MediaTypes_::kAudio, kout)) == Some(channels);
        if channels == self.channels && fits() {
            return true;
        }
        if self.active {
            self.flush();
        }
        self.deactivate();
        self.channels = channels;
        self.relaid = true;
        inst.arrange(&inst.buses(MediaTypes_::kAudio, kin), &inst.buses(MediaTypes_::kAudio, kout), channels);
        fits()
    }

    fn latency(&self) -> usize {
        self.instance.latency.load(Ordering::Relaxed)
    }

    fn tail(&self) -> f64 {
        f64::from_bits(self.instance.tail.load(Ordering::Relaxed))
    }

    /// VST3 has no reset of its own; stopping and starting processing is what it suggests.
    fn reset(&mut self) {
        if self.active && self.processing {
            let inst = &self.instance;
            // SAFETY: setProcessing on the audio thread of an active processor.
            as_audio(|| unsafe {
                inst.processor.setProcessing(0);
                inst.processor.setProcessing(1);
            });
        }
    }

    fn set_param(&mut self, id: u32, value: f64) {
        let scale = self.scales.binary_search_by_key(&id, |s| s.0).map_or(1.0, |i| self.scales[i].1);
        self.input.set(id, (value / scale).clamp(0.0, 1.0));
    }

    fn idle(&mut self) {
        if self.active {
            self.flush();
        }
    }
}

impl AudioHalf for Vst3Fx {
    fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for Vst3Fx {
    fn drop(&mut self) {
        self.deactivate();
    }
}

// The SDK's enums are C enums: `i32` under MSVC, `u32` elsewhere, so a cast that one
// platform needs is one the other does not.

/// `ProcessContext::state` from its flags.
#[allow(clippy::unnecessary_cast)]
fn context_state(flags: ProcessContext_::StatesAndFlags) -> u32 {
    flags as u32
}

/// A mode or sample size, as the `int32` fields that hold them.
#[allow(clippy::unnecessary_cast)]
fn c_enum(value: ProcessModes) -> i32 {
    value as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_states_come_back_out_of_the_container() {
        let packed = pack(b"component", b"ctl");
        assert_eq!(&packed[..4], b"MVS3");
        assert_eq!(unpack(&packed).unwrap(), (&b"component"[..], &b"ctl"[..]));
        assert_eq!(unpack(&pack(b"", b"")).unwrap(), (&b""[..], &b""[..]));
        assert_eq!(unpack(b"raw preset").unwrap(), (&b"raw preset"[..], &b""[..]), "bytes of the plug-in's own");
        assert!(unpack(&packed[..packed.len() - 1]).is_err());
        assert!(unpack(b"MVS3\x07").unwrap_err().0.contains("newer"));
    }
}
