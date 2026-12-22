//! The CLAP backend: a hosted CLAP plug-in, split as CLAP splits it: [`ClapHandle`] lives on
//! the main thread and owns the instance; [`ClapFx`] is its audio half and implements [`Fx`].
//!
//! The two talk through lock-free queues: parameter values set on the handle reach the audio
//! thread as CLAP events, and values the plug-in reports from `process` come back to `tick`.
//!
//! The editor (`clap.gui`) is the handle's too, in `editor.rs`, as it needs the main thread;
//! the timers editors register (`clap.timer-support`) fire from `tick`.

use std::ffi::{CString, c_char, c_void};
use std::marker::PhantomData;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
use clap_sys::ext::audio_ports_config::*;
use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_plugin_gui};
use clap_sys::ext::latency::*;
use clap_sys::ext::note_ports::*;
use clap_sys::ext::params::*;
use clap_sys::ext::render::{CLAP_EXT_RENDER, CLAP_RENDER_OFFLINE, clap_plugin_render};
use clap_sys::ext::state::*;
use clap_sys::ext::tail::*;
use clap_sys::ext::timer_support::{CLAP_EXT_TIMER_SUPPORT, clap_plugin_timer_support};
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::*;
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::clap_version_is_compatible;
use rtrb::{Consumer, Producer, RingBuffer};

use crate::bundle::{self, Bundle};
use crate::editor::{Editor, EditorBar, Place};
use crate::handle::{AudioHalf, Backend, PluginFx, from_port, to_port};
use crate::host::{Host, Requests, Waker, as_audio};
use crate::loaded::Loaded;
use crate::{ParamInfo, PluginError, PluginInfo, PortInfo};
use moody_dsp::fx::Fx;
use moody_model::PluginFormat;

/// Parameter events one block can carry from the host; more wait for the next block.
const EVENT_CAPACITY: usize = 512;
/// Parameter changes from the plug-in that can wait for `tick` before the oldest are dropped.
const CHANGE_CAPACITY: usize = 4096;

/// A parameter value on its way to the audio thread.
#[derive(Debug, Clone, Copy)]
struct ParamEvent {
    id: u32,
    value: f64,
}

/// What the plug-in reported about its parameters, from its own editor or its processing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParamChange {
    Value {
        id: u32,
        value: f64,
    },
    /// The user started dragging a control, so the changes until `End` are one gesture.
    Begin {
        id: u32,
    },
    End {
        id: u32,
    },
}

/// What happened since the last `tick`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tick {
    /// The plug-in must be re-activated: call `prepare` on its `ClapFx` again (off the audio
    /// thread) to do so. Latency and port changes take effect then.
    pub restart: bool,
    /// The latency changed; it is re-read on the next activation.
    pub latency_changed: bool,
    /// The parameter list or values changed in a way that needs `params` read again.
    pub params_changed: bool,
    /// The plug-in's state changed outside parameters, so the project has unsaved changes.
    pub state_dirty: bool,
    pub param_changes: Vec<ParamChange>,
    /// Its editor went: closed by the user or by the plug-in.
    pub editor_closed: bool,
    /// Presses of Space in its editor window that the plug-in did not use: the transport's.
    pub space: u32,
    /// Presses of the bypass switch in its editor's host bar.
    pub bypass: u32,
    /// What was chosen in the menu under the host bar's name to take the plug-in's place:
    /// a kind for `fx.replace`.
    pub replace: Option<String>,
    /// Keys pressed with ⌘ in its editor window that the plug-in did not use, as the keymap
    /// writes them (`cmd+s`): Moody's own. Only from an editor in a helper process; in this
    /// one they go on to the menu bar by themselves.
    pub keys: Vec<String>,
}

/// The extensions of a plug-in, read once after `init`.
pub(crate) struct Extensions {
    pub gui: *const clap_plugin_gui,
    timer: *const clap_plugin_timer_support,
    params: *const clap_plugin_params,
    state: *const clap_plugin_state,
    latency: *const clap_plugin_latency,
    tail: *const clap_plugin_tail,
    audio_ports: *const clap_plugin_audio_ports,
    audio_ports_config: *const clap_plugin_audio_ports_config,
    note_ports: *const clap_plugin_note_ports,
}

/// The instance both halves share. Dropped with the last half: deactivated by `ClapFx` and
/// destroyed here.
pub(crate) struct Instance {
    pub plugin: *const clap_plugin,
    pub ext: Extensions,
    pub host: Box<Host>,
    pub info: PluginInfo,
    /// Activated, so parameter values go through the audio thread rather than `flush`.
    active: AtomicBool,
    latency: AtomicUsize,
    /// Seconds as f64 bits.
    tail: AtomicU64,
    rate_bits: AtomicU64,
    _bundle: Loaded<Bundle>,
}

// SAFETY: CLAP plug-ins are made to be called from a main thread and an audio thread; this
// crate keeps to which call is made where (main-thread calls only through the !Send handle and
// `prepare`, audio-thread calls only through `ClapFx`). The host box is only read by the plug-in.
unsafe impl Send for Instance {}
// SAFETY: as for Send.
unsafe impl Sync for Instance {}

/// A plug-in its factory created and that is not initialised yet: the first of the two
/// main-thread phases of making one (see `ClapBuild`).
struct Created {
    plugin: *const clap_plugin,
    host: Box<Host>,
    desc: clap_plugin_descriptor,
}

impl Instance {
    fn new(bundle: Loaded<Bundle>, id: &str) -> Result<Instance, PluginError> {
        let created = Self::create(&bundle, id)?;
        Self::init(bundle, created)
    }

