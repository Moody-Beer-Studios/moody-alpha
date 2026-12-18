//! The test editors (`clap.gui`, Cocoa only): a plain coloured view of a known size,
//! resizable between known bounds, with a timer (through the host's `clap.timer-support`)
//! that counts into a parameter. Every call is written down with whether it came on the
//! main thread, for `moody_test_clap_gui_calls`.

use crate::{GuiKind, Plugin, this};
use clap_sys::ext::gui::*;
use clap_sys::ext::timer_support::*;
use clap_sys::plugin::clap_plugin;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSBoxType, NSColor, NSTitlePosition, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::ffi::{CStr, c_char};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

/// The size an editor opens at, and the bounds it can be resized within.
pub const SIZE: (u32, u32) = (400, 300);
pub const MIN: (u32, u32) = (200, 150);
pub const MAX: (u32, u32) = (800, 600);
/// The editor's colour, sRGB.
pub const COLOUR: (f64, f64, f64) = (0.2, 0.6, 0.4);
/// How often its timer fires, in ms.
pub const TIMER_MS: u32 = 10;
/// The size it asks the host for when told to (`GuiRequest::Resize`).
pub const ASKED: (u32, u32) = (600, 450);

/// What the editor asks of the host at its next timer, set through `PARAM_GUI_REQUEST`.
pub mod request {
    pub const RESIZE: u32 = 1;
    pub const HIDE: u32 = 2;
    pub const SHOW: u32 = 3;
    pub const CLOSED: u32 = 4;
    pub const HINTS_CHANGED: u32 = 5;
}

/// What the editor holds while it exists. Main thread only.
#[derive(Default)]
pub struct Editor {
    created: bool,
    size: (u32, u32),
    timer: Option<u32>,
    view: Option<Retained<NSBox>>,
}

/// The calls of every editor in this copy of the library: tests load a copy of their own.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The calls the editors received, one a line, each followed by " off the main thread" when
/// it was. Writes as much as fits in `out` and returns the length of the whole.
#[unsafe(no_mangle)]
pub extern "C" fn moody_test_clap_gui_calls(out: *mut u8, capacity: usize) -> usize {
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

impl Plugin {
    /// The process's main thread, which AppKit needs, and the host's, which CLAP does.
    fn on_main(&self) -> bool {
        // SAFETY: a plain libc call.
        let main = unsafe { pthread_main_np() } == 1;
        let before = self.thread_errors.load(Ordering::Relaxed);
        self.check(true);
        main && self.thread_errors.load(Ordering::Relaxed) == before
    }

    fn called(&self, call: &str) {
        let main = self.on_main();
        if !main {
            self.gui_thread_errors.fetch_add(1, Ordering::Relaxed);
        }
        let line = if main { call.to_owned() } else { format!("{call} off the main thread") };
        CALLS.lock().unwrap_or_else(|e| e.into_inner()).push(line);
    }

    fn supports(&self, api: *const c_char, floating: bool) -> bool {
        // SAFETY: the host passes a nul-terminated api name.
        let cocoa = !api.is_null() && unsafe { CStr::from_ptr(api) } == CLAP_WINDOW_API_COCOA;
        cocoa
            && match self.gui {
                GuiKind::Embedded | GuiKind::Broken => !floating,
                GuiKind::Floating => floating,
                GuiKind::None => false,
            }
    }

    fn resize_view(&self) {
        if let Some(view) = &self.editor.view {
            view.setFrameSize(NSSize::new(self.editor.size.0 as f64, self.editor.size.1 as f64));
        }
    }

    /// What the next timer asks of the host, as an editor asks from its event handlers.
    fn ask_host(&self) {
        let ask = self.gui_request.swap(0, Ordering::Relaxed);
        if ask == 0 || self.host_gui.is_null() {
            return;
        }
        // SAFETY: the host's extension lives as long as the plug-in; these calls are allowed
        // on the main thread, where timers fire.
        unsafe {
            let gui = &*self.host_gui;
            match ask {
                request::RESIZE => {
                    gui.request_resize.unwrap()(self.host, ASKED.0, ASKED.1);
                }
                request::HIDE => {
                    gui.request_hide.unwrap()(self.host);
                }
                request::SHOW => {
                    gui.request_show.unwrap()(self.host);
                }
                request::CLOSED => gui.closed.unwrap()(self.host, true),
                request::HINTS_CHANGED => gui.resize_hints_changed.unwrap()(self.host),
                _ => {}
            }
        }
    }
}

pub static GUI: clap_plugin_gui = clap_plugin_gui {
    is_api_supported: Some(is_api_supported),
    get_preferred_api: Some(get_preferred_api),
    create: Some(create),
    destroy: Some(destroy),
    set_scale: Some(set_scale),
    get_size: Some(get_size),
    can_resize: Some(can_resize),
    get_resize_hints: Some(get_resize_hints),
    adjust_size: Some(adjust_size),
    set_size: Some(set_size),
    set_parent: Some(set_parent),
    set_transient: Some(set_transient),
    suggest_title: Some(suggest_title),
    show: Some(show),
    hide: Some(hide),
};

pub static TIMER: clap_plugin_timer_support = clap_plugin_timer_support { on_timer: Some(on_timer) };

/// The plug-in behind `p`, its call written down.
///
/// # Safety
/// As for `this`.
unsafe fn called<'a>(p: *const clap_plugin, call: &str) -> &'a mut Plugin {
    // SAFETY: as the caller promises.
    let plugin = unsafe { this(p) };
    plugin.called(call);
    plugin
}

unsafe extern "C" fn is_api_supported(p: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "is_api_supported") }.supports(api, floating)
}

