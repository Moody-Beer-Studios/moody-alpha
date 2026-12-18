//! The objects a VST3 plug-in is given to call back into: the host application (which makes
//! messages for plug-ins whose component and controller talk), the component handler (edits
//! and restart requests from the controller), byte streams for state, and the preallocated
//! parameter change lists that go with every `process`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use rtrb::Producer;
use vst3::Steinberg::Vst::IAttributeList_::AttrID;
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComWrapper, Interface};

use crate::ParamChange;
use crate::host::{Requests, Waker, in_audio};

/// A parameter value on its way to the processor, normalised.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ParamEvent {
    pub id: u32,
    pub value: f64,
}

/// What an instance's handle shares with the objects the plug-in calls back into.
pub(crate) struct Link {
    pub requests: Requests,
    /// Values for the processor's next block: set from the handle, or edited in the
    /// controller. Main thread; the audio thread only ever tries the lock.
    pub to_audio: Mutex<Producer<ParamEvent>>,
    /// Edits the controller reported, normalised, for the next `tick`.
    pub edits: Mutex<Producer<ParamChange>>,
    waker: Mutex<Option<Waker>>,
}

impl Link {
    pub fn new(to_audio: Producer<ParamEvent>, edits: Producer<ParamChange>) -> Link {
        Link { requests: Requests::default(), to_audio: Mutex::new(to_audio), edits: Mutex::new(edits), waker: Mutex::new(None) }
    }

    pub fn set_waker(&self, waker: Option<Waker>) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Never from the audio thread, which must not take a lock: what it asks waits for the
    /// next frame.
    pub fn wake(&self) {
        if !in_audio()
            && let Some(wake) = self.waker()
        {
            wake();
        }
    }

    /// Sends a value to the processor. On the audio thread (where a plug-in should not edit,
    /// but some do) it is dropped rather than waited for.
    pub fn send(&self, event: ParamEvent) {
        let queue = if in_audio() {
            self.to_audio.try_lock().ok()
        } else {
            Some(self.to_audio.lock().unwrap_or_else(|e| e.into_inner()))
        };
        if let Some(mut queue) = queue {
            let _ = queue.push(event);
        }
    }

    fn report(&self, change: ParamChange) {
        let queue =
            if in_audio() { self.edits.try_lock().ok() } else { Some(self.edits.lock().unwrap_or_else(|e| e.into_inner())) };
        if let Some(mut queue) = queue {
            let _ = queue.push(change);
        }
        self.wake();
    }
}

/// Writes `text` into a UTF-16 buffer, cut to fit with its nul.
pub(crate) fn copy16(text: &str, buf: &mut [u16]) {
    let Some(room) = buf.len().checked_sub(1) else { return };
    let mut n = 0;
    for (d, s) in buf[..room].iter_mut().zip(text.encode_utf16()) {
        *d = s;
        n += 1;
    }
    buf[n] = 0;
}

/// A nul-terminated UTF-16 string the plug-in passed.
///
/// # Safety
/// `ptr` is null or nul-terminated.
pub(crate) unsafe fn read16(ptr: *const u16) -> Vec<u16> {
    let mut out = Vec::new();
    if ptr.is_null() {
        return out;
    }
    // SAFETY: read up to the nul the caller promises.
    unsafe {
        let mut p = ptr;
        while *p != 0 && out.len() < 1 << 20 {
            out.push(*p);
            p = p.add(1);
        }
    }
    out
}

fn same_id(tuid: *const TUID, iid: &vst3::com_scrape_types::Guid) -> bool {
    // SAFETY: the plug-in passes a 16-byte id.
    !tuid.is_null() && unsafe { (*tuid).iter().zip(iid).all(|(a, b)| *a as u8 == *b) }
}

/// Hands out `object` as the interface `iid`, as `queryInterface` does.
///
/// # Safety
/// `iid` is a 16-byte id and `obj` somewhere to write a pointer.
unsafe fn query<C: Class>(object: &ComWrapper<C>, iid: *const TUID, obj: *mut *mut c_void) -> tresult {
    let Some(unknown) = object.to_com_ptr::<FUnknown>() else { return kNoInterface };
    // SAFETY: queryInterface of a live object of ours, with the caller's arguments.
    unsafe { ((*(*unknown.as_ptr()).vtbl).queryInterface)(unknown.as_ptr(), iid, obj) }
}

/// Moody as a VST3 plug-in sees it.
pub(crate) struct HostApp;