    /// Creates the plug-in with the factory, on the thread that becomes its main thread.
    /// CLAP's factory may be called from any thread, but common wrappers set up their own
    /// main thread when they make their processor here, so it is kept to the main thread.
    fn create(bundle: &Bundle, id: &str) -> Result<Created, PluginError> {
        let desc = bundle
            .descriptors()
            .into_iter()
            .find(|d| bundle::string(d.id) == id)
            .copied()
            .ok_or_else(|| PluginError(format!("{} has no plug-in {id}", bundle.path.display())))?;
        if !clap_version_is_compatible(desc.clap_version) {
            return Err(PluginError(format!("{id} is made for an incompatible CLAP version")));
        }
        let host = Host::new(&bundle::string(desc.name));
        let c_id = CString::new(id).map_err(|_| PluginError("id has a nul byte".into()))?;
        // SAFETY: the factory is valid while the bundle is loaded; the host box outlives the
        // instance, which is destroyed in Drop (or by `init` or `ClapBuild`) before the box is.
        let plugin = unsafe {
            let f = &*bundle.factory;
            let create = f.create_plugin.ok_or_else(|| PluginError("the factory cannot create plug-ins".into()))?;
            create(bundle.factory, &host.clap, c_id.as_ptr())
        };
        if plugin.is_null() {
            return Err(PluginError(format!("{id} could not be created")));
        }
        Ok(Created { plugin, host, desc })
    }

    /// Initialises a created plug-in (`init` is a main-thread call) and reads what it is.
    fn init(bundle: Loaded<Bundle>, created: Created) -> Result<Instance, PluginError> {
        let Created { plugin, host, desc } = created;
        // SAFETY: a plug-in just created by its factory, on this (its main) thread.
        unsafe {
            let p = &*plugin;
            if !p.init.is_some_and(|init| init(plugin)) {
                if let Some(destroy) = p.destroy {
                    destroy(plugin);
                }
                return Err(PluginError(format!("{} failed to initialise", bundle::string(desc.id))));
            }
        }
        let ext = Extensions {
            gui: extension(plugin, CLAP_EXT_GUI.as_ptr()),
            timer: extension(plugin, CLAP_EXT_TIMER_SUPPORT.as_ptr()),
            params: extension(plugin, CLAP_EXT_PARAMS.as_ptr()),
            state: extension(plugin, CLAP_EXT_STATE.as_ptr()),
            latency: extension(plugin, CLAP_EXT_LATENCY.as_ptr()),
            tail: extension(plugin, CLAP_EXT_TAIL.as_ptr()),
            audio_ports: extension(plugin, CLAP_EXT_AUDIO_PORTS.as_ptr()),
            audio_ports_config: extension(plugin, CLAP_EXT_AUDIO_PORTS_CONFIG.as_ptr()),
            note_ports: extension(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()),
        };
        let mut info = descriptor_info(&bundle, &desc);
        let mut instance = Instance {
            plugin,
            ext,
            host,
            info: info.clone(),
            active: AtomicBool::new(false),
            latency: AtomicUsize::new(0),
            tail: AtomicU64::new(0f64.to_bits()),
            rate_bits: AtomicU64::new(48000f64.to_bits()),
            _bundle: bundle,
        };
        info.audio_inputs = instance.ports(true);
        info.audio_outputs = instance.ports(false);
        (info.note_inputs, info.note_outputs) = instance.note_ports();
        info.judge();
        instance.info = info;
        Ok(instance)
    }

    fn plugin(&self) -> &clap_plugin {
        // SAFETY: valid from creation until Drop destroys it.
        unsafe { &*self.plugin }
    }

    /// Main thread.
    fn ports(&self, input: bool) -> Vec<PortInfo> {
        // SAFETY: the extension table, null or the plug-in's, lives as long as the plug-in.
        let Some(ext) = (unsafe { self.ext.audio_ports.as_ref() }) else { return Vec::new() };
        let (Some(count), Some(get)) = (ext.count, ext.get) else { return Vec::new() };
        // SAFETY: the extension's functions on the live plug-in, from the main thread; `info`
        // is a writable struct that the plug-in fills.
        unsafe {
            (0..count(self.plugin, input).min(64))
                .filter_map(|i| {
                    let mut info: clap_audio_port_info = std::mem::zeroed();
                    get(self.plugin, i, input, &mut info).then(|| PortInfo {
                        name: bundle::string_from(&info.name),
                        channels: info.channel_count,
                        main: info.flags & CLAP_AUDIO_PORT_IS_MAIN != 0,
                        port_type: (!info.port_type.is_null()).then(|| bundle::string(info.port_type)),
                    })
                })
                .collect()
        }
    }

    /// The channels of the main input and output ports as they are now.
    pub(crate) fn main_channels(&self) -> (Option<u32>, Option<u32>) {
        let main = |ports: Vec<PortInfo>| ports.iter().find(|p| p.main).or(ports.first()).map(|p| p.channels);
        (main(self.ports(true)), main(self.ports(false)))
    }

    /// Selects the first configuration of `clap.audio-ports-config` whose main ports have
    /// `channels`, unless the ports have them already. Whether they have them now. On the
    /// main thread, while deactivated.
    fn choose_channels(&self, channels: u32) -> bool {
        let fits = |(i, o): (Option<u32>, Option<u32>)| o == Some(channels) && i.is_none_or(|i| i == channels);
        if fits(self.main_channels()) {
            return true;
        }
        // SAFETY: the extension table lives as long as the plug-in; count, get and select on
        // the main thread, select while deactivated, as the caller sees to.
        unsafe {
            let Some(ext) = self.ext.audio_ports_config.as_ref() else { return false };
            let (Some(count), Some(get), Some(select)) = (ext.count, ext.get, ext.select) else { return false };
            for index in 0..count(self.plugin).min(64) {
                let mut config: clap_audio_ports_config = std::mem::zeroed();
                if !get(self.plugin, index, &mut config) {
                    continue;
                }
                let output = config.has_main_output && config.main_output_channel_count == channels;
                let input = !config.has_main_input || config.main_input_channel_count == channels;
                if output && input && select(self.plugin, config.id) {
                    return fits(self.main_channels());
                }
            }
        }
        false
    }

    fn note_ports(&self) -> (u32, u32) {
        // SAFETY: the extension's count on the live plug-in, from the main thread.
        unsafe {
            match self.ext.note_ports.as_ref().and_then(|e| e.count) {
                Some(count) => (count(self.plugin, true), count(self.plugin, false)),
                None => (0, 0),
            }
        }
    }

