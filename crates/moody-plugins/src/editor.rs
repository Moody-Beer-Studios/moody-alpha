//! A plug-in's own editor (`clap.gui`), opened on the handle as CLAP binds it to the main
//! thread. Moody prefers to embed it: the plug-in's view goes into a window Moody makes
//! (`window`), which Moody moves, resizes and closes. A plug-in that only has a floating
//! window of its own gets that.
//!
//! An editor is created when it is opened and destroyed when its window closes, so a closed
//! editor holds nothing and its timers stop. The handle closes it before it lets go of the
//! plug-in (its `Drop`), so no window outlives the plug-in whose view it shows.

use crate::PluginError;
use crate::plugin::{ClapHandle, Tick};
use crate::window::{self, EditorWindow};
use clap_sys::ext::gui::*;
use clap_sys::plugin::clap_plugin;
use std::ffi::{CString, c_void};
use std::sync::atomic::Ordering;

/// Where an editor window's top-left corner is on the screen, in points from the bottom
/// left of the main screen, as AppKit counts.
pub type Place = (f64, f64);

/// The host bar over an embedded editor (the design page's `plugins`): after the system's
/// lights a bypass switch and the plug-in's name, and at the right end the track it is on as
/// a chip with the track's colour, in Moody's colours (sRGB with alpha), as a built-in's
/// window has them. Moody says what it shows; a press on the switch comes back in `Tick`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EditorBar {
    /// The plug-in's name.
    #[serde(default)]
    pub name: String,
    pub track: String,
    /// The track's colour, for the chip's dot: none for the master and the monitor.
    #[serde(default)]
    pub colour: Option<[u8; 4]>,
    /// The chip's ground: a button's.
    #[serde(default = "chip_ground")]
    pub chip: [u8; 4],
    /// Full while the plug-in works, a ring while it is bypassed.
    pub works: bool,
    pub ground: [u8; 4],
    pub text: [u8; 4],
    pub dim: [u8; 4],
    /// The switch while it works: green, as a meter that sees signal.
    pub on: [u8; 4],
    /// What may take the plug-in's place (the design page's `replace`): a press on the name
    /// offers them in a menu under it, and the one chosen comes back in `Tick::replace`.
    /// None, and the name is only a name.
    #[serde(default)]
    pub replace: Vec<BarChoice>,
}

/// A line of the menu under the bar's name: what it says, the note after it, and the kind
/// `fx.replace` takes. The one in place is `current`, ticked and not chosen.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BarChoice {
    pub title: String,
    #[serde(default)]
    pub note: String,
    pub value: String,
    #[serde(default)]
    pub current: bool,
}

fn chip_ground() -> [u8; 4] {
    [0x3a, 0x3e, 0x47, 0xff]
}

impl Default for EditorBar {
    /// The dark theme's, with no track: what a window opened outside Moody's window shows.
    fn default() -> EditorBar {
        EditorBar {
            name: String::new(),
            track: String::new(),
            colour: None,
            chip: chip_ground(),
            works: true,
            ground: [0x33, 0x36, 0x3c, 0xff],
            text: [0xe6, 0xe6, 0xe6, 0xff],
            dim: [0x9a, 0x9e, 0xa6, 0xff],
            on: [0x4c, 0xc2, 0x6e, 0xff],
            replace: Vec::new(),
        }
    }
}

/// The size of an editor that cannot say what size it is.
pub(crate) const FALLBACK_SIZE: (u32, u32) = (640, 480);

/// What Moody's window around an embedded editor asks of the plug-in's view as the user
/// resizes it, whatever the format. Called on the main thread while the view lives: the window
/// lets go of it (`detach`) before the plug-in's editor goes.
pub(crate) trait View {
    /// The size nearest to `size` that the editor can take.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn adjust(&self, size: (u32, u32)) -> (u32, u32);
    /// Tells the editor its new size; false when it refused it.
    fn set_size(&self, size: (u32, u32)) -> bool;
}

pub(crate) struct Editor {
    /// Moody's window around an embedded editor; none for a floating one.
    window: Option<EditorWindow>,
    /// Hidden at the plug-in's request; shown again by its request or by opening it.
    hidden: bool,
    title: String,
}

/// The calls of a plug-in's `clap.gui`. Copied into its window, which clears its copy before
/// the editor is destroyed; every call is made on the main thread.
#[derive(Clone, Copy)]
pub(crate) struct Gui {
    plugin: *const clap_plugin,
    ext: *const clap_plugin_gui,
}

impl Gui {
    fn ext(&self) -> &clap_plugin_gui {
        // SAFETY: a plug-in's extension table lives as long as the plug-in, and a `Gui` is
        // only used while the plug-in is (see the type's comment).
        unsafe { &*self.ext }
    }

    fn supports(&self, floating: bool) -> bool {
        // SAFETY: as for every call here: the plug-in is live, this is its main thread, and
        // pointers passed are valid for the call.
        unsafe { self.ext().is_api_supported.is_some_and(|f| f(self.plugin, CLAP_WINDOW_API_COCOA.as_ptr(), floating)) }
    }