impl Class for HostApp {
    type Interfaces = (IHostApplication, IPlugInterfaceSupport);
}

impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if name.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the plug-in passes a String128 to write.
        copy16("Moody", unsafe { &mut *name });
        kResultOk
    }

    /// Messages and attribute lists, which a component and its controller send each other.
    unsafe fn createInstance(&self, cid: *mut TUID, iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        if obj.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: as `query` asks; the plug-in passes ids and somewhere to write.
        unsafe {
            if same_id(cid, &IMessage::IID) {
                return query(&ComWrapper::new(Message::default()), iid, obj);
            }
            if same_id(cid, &IAttributeList::IID) {
                return query(&ComWrapper::new(Attributes::default()), iid, obj);
            }
            *obj = std::ptr::null_mut();
        }
        kResultFalse
    }
}

impl IPlugInterfaceSupportTrait for HostApp {
    unsafe fn isPlugInterfaceSupported(&self, iid: *const TUID) -> tresult {
        let supported = [
            IComponent::IID,
            IAudioProcessor::IID,
            IEditController::IID,
            IConnectionPoint::IID,
            IPlugView::IID,
            IUnitInfo::IID,
            IComponentHandler::IID,
            IComponentHandler2::IID,
        ];
        if supported.iter().any(|s| same_id(iid, s)) { kResultTrue } else { kResultFalse }
    }
}

/// A message between a component and its controller, made by the host for them.
pub(crate) struct Message {
    id: Mutex<Option<CString>>,
    attributes: ComWrapper<Attributes>,
}

impl Default for Message {
    fn default() -> Self {
        Message { id: Mutex::new(None), attributes: ComWrapper::new(Attributes::default()) }
    }
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(c"".as_ptr(), |id| id.as_ptr())
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        // SAFETY: the plug-in passes a nul-terminated id or null.
        let id = (!id.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(id) }.to_owned());
        *self.id.lock().unwrap_or_else(|e| e.into_inner()) = id;
    }

    /// Lent, as the SDK's host lends it: the message holds it.
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attributes.as_com_ref::<IAttributeList>().map_or(std::ptr::null_mut(), |r| r.as_ptr())
    }
}

enum Attr {
    Int(i64),
    Float(f64),
    String(Vec<u16>),
    Binary(Vec<u8>),
}

/// Named values in a message.
#[derive(Default)]
pub(crate) struct Attributes {
    values: Mutex<HashMap<Vec<u8>, Attr>>,
}

impl Attributes {
    /// # Safety
    /// `id` is null or nul-terminated.
    unsafe fn key(id: AttrID) -> Option<Vec<u8>> {
        // SAFETY: as the caller promises.
        (!id.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(id) }.to_bytes().to_vec())
    }

    fn set(&self, id: AttrID, value: Attr) -> tresult {
        // SAFETY: the plug-in passes a nul-terminated id.
        let Some(key) = (unsafe { Self::key(id) }) else { return kInvalidArgument };
        self.values.lock().unwrap_or_else(|e| e.into_inner()).insert(key, value);
        kResultOk
    }

    fn get<R>(&self, id: AttrID, f: impl FnOnce(&Attr) -> Option<R>) -> Option<R> {
        // SAFETY: the plug-in passes a nul-terminated id.
        let key = unsafe { Self::key(id) }?;
        self.values.lock().unwrap_or_else(|e| e.into_inner()).get(&key).and_then(f)
    }
}

impl Class for Attributes {
    type Interfaces = (IAttributeList,);
}

impl IAttributeListTrait for Attributes {
    unsafe fn setInt(&self, id: AttrID, value: int64) -> tresult {
        self.set(id, Attr::Int(value))
    }

    unsafe fn getInt(&self, id: AttrID, value: *mut int64) -> tresult {
        match self.get(id, |a| if let Attr::Int(v) = a { Some(*v) } else { None }) {
            // SAFETY: the plug-in passes somewhere to write.
            Some(v) if !value.is_null() => unsafe {
                *value = v;
                kResultOk
            },
            _ => kResultFalse,
        }
    }

    unsafe fn setFloat(&self, id: AttrID, value: f64) -> tresult {
        self.set(id, Attr::Float(value))
    }

    unsafe fn getFloat(&self, id: AttrID, value: *mut f64) -> tresult {
        match self.get(id, |a| if let Attr::Float(v) = a { Some(*v) } else { None }) {
            // SAFETY: the plug-in passes somewhere to write.
            Some(v) if !value.is_null() => unsafe {
                *value = v;
                kResultOk
            },
            _ => kResultFalse,
        }
    }