    /// Whether the first note port takes CLAP's note events, and MIDI. Main thread.
    fn note_dialects(&self) -> (bool, bool) {
        // A plug-in with no note input has no first port to ask about: asking anyway is a
        // host error, and Surge XT's effects say so in the log.
        if self.note_ports().0 == 0 {
            return (false, false);
        }
        // SAFETY: the extension's get on the live plug-in, from the main thread; `info` is a
        // writable struct the plug-in fills.
        unsafe {
            let Some(get) = self.ext.note_ports.as_ref().and_then(|e| e.get) else { return (false, false) };
            let mut info: clap_note_port_info = std::mem::zeroed();
            if !get(self.plugin, 0, true, &mut info) {
                return (false, false);
            }
            let d = info.supported_dialects;
            (d & CLAP_NOTE_DIALECT_CLAP != 0, d & CLAP_NOTE_DIALECT_MIDI != 0)
        }
    }

    /// Delivers parameter values on the main thread while the plug-in is inactive.
    fn flush(&self, events: &mut EventLists) {
        // SAFETY: flush is a main-thread call while inactive; the lists live for the call.
        unsafe {
            if let Some(flush) = self.ext.params.as_ref().and_then(|p| p.flush) {
                let (input, output) = events.lists();
                flush(self.plugin, &input, &output);
            }
        }
        events.params.clear();
    }

    fn read_tail(&self, rate: f64) {
        // SAFETY: tail.get is allowed on the main thread while active.
        let frames = unsafe { self.ext.tail.as_ref().and_then(|t| t.get).map(|get| get(self.plugin)) };
        let seconds = match frames {
            Some(u32::MAX) => f64::INFINITY,
            Some(n) => n as f64 / rate,
            None => 0.0,
        };
        self.tail.store(seconds.to_bits(), Ordering::Relaxed);
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the plug-in was deactivated by ClapFx's drop if it was ever activated; this
        // is its last use.
        unsafe {
            if let Some(destroy) = self.plugin().destroy {
                destroy(self.plugin);
            }
        }
    }
}

/// A plug-in extension, or null.
fn extension<T>(plugin: *const clap_plugin, id: *const c_char) -> *const T {
    // SAFETY: get_extension is callable on an initialised plug-in from the main thread.
    unsafe { (*plugin).get_extension.map_or(std::ptr::null(), |get| get(plugin, id) as *const T) }
}

/// A note or MIDI message for the plug-in, as CLAP has it.
enum NoteIn {
    Note(clap_event_note),
    Midi(clap_event_midi),
}

impl NoteIn {
    fn header(&self) -> *const clap_event_header {
        match self {
            NoteIn::Note(e) => &e.header,
            NoteIn::Midi(e) => &e.header,
        }
    }
}

/// How much MIDI a block takes at most.
const NOTE_CAPACITY: usize = moody_dsp::midi::MOST_EVENTS;

/// The event lists handed to the plug-in: values in (all at frame 0, then the notes in
/// order of their frames), changes out. Preallocated.
struct EventLists {
    params: Vec<clap_event_param_value>,
    notes: Vec<NoteIn>,
    changes: Producer<ParamChange>,
}

impl EventLists {
    fn new(changes: Producer<ParamChange>) -> EventLists {
        EventLists { params: Vec::with_capacity(EVENT_CAPACITY), notes: Vec::with_capacity(NOTE_CAPACITY), changes }
    }

    /// A MIDI message at `time` in the block: a note as a CLAP note when the plug-in takes
    /// those (`clap`), else as MIDI; the rest as MIDI when it takes MIDI.
    fn push_midi(&mut self, time: u32, bytes: [u8; 3], clap: bool, midi: bool) {
        if self.notes.len() == NOTE_CAPACITY {
            return;
        }
        let status = bytes[0] & 0xf0;
        let off = status == 0x80 || (status == 0x90 && bytes[2] == 0);
        let note = status == 0x80 || status == 0x90;
        let header = |size: usize, type_: u16| clap_event_header {
            size: size as u32,
            time,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_,
            flags: 0,
        };
        if note && clap {
            let type_ = if off { CLAP_EVENT_NOTE_OFF } else { CLAP_EVENT_NOTE_ON };
            self.notes.push(NoteIn::Note(clap_event_note {
                header: header(size_of::<clap_event_note>(), type_),
                note_id: -1,
                port_index: 0,
                channel: (bytes[0] & 15) as i16,
                key: bytes[1] as i16,
                velocity: bytes[2] as f64 / 127.0,
            }));
        } else if midi {
            let header = header(size_of::<clap_event_midi>(), CLAP_EVENT_MIDI);
            self.notes.push(NoteIn::Midi(clap_event_midi { header, port_index: 0, data: bytes }));
        }
    }

    fn push(&mut self, id: u32, value: f64) {
        if self.params.len() == EVENT_CAPACITY {
            return;
        }
        self.params.push(clap_event_param_value {
            header: clap_event_header {
                size: size_of::<clap_event_param_value>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: id,
            cookie: std::ptr::null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        });
    }

    /// The CLAP views of these lists, valid while `self` is neither moved nor changed.
    fn lists(&mut self) -> (clap_input_events, clap_output_events) {
        let ctx = self as *mut EventLists as *mut c_void;
        (
            clap_input_events { ctx, size: Some(events_size), get: Some(events_get) },
            clap_output_events { ctx, try_push: Some(events_push) },
        )
    }
}

unsafe extern "C" fn events_size(list: *const clap_input_events) -> u32 {
    // SAFETY: ctx is the EventLists that made this list, alive for the call.
    let lists = unsafe { &*((*list).ctx as *const EventLists) };
    (lists.params.len() + lists.notes.len()) as u32
}

unsafe extern "C" fn events_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    // SAFETY: as in events_size.
    let lists = unsafe { &*((*list).ctx as *const EventLists) };
    let index = index as usize;
    match lists.params.get(index) {
        Some(e) => &e.header,
        None => lists.notes.get(index - lists.params.len()).map_or(std::ptr::null(), NoteIn::header),
    }
}