unsafe extern "C" fn get_preferred_api(p: *const clap_plugin, api: *mut *const c_char, floating: *mut bool) -> bool {
    // SAFETY: called by the host on a live plug-in, with somewhere to write.
    unsafe {
        let plugin = called(p, "get_preferred_api");
        *api = CLAP_WINDOW_API_COCOA.as_ptr();
        *floating = plugin.gui == GuiKind::Floating;
    }
    true
}

unsafe extern "C" fn create(p: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { called(p, if floating { "create floating" } else { "create" }) };
    if !plugin.supports(api, floating) || plugin.gui == GuiKind::Broken || plugin.editor.created {
        return false;
    }
    plugin.editor.created = true;
    plugin.editor.size = SIZE;
    if !plugin.host_timers.is_null() {
        let mut id = 0;
        // SAFETY: the host's extension lives as long as the plug-in; registering is a
        // main-thread call, which this is.
        if unsafe { (*plugin.host_timers).register_timer.unwrap()(plugin.host, TIMER_MS, &mut id) } {
            plugin.editor.timer = Some(id);
        }
    }
    true
}

unsafe extern "C" fn destroy(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { called(p, "destroy") };
    if let Some(id) = plugin.editor.timer.take() {
        // SAFETY: as in `create`.
        unsafe { (*plugin.host_timers).unregister_timer.unwrap()(plugin.host, id) };
    }
    if let Some(view) = plugin.editor.view.take() {
        view.removeFromSuperview();
    }
    plugin.editor.created = false;
}

unsafe extern "C" fn set_scale(p: *const clap_plugin, _: f64) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "set_scale") };
    false
}

unsafe extern "C" fn get_size(p: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    // SAFETY: called by the host on a live plug-in, with somewhere to write.
    unsafe {
        let plugin = called(p, "get_size");
        (*width, *height) = plugin.editor.size;
    }
    true
}

unsafe extern "C" fn can_resize(p: *const clap_plugin) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "can_resize") }.gui == GuiKind::Embedded
}

unsafe extern "C" fn get_resize_hints(p: *const clap_plugin, hints: *mut clap_gui_resize_hints) -> bool {
    // SAFETY: called by the host on a live plug-in, with somewhere to write.
    unsafe {
        called(p, "get_resize_hints");
        *hints = clap_gui_resize_hints {
            can_resize_horizontally: true,
            can_resize_vertically: true,
            preserve_aspect_ratio: false,
            aspect_ratio_width: 0,
            aspect_ratio_height: 0,
        };
    }
    true
}

unsafe extern "C" fn adjust_size(p: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    // SAFETY: called by the host on a live plug-in with sizes to change.
    unsafe {
        called(p, "adjust_size");
        *width = (*width).clamp(MIN.0, MAX.0);
        *height = (*height).clamp(MIN.1, MAX.1);
    }
    true
}

unsafe extern "C" fn set_size(p: *const clap_plugin, width: u32, height: u32) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { called(p, &format!("set_size {width}x{height}")) };
    if !(MIN.0..=MAX.0).contains(&width) || !(MIN.1..=MAX.1).contains(&height) {
        return false;
    }
    plugin.editor.size = (width, height);
    plugin.resize_view();
    true
}

unsafe extern "C" fn set_parent(p: *const clap_plugin, window: *const clap_window) -> bool {
    // SAFETY: called by the host on a live plug-in with a window.
    let (plugin, window) = unsafe { (called(p, "set_parent"), &*window) };
    let Some(mtm) = MainThreadMarker::new() else { return false };
    // SAFETY: the api says which member of the union is set.
    let parent = unsafe {
        if window.api.is_null() || CStr::from_ptr(window.api) != CLAP_WINDOW_API_COCOA || window.specific.cocoa.is_null() {
            return false;
        }
        &*(window.specific.cocoa as *const NSView)
    };
    let (w, h) = plugin.editor.size;
    let view = NSBox::initWithFrame(mtm.alloc(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)));
    view.setBoxType(NSBoxType::Custom);
    view.setTitlePosition(NSTitlePosition::NoTitle);
    view.setBorderWidth(0.0);
    view.setContentViewMargins(NSSize::new(0.0, 0.0));
    let (r, g, b) = COLOUR;
    view.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0));
    parent.addSubview(&view);
    plugin.editor.view = Some(view);
    true
}

unsafe extern "C" fn set_transient(p: *const clap_plugin, _: *const clap_window) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "set_transient") };
    true
}

unsafe extern "C" fn suggest_title(p: *const clap_plugin, title: *const c_char) {
    // SAFETY: called by the host on a live plug-in with a nul-terminated title.
    unsafe { called(p, &format!("suggest_title {}", CStr::from_ptr(title).to_string_lossy())) };
}

unsafe extern "C" fn show(p: *const clap_plugin) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "show") };
    true
}

unsafe extern "C" fn hide(p: *const clap_plugin) -> bool {
    // SAFETY: called by the host on a live plug-in.
    unsafe { called(p, "hide") };
    true
}

unsafe extern "C" fn on_timer(p: *const clap_plugin, id: u32) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    if !plugin.on_main() {
        plugin.gui_thread_errors.fetch_add(1, Ordering::Relaxed);
    }
    if plugin.editor.timer == Some(id) {
        plugin.ticks.fetch_add(1, Ordering::Relaxed);
        plugin.ask_host();
    }
}
