//! The trackpad's fingers from Apple's private MultitouchSupport framework, loaded at run
//! time: every finger's place and how much of it touches, about 100 times a second, with no
//! click and no pointer over the window. The public way (`NSTouch`) has nothing on how hard
//! a finger lands, and its pressure comes only with a click (tried in `spikes/drumpad`).

use super::{Contact, Pads};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::{Arc, Mutex, OnceLock};

/// One contact as the framework hands it over. The layout is reverse engineered; it has been
/// the same since 10.5 and is what every tool that reads it uses: 96 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
// Every field is there for the layout; only some are read.
#[allow(dead_code)]
struct Finger {
    frame: c_int,
    timestamp: f64,
    identifier: c_int,
    /// 1, 2 hovering; 3 making touch; 4 touching; 5 breaking touch; 6, 7 leaving.
    state: c_int,
    finger_id: c_int,
    hand_id: c_int,
    position: [f32; 2],
    velocity: [f32; 2],
    size: f32,
    pressure: f32,
    angle: f32,
    major: f32,
    minor: f32,
    absolute: [f32; 4],
    unknown: [c_int; 2],
    density: f32,
}

const _: () = assert!(std::mem::size_of::<Finger>() == 96);

type Callback = extern "C" fn(device: *mut c_void, fingers: *const Finger, count: c_int, timestamp: f64, frame: c_int) -> c_int;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

/// Where the framework's frames go: the window's pads, whose clock their times count by.
static PADS: OnceLock<Arc<Mutex<Pads>>> = OnceLock::new();

extern "C" fn contacts(device: *mut c_void, fingers: *const Finger, count: c_int, _timestamp: f64, _frame: c_int) -> c_int {
    let Some(pads) = PADS.get() else { return 0 };
    let fingers = if fingers.is_null() || count <= 0 {
        &[][..]
    } else {
        // SAFETY: the framework passes `count` contacts, alive for the call.
        unsafe { std::slice::from_raw_parts(fingers, count as usize) }
    };
    // Each trackpad (the built-in one, a Magic Trackpad) numbers its contacts from zero.
    let group = (device as usize as u64 >> 4) as u32;
    let down: Vec<Contact> = fingers
        .iter()
        .filter(|f| f.state == 3 || f.state == 4)
        .map(|f| Contact {
            id: f.identifier as u32 as u64 | ((group as u64) << 32),
            x: f.position[0],
            y: f.position[1],
            size: f.size,
        })
        .collect();
    let mut pads = pads.lock().unwrap_or_else(|e| e.into_inner());
    let now = pads.now();
    pads.frame(now, Some(group), &down);
    0
}

/// Starts the framework's frames going to `pads`, for the life of the process.
pub(super) fn listen(pads: Arc<Mutex<Pads>>) -> Result<(), String> {
    const PATH: &CStr = c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";
    if PADS.set(pads).is_err() {
        return Ok(());
    }
    // SAFETY: plain C calls; every pointer is checked before it is used.
    unsafe {
        let lib = dlopen(PATH.as_ptr(), 2 /* RTLD_NOW */);
        if lib.is_null() {
            let why = dlerror();
            let why = if why.is_null() { "not found".into() } else { CStr::from_ptr(why).to_string_lossy().into_owned() };
            return Err(format!("the trackpad's fingers cannot be read: {why}"));
        }
        let sym = |name: &CStr| {
            let f = dlsym(lib, name.as_ptr());
            if f.is_null() { Err(format!("the trackpad's fingers cannot be read: no {}", name.to_string_lossy())) } else { Ok(f) }
        };
        let create_list: extern "C" fn() -> *const c_void = std::mem::transmute(sym(c"MTDeviceCreateList")?);
        let register: extern "C" fn(*const c_void, Callback) = std::mem::transmute(sym(c"MTRegisterContactFrameCallback")?);
        let start: extern "C" fn(*const c_void, c_int) -> c_int = std::mem::transmute(sym(c"MTDeviceStart")?);
        let list = create_list();
        if list.is_null() || CFArrayGetCount(list) == 0 {
            return Err("no trackpad was found".into());
        }
        for i in 0..CFArrayGetCount(list) {
            let device = CFArrayGetValueAtIndex(list, i);
            register(device, contacts);
            start(device, 0);
        }
        // The list and its devices are kept for the life of the process.
    }
    Ok(())
}

/// Holds the pointer still, so that drumming neither moves it nor clicks out of the window.
pub(super) fn hold_pointer(hold: bool) {
    // SAFETY: a plain call; macOS lets go again when the process ends.
    unsafe {
        CGAssociateMouseAndMouseCursorPosition(u32::from(!hold));
    }
}