    fn create(&self, floating: bool) -> bool {
        // SAFETY: see `supports`.
        unsafe { self.ext().create.is_some_and(|f| f(self.plugin, CLAP_WINDOW_API_COCOA.as_ptr(), floating)) }
    }

    fn destroy(&self) {
        // SAFETY: see `supports`; called once per successful `create`.
        unsafe {
            if let Some(f) = self.ext().destroy {
                f(self.plugin);
            }
        }
    }

    fn size(&self) -> Option<(u32, u32)> {
        let (mut w, mut h) = (0, 0);
        // SAFETY: see `supports`.
        let ok = unsafe { self.ext().get_size.is_some_and(|f| f(self.plugin, &mut w, &mut h)) };
        (ok && w > 0 && h > 0).then_some((w, h))
    }

    fn can_resize(&self) -> bool {
        // SAFETY: see `supports`.
        unsafe { self.ext().can_resize.is_some_and(|f| f(self.plugin)) }
    }

    fn hints(&self) -> Option<clap_gui_resize_hints> {
        // SAFETY: see `supports`; `hints` is written by the plug-in.
        unsafe {
            let mut hints: clap_gui_resize_hints = std::mem::zeroed();
            self.ext().get_resize_hints.is_some_and(|f| f(self.plugin, &mut hints)).then_some(hints)
        }
    }

    /// The width and height whose ratio it keeps, if it keeps one.
    fn aspect(&self) -> Option<(u32, u32)> {
        let h = self.hints()?;
        (h.preserve_aspect_ratio && h.aspect_ratio_width > 0 && h.aspect_ratio_height > 0)
            .then_some((h.aspect_ratio_width, h.aspect_ratio_height))
    }
}

impl View for Gui {
    fn adjust(&self, size: (u32, u32)) -> (u32, u32) {
        let (mut w, mut h) = size;
        // SAFETY: see `supports`.
        let ok = unsafe { self.ext().adjust_size.is_some_and(|f| f(self.plugin, &mut w, &mut h)) };
        if ok && w > 0 && h > 0 { (w, h) } else { size }
    }

    fn set_size(&self, (w, h): (u32, u32)) -> bool {
        // SAFETY: see `supports`.
        unsafe { self.ext().set_size.is_some_and(|f| f(self.plugin, w, h)) }
    }
}

impl Gui {
    fn window(view: *mut c_void) -> clap_window {
        clap_window { api: CLAP_WINDOW_API_COCOA.as_ptr(), specific: clap_window_handle { cocoa: view } }
    }

    fn set_parent(&self, view: *mut c_void) -> bool {
        let window = Gui::window(view);
        // SAFETY: see `supports`; the view is our window's, alive until after `destroy`.
        unsafe { self.ext().set_parent.is_some_and(|f| f(self.plugin, &window)) }
    }

    fn set_transient(&self, view: *mut c_void) {
        let window = Gui::window(view);
        // SAFETY: see `supports`; the view is the main window's.
        unsafe {
            if let Some(f) = self.ext().set_transient {
                f(self.plugin, &window);
            }
        }
    }

    fn suggest_title(&self, title: &str) {
        let Ok(title) = CString::new(title) else { return };
        // SAFETY: see `supports`; the title is nul-terminated and lives for the call.
        unsafe {
            if let Some(f) = self.ext().suggest_title {
                f(self.plugin, title.as_ptr());
            }
        }
    }

    fn show(&self) {
        // SAFETY: see `supports`.
        unsafe {
            if let Some(f) = self.ext().show {
                f(self.plugin);
            }
        }
    }

    fn hide(&self) {
        // SAFETY: see `supports`.
        unsafe {
            if let Some(f) = self.ext().hide {
                f(self.plugin);
            }
        }
    }
}

impl ClapHandle {
    fn gui(&self) -> Option<Gui> {
        let inst = &self.instance;
        (!inst.ext.gui.is_null()).then_some(Gui { plugin: inst.plugin, ext: inst.ext.gui })
    }

    /// Whether the plug-in has an editor Moody can show on this platform.
    pub fn has_editor(&self) -> bool {
        window::available_here() && self.gui().is_some_and(|g| g.supports(false) || g.supports(true))
    }