unsafe extern "C" fn events_push(list: *const clap_output_events, event: *const clap_event_header) -> bool {
    // SAFETY: ctx as in events_size; the plug-in's event is valid and its type says its shape.
    unsafe {
        let lists = &mut *((*list).ctx as *mut EventLists);
        let header = &*event;
        if header.space_id != CLAP_CORE_EVENT_SPACE_ID {
            return true;
        }
        let change = match header.type_ {
            CLAP_EVENT_PARAM_VALUE => {
                let e = &*(event as *const clap_event_param_value);
                ParamChange::Value { id: e.param_id, value: e.value }
            }
            CLAP_EVENT_PARAM_GESTURE_BEGIN => ParamChange::Begin { id: (*(event as *const clap_event_param_gesture)).param_id },
            CLAP_EVENT_PARAM_GESTURE_END => ParamChange::End { id: (*(event as *const clap_event_param_gesture)).param_id },
            // Notes and MIDI out have nowhere to go yet.
            _ => return true,
        };
        lists.changes.push(change).is_ok()
    }
}

/// The main-thread half of a hosted CLAP plug-in. Not `Send`: CLAP binds these calls to the
/// thread that created the plug-in.
pub(crate) struct ClapHandle {
    pub(crate) instance: Arc<Instance>,
    to_audio: Producer<ParamEvent>,
    changes: Consumer<ParamChange>,
    flush_changes: Consumer<ParamChange>,
    /// The main thread's own lists for `flush` while inactive.
    main_events: EventLists,
    /// The audio half until it is taken.
    fx: Option<ClapFx>,
    pub(crate) editor: Option<Editor>,
    _main_thread: PhantomData<*const ()>,
}

impl ClapHandle {
    /// The handle of an initialised instance, with its audio half ready to be taken.
    fn wrap(instance: Instance) -> ClapHandle {
        let instance = Arc::new(instance);
        let (to_audio, from_main) = RingBuffer::new(EVENT_CAPACITY);
        let (audio_changes, changes) = RingBuffer::new(CHANGE_CAPACITY);
        // rtrb queues have one producer each, so changes reported during a main-thread flush
        // come through a queue of their own.
        let (main_changes, flush_changes) = RingBuffer::new(CHANGE_CAPACITY);
        let fx = ClapFx::new(instance.clone(), from_main, audio_changes);
        ClapHandle {
            instance,
            to_audio,
            changes,
            flush_changes,
            main_events: EventLists::new(main_changes),
            fx: Some(fx),
            editor: None,
            _main_thread: PhantomData,
        }
    }

    pub fn info(&self) -> &PluginInfo {
        &self.instance.info
    }

    /// The audio half, once. Call its `prepare` before its first `process`.
    pub fn take_fx(&mut self) -> Option<ClapFx> {
        self.fx.take()
    }

    /// Asks for offline rendering (`clap.render`). Whether the plug-in has the extension and
    /// took it.
    pub fn set_offline(&mut self) -> bool {
        let inst = &self.instance;
        let render: *const clap_plugin_render = extension(inst.plugin, CLAP_EXT_RENDER.as_ptr());
        // SAFETY: render.set on the main thread of an initialised, inactive plug-in.
        unsafe { render.as_ref().and_then(|r| r.set).is_some_and(|set| set(inst.plugin, CLAP_RENDER_OFFLINE)) }
    }

    pub fn params(&self) -> Vec<ParamInfo> {
        let inst = &self.instance;
        // SAFETY: params.count and get_info on the main thread; `info` is written by the plug-in.
        unsafe {
            let Some(ext) = inst.ext.params.as_ref() else { return Vec::new() };
            let (Some(count), Some(get)) = (ext.count, ext.get_info) else { return Vec::new() };
            (0..count(inst.plugin))
                .filter_map(|i| {
                    let mut info: clap_param_info = std::mem::zeroed();
                    get(inst.plugin, i, &mut info).then(|| {
                        let has = |flag| info.flags & flag != 0;
                        ParamInfo {
                            id: info.id,
                            name: bundle::string_from(&info.name),
                            units: String::new(),
                            module: bundle::string_from(&info.module),
                            min: info.min_value,
                            max: info.max_value,
                            default: info.default_value,
                            stepped: has(CLAP_PARAM_IS_STEPPED),
                            hidden: has(CLAP_PARAM_IS_HIDDEN),
                            read_only: has(CLAP_PARAM_IS_READONLY),
                            bypass: has(CLAP_PARAM_IS_BYPASS),
                            automatable: has(CLAP_PARAM_IS_AUTOMATABLE),
                            is_enum: has(CLAP_PARAM_IS_ENUM),
                        }
                    })
                })
                .collect()
        }
    }

    /// The value the plug-in holds now.
    pub fn param_value(&self, id: u32) -> Option<f64> {
        let inst = &self.instance;
        let mut value = 0.0;
        // SAFETY: params.get_value on the main thread with a writable value.
        let ok =
            unsafe { inst.ext.params.as_ref().and_then(|p| p.get_value).is_some_and(|get| get(inst.plugin, id, &mut value)) };
        ok.then_some(value)
    }

    /// The plug-in's text for a value, such as "-6.0 dB".
    pub fn param_text(&self, id: u32, value: f64) -> Option<String> {
        let inst = &self.instance;
        let mut buf = [0 as c_char; 256];
        // SAFETY: value_to_text on the main thread into a buffer of the size we pass.
        let ok = unsafe {
            inst.ext
                .params
                .as_ref()
                .and_then(|p| p.value_to_text)
                .is_some_and(|f| f(inst.plugin, id, value, buf.as_mut_ptr(), buf.len() as u32))
        };
        ok.then(|| bundle::string_from(&buf))
    }

    /// The value the plug-in reads from typed text.
    pub fn param_from_text(&self, id: u32, text: &str) -> Option<f64> {
        let inst = &self.instance;
        let text = CString::new(text).ok()?;
        let mut value = 0.0;
        // SAFETY: text_to_value on the main thread with a nul-terminated text.
        let ok = unsafe {
            inst.ext.params.as_ref().and_then(|p| p.text_to_value).is_some_and(|f| f(inst.plugin, id, text.as_ptr(), &mut value))
        };
        ok.then_some(value)
    }

    /// Sets a parameter: through the audio thread's next block when active, else at once.
    pub fn set_param(&mut self, id: u32, value: f64) {
        if self.instance.active.load(Ordering::Acquire) {
            let _ = self.to_audio.push(ParamEvent { id, value });
        } else {
            self.main_events.push(id, value);
            self.instance.flush(&mut self.main_events);
        }
    }