    unsafe fn setString(&self, id: AttrID, string: *const TChar) -> tresult {
        // SAFETY: the plug-in passes a nul-terminated string.
        self.set(id, Attr::String(unsafe { read16(string) }))
    }

    unsafe fn getString(&self, id: AttrID, string: *mut TChar, size_in_bytes: uint32) -> tresult {
        let Some(text) = self.get(id, |a| if let Attr::String(s) = a { Some(s.clone()) } else { None }) else {
            return kResultFalse;
        };
        let room = size_in_bytes as usize / 2;
        if string.is_null() || room == 0 {
            return kInvalidArgument;
        }
        // SAFETY: the plug-in passes a buffer of `size_in_bytes`.
        let buf = unsafe { std::slice::from_raw_parts_mut(string, room) };
        let n = text.len().min(room - 1);
        buf[..n].copy_from_slice(&text[..n]);
        buf[n] = 0;
        kResultOk
    }

    unsafe fn setBinary(&self, id: AttrID, data: *const c_void, size_in_bytes: uint32) -> tresult {
        let bytes = if data.is_null() {
            Vec::new()
        } else {
            // SAFETY: the plug-in passes `size_in_bytes` bytes.
            unsafe { std::slice::from_raw_parts(data as *const u8, size_in_bytes as usize) }.to_vec()
        };
        self.set(id, Attr::Binary(bytes))
    }

    /// The bytes stay where they are, held by the list, until it changes or goes.
    unsafe fn getBinary(&self, id: AttrID, data: *mut *const c_void, size_in_bytes: *mut uint32) -> tresult {
        let Some((ptr, len)) = self.get(id, |a| if let Attr::Binary(b) = a { Some((b.as_ptr(), b.len())) } else { None }) else {
            return kResultFalse;
        };
        if data.is_null() || size_in_bytes.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the plug-in passes somewhere to write both.
        unsafe {
            *data = ptr as *const c_void;
            *size_in_bytes = len as u32;
        }
        kResultOk
    }
}

/// What the controller tells the host: edits, and that something needs the host's attention.
pub(crate) struct Handler {
    pub link: std::sync::Arc<Link>,
}

impl Class for Handler {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.link.report(ParamChange::Begin { id });
        kResultOk
    }

    /// The value goes to the processor, as VST3 leaves to the host, and to Moody.
    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        self.link.send(ParamEvent { id, value });
        self.link.report(ParamChange::Value { id, value });
        kResultOk
    }

    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.link.report(ParamChange::End { id });
        kResultOk
    }

    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        let r = &self.link.requests;
        use RestartFlags_::*;
        if flags & (kReloadComponent | kIoChanged) as int32 != 0 {
            r.restart.store(true, Ordering::Release);
        }
        if flags & kLatencyChanged as int32 != 0 {
            r.latency_changed.store(true, Ordering::Release);
        }
        if flags & (kParamValuesChanged | kParamTitlesChanged) as int32 != 0 {
            r.params_rescan.fetch_or(1, Ordering::AcqRel);
        }
        // New values all at once are a preset loaded: new settings.
        if flags & kParamValuesChanged as int32 != 0 {
            r.state_dirty.store(true, Ordering::Release);
        }
        self.link.wake();
        kResultOk
    }
}

impl IComponentHandler2Trait for Handler {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if state != 0 {
            self.link.requests.state_dirty.store(true, Ordering::Release);
            self.link.wake();
        }
        kResultOk
    }

    /// Editors open from Moody's mixer; a plug-in cannot open one itself.
    unsafe fn requestOpenEditor(&self, _: FIDString) -> tresult {
        kResultFalse
    }

    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }

    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

/// State as bytes, written or read by the plug-in.
#[derive(Default)]
pub(crate) struct Stream {
    bytes: RefCell<Vec<u8>>,
    pos: Cell<usize>,
}

impl Stream {
    pub fn reading(bytes: &[u8]) -> Stream {
        Stream { bytes: RefCell::new(bytes.to_vec()), pos: Cell::new(0) }
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.borrow().clone()
    }

    pub fn rewind(&self) {
        self.pos.set(0);
    }
}