    /// Whether its editor is open and shown.
    pub fn editor_is_open(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| !e.hidden)
    }

    /// Opens the editor in a window titled `title`, with its top-left corner at `place` (else
    /// in the middle of the screen); one already open is brought to the front. Only on the
    /// main thread, which must be the one AppKit runs on.
    pub fn open_editor(&mut self, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<(), PluginError> {
        let name = self.info().name.clone();
        let gui = self.gui().ok_or_else(|| PluginError(format!("“{name}” has no editor")))?;
        if let Some(editor) = &mut self.editor {
            if std::mem::take(&mut editor.hidden) {
                gui.show();
            }
            if let Some(window) = &editor.window {
                window.set_title(title);
                window.set_bar(bar);
                window.show();
            }
            editor.title = title.to_owned();
            return Ok(());
        }
        if !self.instance.host.is_main_thread() || !window::available() {
            return Err(PluginError(format!("the editor of “{name}” opens only on the main thread")));
        }
        let floating = !gui.supports(false);
        if floating && !gui.supports(true) {
            return Err(PluginError(format!("“{name}” has no editor Moody can show here")));
        }
        if !gui.create(floating) {
            return Err(PluginError(format!("“{name}” could not open its editor")));
        }
        let requests = &self.instance.host.requests;
        // What it asked before it had an editor is not for this one.
        *requests.gui.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        requests.editor_open.store(true, Ordering::Release);
        let window = if floating {
            if let Some(view) = window::main_view() {
                gui.set_transient(view);
            }
            gui.suggest_title(title);
            gui.show();
            None
        } else {
            match self.embed(gui, title, place, bar) {
                Ok(window) => Some(window),
                Err(e) => {
                    requests.editor_open.store(false, Ordering::Release);
                    gui.destroy();
                    return Err(e);
                }
            }
        };
        self.editor = Some(Editor { window, hidden: false, title: title.to_owned() });
        Ok(())
    }

    fn embed(&self, gui: Gui, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<EditorWindow, PluginError> {
        // CLAP has Cocoa editors sized in points, so `set_scale` is not for them.
        let size = gui.size().unwrap_or(FALLBACK_SIZE);
        let window = EditorWindow::new(title, size, place, std::rc::Rc::new(gui), self.instance.host.waker())?;
        window.set_bar(bar);
        let resizable = gui.can_resize();
        window.set_resizable(resizable, gui.aspect().filter(|_| resizable));
        if !gui.set_parent(window.parent()) {
            window.close();
            return Err(PluginError(format!("“{}” could not put its editor in a window", self.info().name)));
        }
        gui.show();
        window.show();
        Ok(window)
    }

    /// Closes the editor, if open: the plug-in hides and destroys it before its window
    /// goes.
    pub fn close_editor(&mut self) {
        let Some(editor) = self.editor.take() else { return };
        let Some(gui) = self.gui() else { return };
        self.instance.host.requests.editor_open.store(false, Ordering::Release);
        if let Some(window) = &editor.window {
            window.detach();
        }
        if !editor.hidden {
            gui.hide();
        }
        gui.destroy();
        if let Some(window) = editor.window {
            window.close();
        }
    }

    /// What the bar over its editor shows from now on.
    pub fn set_editor_bar(&mut self, bar: &EditorBar) {
        if let Some(window) = self.editor.as_ref().and_then(|e| e.window.as_ref()) {
            window.set_bar(bar);
        }
    }

    /// Where its editor window is now; none while it has no window of Moody's.
    pub fn editor_place(&self) -> Option<Place> {
        self.editor.as_ref()?.window.as_ref().map(EditorWindow::place)
    }

    /// The title its editor window was opened with.
    pub fn editor_title(&self) -> Option<&str> {
        self.editor.as_ref().map(|e| e.title.as_str())
    }

    /// The window around its editor, for tests to look into.
    #[cfg(target_os = "macos")]
    pub fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        self.editor.as_ref()?.window.as_ref().map(EditorWindow::ns_window)
    }

    /// Meets what the plug-in asked of its editor and what happened in its window.
    pub(crate) fn tick_editor(&mut self, tick: &mut Tick) {
        let asks = std::mem::take(&mut *self.instance.host.requests.gui.lock().unwrap_or_else(|e| e.into_inner()));
        let (Some(gui), Some(editor)) = (self.gui(), &mut self.editor) else { return };
        let close_asked = editor.window.as_ref().is_some_and(EditorWindow::take_close_asked);
        if close_asked || asks.closed.is_some() {
            // A plug-in that closed its own window has hidden it already.
            editor.hidden |= asks.closed.is_some();
            self.close_editor();
            tick.editor_closed = true;
            return;
        }
        if let Some(window) = &editor.window {
            tick.space += window.take_space();
            tick.bypass += window.take_bypass();
            tick.replace = window.take_replace().or(tick.replace.take());
            tick.keys.extend(window.take_keys());
            if asks.hints_changed {
                let resizable = gui.can_resize();
                window.set_resizable(resizable, gui.aspect().filter(|_| resizable));
            }
            if let Some(size) = asks.resize {
                window.resize(size);
                if window.resizable() {
                    gui.set_size(size);
                }
            }
        }
        if asks.hide && !editor.hidden {
            editor.hidden = true;
            gui.hide();
            editor.window.iter().for_each(EditorWindow::hide);
        } else if asks.show && editor.hidden {
            editor.hidden = false;
            gui.show();
            editor.window.iter().for_each(EditorWindow::show);
        }
    }
}