    /// The plug-in's state as bytes, to keep in the project.
    pub fn save_state(&self) -> Result<Vec<u8>, PluginError> {
        let inst = &self.instance;
        let mut bytes: Vec<u8> = Vec::new();
        let stream = clap_ostream { ctx: &mut bytes as *mut Vec<u8> as *mut c_void, write: Some(write_bytes) };
        // SAFETY: state.save on the main thread; the stream and its Vec live for the call.
        let ok = unsafe {
            inst.ext.state.as_ref().and_then(|s| s.save).ok_or_else(|| PluginError("it keeps no state".into()))?(
                inst.plugin,
                &stream,
            )
        };
        if ok { Ok(bytes) } else { Err(PluginError("it failed to save its state".into())) }
    }

    /// Restores state saved by `save_state`.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError> {
        let inst = &self.instance;
        let mut reader = Reader { bytes, pos: 0 };
        let stream = clap_istream { ctx: &mut reader as *mut Reader as *mut c_void, read: Some(read_bytes) };
        // SAFETY: state.load on the main thread; the stream and its reader live for the call.
        let ok = unsafe {
            inst.ext.state.as_ref().and_then(|s| s.load).ok_or_else(|| PluginError("it keeps no state".into()))?(
                inst.plugin,
                &stream,
            )
        };
        if ok { Ok(()) } else { Err(PluginError("it could not load that state".into())) }
    }

    /// Frames of delay, as read at the last activation.
    pub fn latency(&self) -> usize {
        self.instance.latency.load(Ordering::Relaxed)
    }

    /// Handles what the plug-in asked for since the last call. Call it every frame.
    pub fn tick(&mut self) -> Tick {
        let inst = &self.instance;
        let r = &inst.host.requests;
        if Requests::take(&r.callback) {
            // SAFETY: on_main_thread is what request_callback asks for, on the main thread.
            unsafe {
                if let Some(f) = inst.plugin().on_main_thread {
                    f(inst.plugin);
                }
            }
        }
        let active = inst.active.load(Ordering::Acquire);
        // While active a flush is the audio thread's (`Fx::idle`), so the request waits there.
        if !active && Requests::take(&r.flush) {
            inst.flush(&mut self.main_events);
        }
        if Requests::take(&r.tail_changed) && active {
            inst.read_tail(f64::from_bits(inst.rate_bits.load(Ordering::Relaxed)));
        }
        // A latency is read when the plug-in is activated, so a new one needs a restart.
        let latency_changed = Requests::take(&r.latency_changed);
        if latency_changed && active {
            r.restart.store(true, Ordering::Release);
        }
        let mut tick = Tick {
            restart: r.restart.load(Ordering::Acquire),
            latency_changed,
            params_changed: r.params_rescan.swap(0, Ordering::AcqRel) != 0,
            state_dirty: Requests::take(&r.state_dirty),
            param_changes: Vec::new(),
            editor_closed: false,
            space: 0,
            bypass: 0,
            keys: Vec::new(),
            replace: None,
        };
        while let Ok(change) = self.flush_changes.pop().or_else(|_| self.changes.pop()) {
            tick.param_changes.push(change);
        }
        self.fire_timers();
        self.tick_editor(&mut tick);
        tick
    }

    /// Calls `on_timer` for each timer that is due. One may unregister the next, so each is
    /// looked up again before it fires.
    fn fire_timers(&self) {
        let inst = &self.instance;
        // SAFETY: the extension table lives as long as the plug-in.
        let Some(on_timer) = (unsafe { inst.ext.timer.as_ref() }).and_then(|t| t.on_timer) else { return };
        for id in inst.host.due_timers(std::time::Instant::now()) {
            if inst.host.has_timer(id) {
                // SAFETY: on_timer on the main thread, for a timer the plug-in registered.
                unsafe { on_timer(inst.plugin, id) };
            }
        }
    }

    /// When the plug-in's soonest timer is due, if it has any.
    pub fn next_timer(&self) -> Option<std::time::Instant> {
        self.instance.host.next_timer()
    }

    /// What wakes the window when the plug-in or its editor asks for something.
    pub fn set_waker(&self, waker: Option<Waker>) {
        self.instance.host.set_waker(waker);
    }

    /// Whether its audio half is out there: taken and not dropped yet. Once it is gone the
    /// handle is all that is left of the plug-in and can be dropped without a care.
    pub fn audio_alive(&self) -> bool {
        self.fx.is_none() && Arc::strong_count(&self.instance) > 1
    }

    /// Messages the plug-in logged saying Moody misbehaved.
    pub fn host_misbehaviour(&self) -> u32 {
        self.instance.host.requests.host_misbehaving.load(Ordering::Relaxed)
    }
}

impl Drop for ClapHandle {
    /// The editor goes first: its window must never outlive the plug-in.
    fn drop(&mut self) {
        self.close_editor();
    }
}

impl Backend for ClapHandle {
    fn info(&self) -> &PluginInfo {
        ClapHandle::info(self)
    }

    fn take_fx(&mut self) -> Option<PluginFx> {
        ClapHandle::take_fx(self).map(PluginFx::new)
    }

    fn set_offline(&mut self) -> bool {
        ClapHandle::set_offline(self)
    }

