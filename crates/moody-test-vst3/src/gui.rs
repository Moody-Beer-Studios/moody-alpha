//! The test editor (`IPlugView` on an `NSView`): a plain coloured view of a known size,
//! resizable between known bounds, which asks the host for a size when told to. Every call is
//! written down with whether it came on the main thread, for `moody_test_vst3_gui_calls`.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSBoxType, NSColor, NSTitlePosition, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use crate::{GuiKind, Plugin};

/// The size a view opens at, and the bounds it can be resized within.
pub const SIZE: (i32, i32) = (400, 300);
pub const MIN: (i32, i32) = (200, 150);
pub const MAX: (i32, i32) = (800, 600);
/// The view's colour, sRGB.
pub const COLOUR: (f64, f64, f64) = (0.6, 0.3, 0.2);
/// The size it asks the host for when told to (`request::RESIZE`).
pub const ASKED: (i32, i32) = (600, 450);

/// What the view asks of the host, set through `PARAM_GUI_REQUEST`.
pub mod request {
    pub const RESIZE: u32 = 1;
}

/// The calls of every view in this copy of the library: tests load a copy of their own.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The calls the views received, one a line, each followed by " off the main thread" when it
/// was. Writes as much as fits in `out` and returns the length of the whole.
#[unsafe(no_mangle)]
pub extern "C" fn moody_test_vst3_gui_calls(out: *mut u8, capacity: usize) -> usize {
    let text = CALLS.lock().unwrap_or_else(|e| e.into_inner()).join("\n");
    let n = text.len().min(capacity);
    if !out.is_null() {
        // SAFETY: the caller gives a buffer of `capacity` bytes.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, n) };
    }
    text.len()
}

unsafe extern "C" {
    fn pthread_main_np() -> i32;
}

pub struct View {
    broken: bool,
    size: Cell<(i32, i32)>,
    frame: RefCell<Option<ComPtr<IPlugFrame>>>,
    view: RefCell<Option<Retained<NSBox>>>,
    /// The controller's count of calls off the main thread, shared with it.
    errors: Arc<AtomicU32>,
}

impl Class for View {
    type Interfaces = (IPlugView,);
}

impl View {
    fn called(&self, call: &str) {
        // SAFETY: a plain libc call.
        let main = unsafe { pthread_main_np() } == 1;
        if !main {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
        let line = if main { call.to_owned() } else { format!("{call} off the main thread") };
        CALLS.lock().unwrap_or_else(|e| e.into_inner()).push(line);
    }

    fn resize_view(&self) {
        if let Some(view) = &*self.view.borrow() {
            let (w, h) = self.size.get();
            view.setFrameSize(NSSize::new(w as f64, h as f64));
        }
    }
}

fn fits((w, h): (i32, i32)) -> bool {
    (MIN.0..=MAX.0).contains(&w) && (MIN.1..=MAX.1).contains(&h)
}

/// A view for the controller, which keeps it to make requests of the host through.
pub(crate) fn create_view<const ROLE: u8>(plugin: &Plugin<ROLE>) -> *mut IPlugView {
    let errors = plugin.gui_thread_errors.clone();
    let view = ComWrapper::new(View {
        broken: plugin.gui == GuiKind::Broken,
        size: Cell::new(SIZE),
        frame: RefCell::new(None),
        view: RefCell::new(None),
        errors,
    });
    view.called("createView");
    *plugin.ctrl.view.borrow_mut() = Some(view.clone());
    view.to_com_ptr::<IPlugView>().map_or(std::ptr::null_mut(), |v| v.into_raw())
}

/// Asks the host what `ask` says, through the frame it gave the view.
pub(crate) fn request<const ROLE: u8>(plugin: &Plugin<ROLE>, ask: u32) {
    let Some(view) = plugin.ctrl.view.borrow().clone() else { return };
    let Some(frame) = view.frame.borrow().clone() else { return };
    if ask == request::RESIZE {
        let mut rect = ViewRect { left: 0, top: 0, right: ASKED.0, bottom: ASKED.1 };
        let ptr = view.as_com_ref::<IPlugView>().map_or(std::ptr::null_mut(), |v| v.as_ptr());
        // SAFETY: the host's frame, with our view and the size it wants.
        unsafe { frame.resizeView(ptr, &mut rect) };
    }
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, kind: FIDString) -> tresult {
        self.called("isPlatformTypeSupported");
        // SAFETY: the host passes a nul-terminated type.
        if !kind.is_null() && unsafe { CStr::from_ptr(kind) } == c"NSView" { kResultTrue } else { kResultFalse }
    }

    unsafe fn attached(&self, parent: *mut c_void, kind: FIDString) -> tresult {
        self.called("attached");
        // SAFETY: the host passes a nul-terminated type.
        if self.broken || parent.is_null() || kind.is_null() || unsafe { CStr::from_ptr(kind) } != c"NSView" {
            return kResultFalse;
        }
        let Some(mtm) = MainThreadMarker::new() else { return kResultFalse };
        // SAFETY: the host gives an NSView* that lives until `removed`.
        let parent = unsafe { &*(parent as *const NSView) };
        let (w, h) = self.size.get();
        let view = NSBox::initWithFrame(mtm.alloc(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)));
        view.setBoxType(NSBoxType::Custom);
        view.setTitlePosition(NSTitlePosition::NoTitle);
        view.setBorderWidth(0.0);
        view.setContentViewMargins(NSSize::new(0.0, 0.0));
        let (r, g, b) = COLOUR;
        view.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0));
        parent.addSubview(&view);
        *self.view.borrow_mut() = Some(view);
        kResultOk
    }

    unsafe fn removed(&self) -> tresult {
        self.called("removed");
        if let Some(view) = self.view.borrow_mut().take() {
            view.removeFromSuperview();
        }
        kResultOk
    }

    unsafe fn onWheel(&self, _: f32) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyDown(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        self.called("getSize");
        let (w, h) = self.size.get();
        // SAFETY: the host passes a rect to fill.
        unsafe { *size = ViewRect { left: 0, top: 0, right: w, bottom: h } };
        kResultOk
    }

    unsafe fn onSize(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: the host passes the new size.
        let r = unsafe { *size };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        self.called(&format!("onSize {w}x{h}"));
        if !fits((w, h)) {
            return kResultFalse;
        }
        self.size.set((w, h));
        self.resize_view();
        kResultTrue
    }

    unsafe fn onFocus(&self, _: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        self.called(if frame.is_null() { "setFrame none" } else { "setFrame" });
        // SAFETY: the host's frame, kept with a reference of our own until it takes it back.
        *self.frame.borrow_mut() = unsafe { ComRef::from_raw(frame) }.map(|f| f.to_com_ptr());
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        self.called("canResize");
        kResultTrue
    }

    unsafe fn checkSizeConstraint(&self, rect: *mut ViewRect) -> tresult {
        self.called("checkSizeConstraint");
        // SAFETY: the host passes a rect we may change.
        let r = unsafe { &mut *rect };
        r.right = r.left + (r.right - r.left).clamp(MIN.0, MAX.0);
        r.bottom = r.top + (r.bottom - r.top).clamp(MIN.1, MAX.1);
        kResultTrue
    }
}
