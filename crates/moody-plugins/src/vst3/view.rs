//! A VST3 plug-in's editor: the controller's `IPlugView`, embedded as an `NSView` in the same
//! window of Moody's that CLAP editors get (`window`), on the UI thread. It is made when
//! opened and released when closed, and the handle closes it before it lets go of the plug-in.
//!
//! VST3 cannot say whether there is an editor without being asked for one, so a plug-in is
//! taken to have one until it says otherwise, and then remembered not to. A size the plug-in
//! asks for (`IPlugFrame::resizeView`) is met in the next `tick`, as CLAP's are; macOS editors
//! need nothing else of the host (`IRunLoop` is Linux's).

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper};

use super::com::Link;
use super::instance::Vst3Handle;
use crate::editor::{EditorBar, FALLBACK_SIZE, Place, View};
use crate::window::{self, EditorWindow};
use crate::{PluginError, Tick};

pub(crate) struct Editor {
    view: ComPtr<IPlugView>,
    /// What the view was given to ask for sizes; it holds a reference while it wants one.
    _frame: ComWrapper<Frame>,
    window: EditorWindow,
    pub title: String,
}

/// Where the view asks to be resized.
struct Frame {
    link: Arc<Link>,
}

impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for Frame {
    /// Met in the next `tick`, which calls the view's `onSize` once the window has the size.
    unsafe fn resizeView(&self, _: *mut IPlugView, size: *mut ViewRect) -> tresult {
        if size.is_null() || !self.link.requests.editor_open.load(Ordering::Acquire) {
            return kInvalidArgument;
        }
        // SAFETY: the plug-in passes the size it wants.
        let r = unsafe { *size };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return kInvalidArgument;
        }
        self.link.requests.gui.lock().unwrap_or_else(|e| e.into_inner()).resize = Some((w as u32, h as u32));
        self.link.wake();
        kResultTrue
    }
}

fn rect((w, h): (u32, u32)) -> ViewRect {
    ViewRect { left: 0, top: 0, right: w as i32, bottom: h as i32 }
}

/// The view as the window calls it.
struct Calls(ComPtr<IPlugView>);

impl View for Calls {
    fn adjust(&self, size: (u32, u32)) -> (u32, u32) {
        let mut r = rect(size);
        // SAFETY: checkSizeConstraint on the UI thread with a rect it may change.
        let ok = unsafe { self.0.checkSizeConstraint(&mut r) } == kResultTrue;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if ok && w > 0 && h > 0 { (w as u32, h as u32) } else { size }
    }

    fn set_size(&self, size: (u32, u32)) -> bool {
        let mut r = rect(size);
        // SAFETY: onSize on the UI thread with the size the window now has.
        unsafe { self.0.onSize(&mut r) == kResultTrue }
    }
}

impl Vst3Handle {
    /// Whether it may have an editor Moody can show here: it has a controller and has not
    /// said it has none.
    pub fn has_editor(&self) -> bool {
        window::available_here() && self.instance.controller_exists() && !self.no_editor.get()
    }

    pub fn open_editor(&mut self, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<(), PluginError> {
        let name = self.instance.info.name.clone();
        if let Some(editor) = &mut self.editor {
            editor.window.set_title(title);
            editor.window.set_bar(bar);
            editor.window.show();
            editor.title = title.to_owned();
            return Ok(());
        }
        if !self.has_editor() {
            return Err(PluginError(format!("“{name}” has no editor")));
        }
        if !self.instance.is_main_thread() || !window::available() {
            return Err(PluginError(format!("the editor of “{name}” opens only on the main thread")));
        }
        let platform = kPlatformTypeNSView;
        let view = self.instance.create_view();
        // SAFETY: isPlatformTypeSupported on the UI thread of a view just made.
        let view = view.filter(|v| unsafe { v.isPlatformTypeSupported(platform) } == kResultTrue);
        let Some(view) = view else {
            self.no_editor.set(true);
            return Err(PluginError(format!("“{name}” has no editor Moody can show here")));
        };
        let frame = ComWrapper::new(Frame { link: self.link().clone() });
        let requests = &self.link().requests;
        // What it asked before it had an editor is not for this one.
        *requests.gui.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        requests.editor_open.store(true, Ordering::Release);
        let fail = |view: &ComPtr<IPlugView>, why: String| {
            requests.editor_open.store(false, Ordering::Release);
            // SAFETY: the view lets go of its frame before it is released.
            unsafe { view.setFrame(std::ptr::null_mut()) };
            Err(PluginError(why))
        };
        let mut size = rect(FALLBACK_SIZE);
        // SAFETY: setFrame, getSize and canResize on the UI thread, before the view is
        // attached, as VST3 has them; the frame outlives the view's use of it.
        let (size, resizable) = unsafe {
            view.setFrame(frame.as_com_ref::<IPlugFrame>().map_or(std::ptr::null_mut(), |f| f.as_ptr()));
            let ok = view.getSize(&mut size) == kResultOk && size.right > size.left && size.bottom > size.top;
            let size = if ok { ((size.right - size.left) as u32, (size.bottom - size.top) as u32) } else { FALLBACK_SIZE };
            (size, view.canResize() == kResultTrue)
        };
        let window = match EditorWindow::new(title, size, place, Rc::new(Calls(view.clone())), self.link().waker()) {
            Ok(window) => window,
            Err(e) => return fail(&view, e.0),
        };
        window.set_resizable(resizable, None);
        window.set_bar(bar);
        // SAFETY: attached on the UI thread with our window's content view, which lives until
        // after `removed`.
        if unsafe { view.attached(window.parent(), platform) } != kResultOk {
            window.close();
            return fail(&view, format!("“{name}” could not open its editor"));
        }
        window.show();
        self.editor = Some(Editor { view, _frame: frame, window, title: title.to_owned() });
        Ok(())
    }

    /// Closes the editor, if open: the view is removed from its window before the window goes.
    pub fn close_editor(&mut self) {
        let Some(editor) = self.editor.take() else { return };
        self.link().requests.editor_open.store(false, Ordering::Release);
        editor.window.detach();
        // SAFETY: removed and setFrame on the UI thread of an attached view, its last calls.
        unsafe {
            editor.view.removed();
            editor.view.setFrame(std::ptr::null_mut());
        }
        drop(editor.view);
        editor.window.close();
    }

    pub fn set_editor_bar(&mut self, bar: &EditorBar) {
        if let Some(editor) = &self.editor {
            editor.window.set_bar(bar);
        }
    }

    pub fn editor_place(&self) -> Option<Place> {
        self.editor.as_ref().map(|e| e.window.place())
    }

    #[cfg(target_os = "macos")]
    pub fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        self.editor.as_ref().map(|e| e.window.ns_window())
    }

    /// Meets what the plug-in asked of its editor and what happened in its window.
    pub(super) fn tick_editor(&mut self, tick: &mut Tick) {
        let asks = std::mem::take(&mut *self.link().requests.gui.lock().unwrap_or_else(|e| e.into_inner()));
        let Some(editor) = &self.editor else { return };
        if editor.window.take_close_asked() {
            self.close_editor();
            tick.editor_closed = true;
            return;
        }
        tick.space += editor.window.take_space();
        tick.bypass += editor.window.take_bypass();
        tick.replace = editor.window.take_replace().or(tick.replace.take());
        tick.keys.extend(editor.window.take_keys());
        if let Some(size) = asks.resize {
            editor.window.resize(size);
            let mut r = rect(size);
            // SAFETY: onSize on the UI thread, once the window has the size the view asked for.
            unsafe { editor.view.onSize(&mut r) };
        }
    }
}