    fn params(&self) -> Vec<ParamInfo> {
        ClapHandle::params(self)
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        ClapHandle::param_value(self, id)
    }

    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        ClapHandle::param_text(self, id, value)
    }

    fn param_from_text(&self, id: u32, text: &str) -> Option<f64> {
        ClapHandle::param_from_text(self, id, text)
    }

    fn set_param(&mut self, id: u32, value: f64) {
        ClapHandle::set_param(self, id, value)
    }

    fn save_state(&self) -> Result<Vec<u8>, PluginError> {
        ClapHandle::save_state(self)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError> {
        ClapHandle::load_state(self, bytes)
    }

    fn latency(&self) -> usize {
        ClapHandle::latency(self)
    }

    fn channels(&self) -> Option<u32> {
        self.instance.main_channels().1
    }

    fn tick(&mut self) -> Tick {
        ClapHandle::tick(self)
    }

    fn next_timer(&self) -> Option<std::time::Instant> {
        ClapHandle::next_timer(self)
    }

    fn set_waker(&self, waker: Option<Waker>) {
        ClapHandle::set_waker(self, waker)
    }

    fn audio_alive(&self) -> bool {
        ClapHandle::audio_alive(self)
    }

    fn host_misbehaviour(&self) -> u32 {
        ClapHandle::host_misbehaviour(self)
    }

    fn has_editor(&self) -> bool {
        ClapHandle::has_editor(self)
    }

    fn editor_is_open(&self) -> bool {
        ClapHandle::editor_is_open(self)
    }

    fn open_editor(&mut self, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<(), PluginError> {
        ClapHandle::open_editor(self, title, place, bar)
    }

    fn set_editor_bar(&mut self, bar: &EditorBar) {
        ClapHandle::set_editor_bar(self, bar)
    }

    fn close_editor(&mut self) {
        ClapHandle::close_editor(self)
    }

    fn editor_place(&self) -> Option<Place> {
        ClapHandle::editor_place(self)
    }

    fn editor_title(&self) -> Option<&str> {
        ClapHandle::editor_title(self)
    }

    #[cfg(target_os = "macos")]
    fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        ClapHandle::editor_window(self)
    }
}