impl Class for Stream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, num_bytes: int32, num_read: *mut int32) -> tresult {
        let bytes = self.bytes.borrow();
        let pos = self.pos.get().min(bytes.len());
        let n = (bytes.len() - pos).min(num_bytes.max(0) as usize);
        if n > 0 {
            if buffer.is_null() {
                return kInvalidArgument;
            }
            // SAFETY: the plug-in's buffer has room for `num_bytes`.
            unsafe { std::ptr::copy_nonoverlapping(bytes[pos..].as_ptr(), buffer as *mut u8, n) };
        }
        self.pos.set(pos + n);
        if !num_read.is_null() {
            // SAFETY: the plug-in passes somewhere to write.
            unsafe { *num_read = n as int32 };
        }
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, num_bytes: int32, num_written: *mut int32) -> tresult {
        let n = num_bytes.max(0) as usize;
        if n > 0 && buffer.is_null() {
            return kInvalidArgument;
        }
        let mut bytes = self.bytes.borrow_mut();
        let pos = self.pos.get();
        if bytes.len() < pos + n {
            bytes.resize(pos + n, 0);
        }
        if n > 0 {
            // SAFETY: the plug-in's buffer holds `num_bytes`.
            bytes[pos..pos + n].copy_from_slice(unsafe { std::slice::from_raw_parts(buffer as *const u8, n) });
        }
        self.pos.set(pos + n);
        if !num_written.is_null() {
            // SAFETY: the plug-in passes somewhere to write.
            unsafe { *num_written = n as int32 };
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let len = self.bytes.borrow().len() as i64;
        let from = match mode as IBStream_::IStreamSeekMode {
            IBStream_::IStreamSeekMode_::kIBSeekSet => 0,
            IBStream_::IStreamSeekMode_::kIBSeekCur => self.pos.get() as i64,
            IBStream_::IStreamSeekMode_::kIBSeekEnd => len,
            _ => return kInvalidArgument,
        };
        let to = (from + pos).clamp(0, len);
        self.pos.set(to as usize);
        if !result.is_null() {
            // SAFETY: the plug-in passes somewhere to write.
            unsafe { *result = to };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the plug-in passes somewhere to write.
        unsafe { *pos = self.pos.get() as int64 };
        kResultOk
    }
}

/// Points one parameter can have in a block; a later one at the same offset replaces it.
const POINTS: usize = 16;

/// The values of one parameter in one block.
pub(crate) struct ParamQueue {
    id: Cell<ParamID>,
    points: [Cell<(int32, ParamValue)>; POINTS],
    len: Cell<usize>,
}

impl Class for ParamQueue {
    type Interfaces = (IParamValueQueue,);
}

impl ParamQueue {
    fn new() -> ParamQueue {
        ParamQueue { id: Cell::new(0), points: std::array::from_fn(|_| Cell::new((0, 0.0))), len: Cell::new(0) }
    }

    fn push(&self, offset: int32, value: ParamValue) -> Option<usize> {
        let len = self.len.get();
        if len > 0 && self.points[len - 1].get().0 == offset {
            self.points[len - 1].set((offset, value));
            return Some(len - 1);
        }
        if len == POINTS {
            return None;
        }
        self.points[len].set((offset, value));
        self.len.set(len + 1);
        Some(len)
    }

    fn last(&self) -> Option<ParamValue> {
        self.len.get().checked_sub(1).map(|i| self.points[i].get().1)
    }
}

impl IParamValueQueueTrait for ParamQueue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }

    unsafe fn getPointCount(&self) -> int32 {
        self.len.get() as int32
    }

    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        if index < 0 || index as usize >= self.len.get() || offset.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        let (o, v) = self.points[index as usize].get();
        // SAFETY: the plug-in passes somewhere to write both.
        unsafe {
            *offset = o;
            *value = v;
        }
        kResultOk
    }

    unsafe fn addPoint(&self, offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        match self.push(offset, value) {
            Some(i) => {
                if !index.is_null() {
                    // SAFETY: the plug-in passes somewhere to write.
                    unsafe { *index = i as int32 };
                }
                kResultOk
            }
            None => kResultFalse,
        }
    }
}

/// The parameter changes of one block, one way: made once with room for `capacity`
/// parameters, so that filling and reading them allocates nothing. Used by one thread at a
/// time, its owner's.
pub(crate) struct ParamChanges {
    queues: Vec<ComWrapper<ParamQueue>>,
    used: Cell<usize>,
}

impl Class for ParamChanges {
    type Interfaces = (IParameterChanges,);
}

impl ParamChanges {
    pub fn new(capacity: usize) -> ParamChanges {
        ParamChanges { queues: (0..capacity).map(|_| ComWrapper::new(ParamQueue::new())).collect(), used: Cell::new(0) }
    }

