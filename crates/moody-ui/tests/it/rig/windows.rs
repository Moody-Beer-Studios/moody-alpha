//! Windows of their own in the rig: what the app shows in a second window of the system
//! (a panel that left the main one) is run here as the real window would run it, with a
//! pointer and keys of its own.
//!
//! - `rig.own_windows()` makes the rig give windows, as the system does, and
//!   `Rig::windows_from_the_start()` every rig of the test from its first frame. Without
//!   them a second window is drawn inside the main one, as on a system that gives none.
//! - `rig.enter("Mixer")` names the window the pointer and the keys are in from here on:
//!   `press`, `drag`, `key`, `texts`, `look` and the rest then work in it, in its own
//!   coordinates. `rig.leave()` goes back to the main window.
//! - `rig.windows()` lists the windows shown in the last frame, by their titles.

use super::{PIXELS_PER_POINT, Rig};
use eframe::egui::{self, Event, Modifiers, Pos2, Rect, Vec2, vec2};
use std::cell::RefCell;

/// A window of the system's, as the rig keeps it.
#[derive(Default)]
struct Window {
    title: String,
    pos: Pos2,
    size: Vec2,
    /// What the next frame of it is given.
    events: Vec<Event>,
    modifiers: Modifiers,
    focused: bool,
    close: bool,
    /// Whether the last frame showed it, and what it drew.
    shown: bool,
    output: egui::FullOutput,
}

#[derive(Default)]
struct Windows {
    time: f64,
    list: Vec<Window>,
}