unsafe extern "C" fn write_bytes(stream: *const clap_ostream, buffer: *const c_void, size: u64) -> i64 {
    // SAFETY: ctx is the Vec save_state made; the plug-in's buffer holds `size` bytes.
    unsafe {
        let bytes = &mut *((*stream).ctx as *mut Vec<u8>);
        bytes.extend_from_slice(std::slice::from_raw_parts(buffer as *const u8, size as usize));
    }
    size as i64
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

unsafe extern "C" fn read_bytes(stream: *const clap_istream, buffer: *mut c_void, size: u64) -> i64 {
    // SAFETY: ctx is the Reader load_state made; the plug-in's buffer has room for `size`.
    unsafe {
        let reader = &mut *((*stream).ctx as *mut Reader);
        let n = (reader.bytes.len() - reader.pos).min(size as usize);
        std::ptr::copy_nonoverlapping(reader.bytes[reader.pos..].as_ptr(), buffer as *mut u8, n);
        reader.pos += n;
        n as i64
    }
}

/// Buffers for one audio port, sized to the largest block.
struct PortBuffers {
    channels: Vec<Vec<f32>>,
    ptrs: Vec<*mut f32>,
}

impl PortBuffers {
    fn new(channels: u32, frames: usize) -> PortBuffers {
        let mut channels: Vec<Vec<f32>> = (0..channels).map(|_| vec![0.0; frames]).collect();
        let ptrs = channels.iter_mut().map(|c| c.as_mut_ptr()).collect();
        PortBuffers { channels, ptrs }
    }

    fn clap(&mut self) -> clap_audio_buffer {
        clap_audio_buffer {
            data32: self.ptrs.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: self.ptrs.len() as u32,
            latency: 0,
            constant_mask: 0,
        }
    }
}

/// The audio-thread half of a hosted plug-in.
///
/// `prepare` activates the plug-in, which CLAP asks for on the main thread: call it from the
/// thread that made the handle. Drop it off the audio thread too, as dropping the last half
/// destroys the plug-in.
pub struct ClapFx {
    instance: Arc<Instance>,
    from_main: Consumer<ParamEvent>,
    events: EventLists,
    rate: f64,
    max_block: usize,
    active: bool,
    processing: bool,
    inputs: Vec<PortBuffers>,
    outputs: Vec<PortBuffers>,
    in_clap: Vec<clap_audio_buffer>,
    out_clap: Vec<clap_audio_buffer>,
    main_in: Option<usize>,
    main_out: Option<usize>,
    steady_time: i64,
    /// Its ports were configured again since it was activated.
    relaid: bool,
    /// The MIDI for the next `process`, frames counted from `from`, and whether its note
    /// port takes CLAP's notes and MIDI (`clap.note-ports`), as at `prepare`.
    pending: Vec<moody_dsp::midi::MidiEvent>,
    from: u32,
    dialects: (bool, bool),
    takes_notes: bool,
    transport: clap_event_transport,
}

// SAFETY: the raw pointers are into buffers this struct owns; the instance is shared under
// CLAP's threading rules (see Instance).
unsafe impl Send for ClapFx {}

impl ClapFx {
    fn new(instance: Arc<Instance>, from_main: Consumer<ParamEvent>, changes: Producer<ParamChange>) -> ClapFx {
        ClapFx {
            instance,
            from_main,
            events: EventLists::new(changes),
            rate: 0.0,
            max_block: 0,
            active: false,
            processing: false,
            inputs: Vec::new(),
            outputs: Vec::new(),
            in_clap: Vec::new(),
            out_clap: Vec::new(),
            main_in: None,
            main_out: None,
            steady_time: 0,
            relaid: false,
            pending: Vec::with_capacity(NOTE_CAPACITY),
            from: 0,
            dialects: (false, false),
            takes_notes: false,
            // SAFETY: plain numbers, for which zero is valid.
            transport: unsafe { std::mem::zeroed() },
        }
    }

    fn deactivate(&mut self) {
        let inst = &self.instance;
        if self.processing {
            // SAFETY: stop_processing is an audio-thread call; the audio thread is not running
            // this processor now (prepare and drop are not concurrent with process), so this
            // thread stands in for it.
            as_audio(|| unsafe {
                if let Some(stop) = inst.plugin().stop_processing {
                    stop(inst.plugin);
                }
            });
            self.processing = false;
        }
        if self.active {
            // SAFETY: deactivate on the main thread, after processing stopped.
            unsafe {
                if let Some(deactivate) = inst.plugin().deactivate {
                    deactivate(inst.plugin);
                }
            }
            self.active = false;
            inst.active.store(false, Ordering::Release);
        }
    }

    /// A block through the plug-in: a stereo pair, or one channel when `r` is none (see
    /// `to_port` and `from_port` for how either meets the ports it has).
    fn process_block(&mut self, l: &mut [f32], r: Option<&mut [f32]>, at: usize) {
        let frames = l.len();
        while let Ok(e) = self.from_main.pop() {
            self.events.push(e.id, e.value);
        }
        // This chunk's share of the MIDI, its frames from the chunk's start.
        let (from, to) = (self.from as usize + at, self.from as usize + at + frames);
        let (clap, midi) = self.dialects;
        for e in self.pending.iter().filter(|e| (from..to).contains(&(e.frame as usize))) {
            self.events.push_midi((e.frame as usize - from) as u32, e.bytes, clap, midi);
        }
        if let Some(i) = self.main_in {
            to_port(&mut self.inputs[i].channels, l, r.as_deref());
        }
        for (i, port) in self.inputs.iter_mut().enumerate() {
            if Some(i) != self.main_in {
                port.channels.iter_mut().for_each(|c| c[..frames].fill(0.0));
            }
        }
        let (in_events, out_events) = self.events.lists();
        let process = clap_process {
            steady_time: self.steady_time,
            frames_count: frames as u32,
            transport: if self.transport.header.size == 0 { std::ptr::null() } else { &self.transport },
            audio_inputs: self.in_clap.as_ptr(),
            audio_outputs: self.out_clap.as_mut_ptr(),
            audio_inputs_count: self.in_clap.len() as u32,
            audio_outputs_count: self.out_clap.len() as u32,
            in_events: &in_events,
            out_events: &out_events,
        };
        let inst = &self.instance;
        // SAFETY: process on the audio thread of an active, processing plug-in, with buffers
        // of at least `frames` frames for every port it declared and lists alive for the call.
        let status = as_audio(|| unsafe { inst.plugin().process.map_or(CLAP_PROCESS_ERROR, |p| p(inst.plugin, &process)) });
        self.events.params.clear();
        self.events.notes.clear();
        self.steady_time += frames as i64;
        let out = self.main_out.filter(|_| status != CLAP_PROCESS_ERROR).map(|i| self.outputs[i].channels.as_slice());
        from_port(out.unwrap_or(&[]), l, r);
    }

    /// Starts processing if it has not yet; whether it processes.
    fn start(&mut self) -> bool {
        if !self.processing {
            let inst = &self.instance;
            // SAFETY: start_processing on the audio thread of an active plug-in.
            self.processing = as_audio(|| unsafe { inst.plugin().start_processing.is_none_or(|s| s(inst.plugin)) });
        }
        self.processing
    }
}

impl Fx for ClapFx {
    fn prepare(&mut self, rate: f64, max_block: usize) {
        let inst = self.instance.clone();
        debug_assert!(
            inst.host.is_main_thread(),
            "{} is prepared on a thread other than the one that made it: CLAP activates on the main thread",
            inst.info.id
        );
        let restart = Requests::take(&inst.host.requests.restart);
        let relaid = std::mem::take(&mut self.relaid);
        if self.active && !restart && !relaid && rate == self.rate && max_block <= self.max_block {
            return;
        }
        self.deactivate();
        let max_block = max_block.max(1);
        let port_buffers =
            |ports: &[PortInfo]| -> Vec<PortBuffers> { ports.iter().map(|p| PortBuffers::new(p.channels, max_block)).collect() };
        let ins = inst.ports(true);
        let outs = inst.ports(false);
        self.main_in = ins.iter().position(|p| p.main).or((!ins.is_empty()).then_some(0));
        self.main_out = outs.iter().position(|p| p.main).or((!outs.is_empty()).then_some(0));
        self.inputs = port_buffers(&ins);
        self.outputs = port_buffers(&outs);
        self.in_clap = self.inputs.iter_mut().map(PortBuffers::clap).collect();
        self.out_clap = self.outputs.iter_mut().map(PortBuffers::clap).collect();
        self.rate = rate;
        self.max_block = max_block;
        // SAFETY: activate on the main thread while inactive.
        let ok = unsafe { inst.plugin().activate.is_some_and(|a| a(inst.plugin, rate, 1, max_block as u32)) };
        if !ok {
            return;
        }
        self.active = true;
        inst.rate_bits.store(rate.to_bits(), Ordering::Relaxed);
        // SAFETY: latency.get on the main thread while active.
        let latency = unsafe { inst.ext.latency.as_ref().and_then(|l| l.get).map_or(0, |get| get(inst.plugin)) };
        inst.latency.store(latency as usize, Ordering::Relaxed);
        // What it said while activating is what was just read.
        Requests::take(&inst.host.requests.latency_changed);
        inst.read_tail(rate);
        self.dialects = inst.note_dialects();
        self.takes_notes = inst.info.note_inputs > 0;
        inst.active.store(true, Ordering::Release);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if !self.active || l.len() != r.len() || !self.start() {
            return;
        }
        let block = self.max_block;
        for (n, (l, r)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
            self.process_block(l, Some(r), n * block);
        }
        self.pending.clear();
    }

    /// One channel straight to a mono layout, or on both sides of a stereo one and summed.
    fn process_mono(&mut self, x: &mut [f32], _: &mut [f32]) {
        if !self.active || !self.start() {
            return;
        }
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

    fn transport(&mut self, t: &moody_dsp::midi::Transport) {
        self.transport = clap_transport(t);
    }

    /// Mono through `clap.audio-ports-config`, when the plug-in offers a configuration
    /// whose main ports are mono; stereo back the same way. Deactivates it first, as
    /// CLAP has it: the next `prepare` activates it with the ports as they are then.
    fn set_channels(&mut self, channels: usize) -> bool {
        let inst = self.instance.clone();
        let fits = |(i, o): (Option<u32>, Option<u32>)| o == Some(channels as u32) && i.is_none_or(|i| i == channels as u32);
        if fits(inst.main_channels()) {
            return true;
        }
        self.deactivate();
        self.relaid = true;
        inst.choose_channels(channels as u32)
    }

    fn latency(&self) -> usize {
        self.instance.latency.load(Ordering::Relaxed)
    }

    fn tail(&self) -> f64 {
        f64::from_bits(self.instance.tail.load(Ordering::Relaxed))
    }

    fn reset(&mut self) {
        if self.active {
            let inst = &self.instance;
            // SAFETY: reset on the audio thread of an active plug-in.
            as_audio(|| unsafe {
                if let Some(reset) = inst.plugin().reset {
                    reset(inst.plugin);
                }
            });
        }
    }

    fn set_param(&mut self, id: u32, value: f64) {
        self.events.push(id, value);
    }

    /// Delivers what waits for the plug-in through `params.flush`, as CLAP has an active
    /// plug-in take parameters while it is not processing.
    fn idle(&mut self) {
        if !self.active {
            return;
        }
        let asked = Requests::take(&self.instance.host.requests.flush);
        while let Ok(e) = self.from_main.pop() {
            self.events.push(e.id, e.value);
        }
        if !asked && self.events.params.is_empty() {
            return;
        }
        let plugin = self.instance.plugin;
        // SAFETY: the extension table lives as long as the plug-in.
        let flush = unsafe { self.instance.ext.params.as_ref() }.and_then(|p| p.flush);
        if let Some(flush) = flush {
            let (input, output) = self.events.lists();
            // SAFETY: flush on the audio thread of an active plug-in, not during `process`
            // (the caller runs one or the other); the lists live for the call.
            as_audio(|| unsafe { flush(plugin, &input, &output) });
        }
        self.events.params.clear();
    }
}

impl AudioHalf for ClapFx {
    fn is_active(&self) -> bool {
        self.active
    }
}

impl std::fmt::Debug for ClapFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClapFx").field("id", &self.instance.info.id).field("active", &self.active).finish()
    }
}