    fn queue_for(&self, id: ParamID) -> Option<usize> {
        let used = self.used.get();
        if let Some(i) = self.queues[..used].iter().position(|q| q.id.get() == id) {
            return Some(i);
        }
        let q = self.queues.get(used)?;
        q.id.set(id);
        q.len.set(0);
        self.used.set(used + 1);
        Some(used)
    }

    /// A value from the start of the block; the latest for a parameter wins.
    pub fn set(&self, id: ParamID, value: ParamValue) {
        if let Some(i) = self.queue_for(id) {
            self.queues[i].push(0, value);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.used.get() == 0
    }

    pub fn clear(&self) {
        self.used.set(0);
    }

    /// The last value of each parameter.
    pub fn each(&self, mut f: impl FnMut(ParamID, ParamValue)) {
        for q in &self.queues[..self.used.get()] {
            if let Some(v) = q.last() {
                f(q.id.get(), v);
            }
        }
    }
}

impl IParameterChangesTrait for ParamChanges {
    unsafe fn getParameterCount(&self) -> int32 {
        self.used.get() as int32
    }

    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        let q = (index >= 0 && (index as usize) < self.used.get()).then(|| &self.queues[index as usize]);
        q.and_then(|q| q.as_com_ref::<IParamValueQueue>()).map_or(std::ptr::null_mut(), |r| r.as_ptr())
    }

    unsafe fn addParameterData(&self, id: *const ParamID, index: *mut int32) -> *mut IParamValueQueue {
        if id.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: the plug-in passes its parameter's id.
        let Some(i) = self.queue_for(unsafe { *id }) else { return std::ptr::null_mut() };
        if !index.is_null() {
            // SAFETY: the plug-in passes somewhere to write.
            unsafe { *index = i as int32 };
        }
        self.queues[i].as_com_ref::<IParamValueQueue>().map_or(std::ptr::null_mut(), |r| r.as_ptr())
    }
}

/// The note events of one block for the processor: made once with room for `capacity`,
/// so that filling and reading it allocates nothing. Used by one thread at a time.
pub(crate) struct EventList {
    events: RefCell<Vec<Event>>,
    capacity: usize,
}

impl Class for EventList {
    type Interfaces = (IEventList,);
}

impl EventList {
    pub fn new(capacity: usize) -> EventList {
        EventList { events: RefCell::new(Vec::with_capacity(capacity)), capacity }
    }

    /// A note-on or note-off at `offset` in the block; other messages are not events in
    /// VST3 (controllers go as parameters, `IMidiMapping`).
    pub fn push_note(&self, offset: i32, bytes: [u8; 3]) {
        let mut events = self.events.borrow_mut();
        if events.len() == self.capacity {
            return;
        }
        let (status, channel, pitch) = (bytes[0] & 0xf0, (bytes[0] & 15) as i16, bytes[1] as i16);
        let velocity = bytes[2] as f32 / 127.0;
        let (r#type, body) = match status {
            0x90 if bytes[2] > 0 => (
                Event_::EventTypes_::kNoteOnEvent,
                Event__type0 { noteOn: NoteOnEvent { channel, pitch, tuning: 0.0, velocity, length: 0, noteId: -1 } },
            ),
            0x80 | 0x90 => (
                Event_::EventTypes_::kNoteOffEvent,
                Event__type0 { noteOff: NoteOffEvent { channel, pitch, velocity, noteId: -1, tuning: 0.0 } },
            ),
            _ => return,
        };
        events.push(Event {
            busIndex: 0,
            sampleOffset: offset,
            ppqPosition: 0.0,
            flags: 0,
            r#type: r#type as u16,
            __field0: body,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.events.borrow().is_empty()
    }

    pub fn clear(&self) {
        self.events.borrow_mut().clear();
    }
}

impl IEventListTrait for EventList {
    unsafe fn getEventCount(&self) -> int32 {
        self.events.borrow().len() as int32
    }

    unsafe fn getEvent(&self, index: int32, e: *mut Event) -> tresult {
        let events = self.events.borrow();
        match (index >= 0).then(|| events.get(index as usize)).flatten() {
            Some(event) if !e.is_null() => {
                // SAFETY: the plug-in passes somewhere to write an event.
                unsafe { *e = *event };
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn addEvent(&self, _: *mut Event) -> tresult {
        kResultFalse
    }
}
