//! No editor windows on this platform: `available` says so and nothing else is reached.

use crate::PluginError;
use crate::editor::{EditorBar, Place, View};
use crate::host::Waker;
use std::ffi::c_void;
use std::rc::Rc;

pub(crate) fn available_here() -> bool {
    false
}

pub(crate) fn available() -> bool {
    false
}

pub(crate) fn main_view() -> Option<*mut c_void> {
    None
}

pub(crate) fn app_active() -> Option<bool> {
    None
}

pub(crate) struct EditorWindow;

impl EditorWindow {
    pub fn new(_: &str, _: (u32, u32), _: Option<Place>, _: Rc<dyn View>, _: Option<Waker>) -> Result<Self, PluginError> {
        let _ = super::off_screen();
        Err(PluginError("plug-in editors are not available on this platform yet".into()))
    }

    pub fn parent(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn set_title(&self, _: &str) {}

    pub fn show(&self) {}

    pub fn hide(&self) {}

    pub fn set_resizable(&self, _: bool, _: Option<(u32, u32)>) {}

    pub fn resizable(&self) -> bool {
        false
    }

    pub fn resize(&self, _: (u32, u32)) {}

    pub fn place(&self) -> Place {
        (0.0, 0.0)
    }

    pub fn take_close_asked(&self) -> bool {
        false
    }

    pub fn take_space(&self) -> u32 {
        0
    }

    pub fn take_keys(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn set_bar(&self, _: &EditorBar) {}

    pub fn take_bypass(&self) -> u32 {
        0
    }

    pub fn take_replace(&self) -> Option<String> {
        None
    }

    pub fn detach(&self) {}

    pub fn close(self) {}
}