impl Drop for ClapFx {
    fn drop(&mut self) {
        self.deactivate();
    }
}

/// The transport as CLAP gives it.
fn clap_transport(t: &moody_dsp::midi::Transport) -> clap_event_transport {
    use clap_sys::fixedpoint::{CLAP_BEATTIME_FACTOR, CLAP_SECTIME_FACTOR};
    let beats = |b: f64| (b * CLAP_BEATTIME_FACTOR as f64).round() as i64;
    let mut flags = CLAP_TRANSPORT_HAS_TEMPO
        | CLAP_TRANSPORT_HAS_BEATS_TIMELINE
        | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE
        | CLAP_TRANSPORT_HAS_TIME_SIGNATURE;
    if t.playing {
        flags |= CLAP_TRANSPORT_IS_PLAYING;
    }
    if t.looping.is_some() {
        flags |= CLAP_TRANSPORT_IS_LOOP_ACTIVE;
    }
    let (loop_start, loop_end) = t.looping.unwrap_or_default();
    clap_event_transport {
        header: clap_event_header {
            size: size_of::<clap_event_transport>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_TRANSPORT,
            flags: 0,
        },
        flags,
        song_pos_beats: beats(t.beat),
        song_pos_seconds: (t.secs * CLAP_SECTIME_FACTOR as f64).round() as i64,
        tempo: t.bpm,
        tempo_inc: 0.0,
        loop_start_beats: beats(loop_start),
        loop_end_beats: beats(loop_end),
        loop_start_seconds: 0,
        loop_end_seconds: 0,
        bar_start: beats(t.bar_beat),
        bar_number: t.bar as i32,
        tsig_num: t.signature.0 as u16,
        tsig_denom: t.signature.1 as u16,
    }
}

/// Lists every plug-in in a bundle by creating each one: what the scan helper runs. Opening a
/// bundle can crash or hang, so the app calls this only through `moody-scan`.
///
/// A plug-in that cannot be created is still listed, from its descriptor, as not an effect.
/// A CLAP plug-in being made on its main thread from a bundle opened already (possibly on
/// another thread: the entry may be), one phase a `step` so that the window can draw in
/// between: created by the factory, then initialised.
pub(crate) struct ClapBuild {
    bundle: Loaded<Bundle>,
    id: String,
    created: Option<Created>,
    _main_thread: PhantomData<*const ()>,
}

impl ClapBuild {
    pub fn new(bundle: Loaded<Bundle>, id: &str) -> ClapBuild {
        ClapBuild { bundle, id: id.to_owned(), created: None, _main_thread: PhantomData }
    }

    /// The next phase; the handle once the last is done.
    pub fn step(&mut self) -> Result<Option<ClapHandle>, PluginError> {
        match self.created.take() {
            None => {
                self.created = Some(Instance::create(&self.bundle, &self.id)?);
                Ok(None)
            }
            Some(created) => Ok(Some(ClapHandle::wrap(Instance::init(self.bundle.clone(), created)?))),
        }
    }
}

impl Drop for ClapBuild {
    /// A plug-in created and never initialised is destroyed, on its main thread, before its
    /// host box goes.
    fn drop(&mut self) {
        if let Some(created) = self.created.take() {
            // SAFETY: a plug-in its factory made on this thread and that nothing else holds;
            // destroy is a main-thread call, and its last.
            unsafe {
                if let Some(destroy) = (*created.plugin).destroy {
                    destroy(created.plugin);
                }
            }
        }
    }
}

pub(crate) fn describe_clap_bundle(path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    let bundle = Bundle::open(path)?;
    // Never unloaded: some plug-ins crash in deinit or unloading, which says nothing about
    // whether they can be hosted.
    std::mem::forget(bundle.clone());
    let descriptors: Vec<clap_plugin_descriptor> = bundle.descriptors().into_iter().copied().collect();
    Ok(descriptors
        .iter()
        .map(|desc| match Instance::new(bundle.clone(), &bundle::string(desc.id)) {
            Ok(instance) => instance.info.clone(),
            Err(e) => PluginInfo { not_an_effect: Some(e.0), ..descriptor_info(&bundle, desc) },
        })
        .collect())
}

fn descriptor_info(bundle: &Bundle, desc: &clap_plugin_descriptor) -> PluginInfo {
    PluginInfo {
        format: PluginFormat::Clap,
        bundle: bundle.path.clone(),
        id: bundle::string(desc.id),
        name: bundle::string(desc.name),
        vendor: bundle::string(desc.vendor),
        version: bundle::string(desc.version),
        description: bundle::string(desc.description),
        features: bundle::features(desc),
        audio_inputs: Vec::new(),
        audio_outputs: Vec::new(),
        note_inputs: 0,
        note_outputs: 0,
        not_an_effect: None,
    }
}