thread_local! {
    // Each test runs on a thread of its own, and so does its rig.
    static WINDOWS: RefCell<Windows> = RefCell::default();
    static FROM_THE_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Draws what the window titled `title` drew last.
pub(super) fn render(
    ctx: &egui::Context,
    renderer: &mut egui_kittest::LazyRenderer,
    title: Option<&str>,
) -> Result<image::RgbaImage, String> {
    use egui_kittest::TestRenderer;
    WINDOWS.with_borrow(|windows| {
        let window = windows.list.iter().find(|w| Some(w.title.as_str()) == title).ok_or("the window is not shown")?;
        renderer.render(ctx, &window.output)
    })
}

impl Rig {
    /// Every rig this test makes from here on gives windows from its first frame, as the
    /// system does: for a project that is opened with a panel in a window.
    pub fn windows_from_the_start() {
        FROM_THE_START.set(true);
    }

    pub(super) fn starts_with_windows() -> bool {
        FROM_THE_START.get()
    }

    /// From here on a second window is a window, not a frame inside the main one.
    pub fn own_windows(&mut self) {
        WINDOWS.with_borrow_mut(|windows| *windows = Windows::default());
        self.ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(|ctx, viewport| {
            let egui::ImmediateViewport { ids, builder, mut viewport_ui_cb } = viewport;
            let title = builder.title.clone().unwrap_or_default();
            let input = WINDOWS.with_borrow_mut(|windows| {
                let time = windows.time;
                let at = windows.list.iter().position(|w| w.title == title).unwrap_or_else(|| {
                    // A new window is where and as big as it asks to be, and has the keys.
                    let (pos, size) =
                        (builder.position.unwrap_or(Pos2::new(60.0, 60.0)), builder.inner_size.unwrap_or(vec2(800.0, 600.0)));
                    windows.list.iter_mut().for_each(|w| w.focused = false);
                    windows.list.push(Window { title: title.clone(), pos, size, focused: true, ..Window::default() });
                    windows.list.len() - 1
                });
                let window = &mut windows.list[at];
                window.shown = true;
                let mut events = std::mem::take(&mut window.events);
                events.insert(0, Event::ModifiersChanged(window.modifiers));
                let mut input = egui::RawInput {
                    viewport_id: ids.this,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window.size)),
                    time: Some(time),
                    events,
                    focused: window.focused,
                    ..Default::default()
                };
                let info = input.viewports.entry(ids.this).or_default();
                info.parent = Some(ids.parent);
                info.title = Some(title.clone());
                info.native_pixels_per_point = Some(PIXELS_PER_POINT);
                info.inner_rect = Some(Rect::from_min_size(window.pos, window.size));
                info.outer_rect = info.inner_rect;
                info.focused = Some(window.focused);
                if std::mem::take(&mut window.close) {
                    info.events.push(egui::ViewportEvent::Close);
                }
                input
            });
            let output = ctx.run_ui(input, |ui| viewport_ui_cb(ui));
            WINDOWS.with_borrow_mut(|windows| {
                if let Some(window) = windows.list.iter_mut().find(|w| w.title == title) {
                    window.output = output;
                }
            });
        });
    }

    /// The pointer and the keys are in the window titled `title` from here on.
    pub fn enter(&mut self, title: &str) {
        assert!(self.windows().iter().any(|w| w == title), "no window \"{title}\" is shown: {:?}", self.windows());
        self.leave();
        // The pointer leaves the main window, which loses the keys.
        self.frame(vec![Event::PointerGone], Modifiers::NONE);
        WINDOWS.with_borrow_mut(|windows| windows.list.iter_mut().for_each(|w| w.focused = w.title == title));
        self.window = Some(title.to_string());
        self.frame(vec![], Modifiers::NONE);
    }

    /// Back to the main window.
    pub fn leave(&mut self) {
        if self.window.is_some() {
            self.frame(vec![Event::PointerGone], Modifiers::NONE);
            WINDOWS.with_borrow_mut(|windows| windows.list.iter_mut().for_each(|w| w.focused = false));
            self.window = None;
            self.frame(vec![], Modifiers::NONE);
        }
    }

    /// The titles of the windows the last frame showed, the main one aside.
    pub fn windows(&self) -> Vec<String> {
        WINDOWS.with_borrow(|windows| windows.list.iter().filter(|w| w.shown).map(|w| w.title.clone()).collect())
    }

    /// How big the window the rig is in is.
    pub fn window_size(&self) -> Vec2 {
        let title = self.window.as_deref();
        let size = WINDOWS.with_borrow(|windows| windows.list.iter().find(|w| Some(w.title.as_str()) == title).map(|w| w.size));
        size.unwrap_or(self.size)
    }

    /// The user moves the window titled `title` and gives it another size.
    pub fn place_window(&mut self, title: &str, pos: Pos2, size: Vec2) {
        WINDOWS.with_borrow_mut(|windows| {
            let window = windows.list.iter_mut().find(|w| w.title == title).expect("the window is shown");
            (window.pos, window.size) = (pos, size);
        });
        self.frame(vec![], Modifiers::NONE);
    }

    /// The close button of the window titled `title`; the rig is in the main window after.
    pub fn close_second_window(&mut self, title: &str) {
        self.leave();
        WINDOWS.with_borrow_mut(|windows| {
            windows.list.iter_mut().filter(|w| w.title == title).for_each(|w| w.close = true);
        });
        self.frame(vec![], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }

    /// Before a frame: the time, and what the frame gives the window the rig is in.
    pub(super) fn windows_before(&self, events: &mut Vec<Event>, modifiers: Modifiers) {
        WINDOWS.with_borrow_mut(|windows| {
            windows.time = self.time;
            for window in &mut windows.list {
                window.shown = false;
                window.modifiers = modifiers;
                if self.window.as_deref() == Some(window.title.as_str()) {
                    window.events.append(events);
                }
            }
        });
    }

    /// After a frame: the textures the windows' frames handed over, and the windows that
    /// were not shown are gone.
    pub(super) fn windows_after(&mut self) {
        use egui_kittest::TestRenderer;
        WINDOWS.with_borrow_mut(|windows| {
            windows.list.retain(|w| w.shown);
            for window in &mut windows.list {
                self.renderer.handle_delta(&mut window.output.textures_delta);
            }
        });
    }

    /// What the window the rig is in drew last: the main one's frame, or a second window's.
    pub(super) fn drawn<T>(&self, read: impl FnOnce(&egui::FullOutput) -> T) -> T {
        match &self.window {
            None => read(&self.output),
            Some(title) => WINDOWS.with_borrow(|windows| {
                let window = windows.list.iter().find(|w| &w.title == title);
                read(&window.unwrap_or_else(|| panic!("the window \"{title}\" is not shown")).output)
            }),
        }
    }
}
