//! A pinch on a Linux touchpad. winit 0.30 hands one on as `PinchGesture` on macOS and iOS
//! only, so on Linux the window asks the system for it beside winit: Wayland's
//! pointer-gestures protocol on winit's own connection (a gesture goes to the client that
//! owns the surface), or XInput 2.4 on a second X connection. Each is read on a thread of its
//! own and becomes egui's `Event::Zoom` at the next frame, as a pinch on a Mac does, so the
//! timeline, the Editor and a board's graph take it with no change.

use eframe::egui;
use std::sync::{Arc, Mutex};

/// The pinches read since the last frame, and the thread reading them.
#[derive(Default)]
pub struct Pinch {
    zoom: Zoom,
    #[cfg(target_os = "linux")]
    reader: Option<linux::Reader>,
}

/// The factor the fingers zoomed by since the last frame, when they moved; shared with the
/// thread that reads them.
#[derive(Clone, Default)]
struct Zoom {
    factor: Arc<Mutex<Option<f32>>>,
    #[cfg(any(target_os = "linux", test))]
    repaint: Option<egui::Context>,
}

impl Zoom {
    /// The fingers' spread went from `from` to `to` (as the system says it, relative to where
    /// they started).
    #[cfg(any(target_os = "linux", test))]
    fn spread(&self, from: f64, to: f64) {
        if from <= 0.0 || to <= 0.0 || from == to {
            return;
        }
        let step = (to / from) as f32;
        let mut factor = self.factor.lock().unwrap_or_else(|e| e.into_inner());
        *factor = Some(factor.unwrap_or(1.0) * step);
        drop(factor);
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
    }

    fn take(&self) -> Option<f32> {
        self.factor.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Pinch {
    /// Starts reading pinches over the main window, where the system has them for us.
    pub fn listen(cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(target_os = "linux")]
        {
            let zoom = Zoom { factor: Arc::default(), repaint: Some(cc.egui_ctx.clone()) };
            let reader = match linux::Reader::start(cc, zoom.clone()) {
                Ok(reader) => reader,
                Err(why) => {
                    log::info!("no pinch: {why}");
                    None
                }
            };
            Self { zoom, reader }
        }
        // Elsewhere winit hands a pinch on itself, or there is none.
        #[cfg(not(target_os = "linux"))]
        {
            let _ = cc;
            Self::default()
        }
    }

    /// Hands the frame what the fingers did since the last one.
    pub fn add_to(&self, raw: &mut egui::RawInput) {
        if let Some(factor) = self.zoom.take() {
            raw.events.push(egui::Event::Zoom(factor));
        }
    }

    /// Stops reading, while the window and its connection still exist.
    pub fn stop(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(reader) = self.reader.take() {
            reader.stop();
        }
    }
}

impl Drop for Pinch {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::Zoom;
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;

    /// The thread that reads the pinches, and how to stop it.
    pub struct Reader {
        stop: Arc<AtomicBool>,
        /// Joined on Wayland, where the thread uses winit's connection and has to be done
        /// with it before winit closes it; an X connection is the thread's own.
        thread: Option<JoinHandle<()>>,
    }

    impl Reader {
        pub fn start(cc: &eframe::CreationContext<'_>, zoom: Zoom) -> Result<Option<Self>, String> {
            let display = cc.display_handle().map_err(|e| e.to_string())?.as_raw();
            let window = cc.window_handle().map_err(|e| e.to_string())?.as_raw();
            let stop = Arc::new(AtomicBool::new(false));
            match (display, window) {
                (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) => {
                    let thread = wayland::start(display.display, window.surface, zoom, stop.clone())?;
                    Ok(Some(Self { stop, thread: Some(thread) }))
                }
                (_, RawWindowHandle::Xlib(window)) => {
                    x11::start(window.window as u32, zoom)?;
                    Ok(Some(Self { stop, thread: None }))
                }
                (_, RawWindowHandle::Xcb(window)) => {
                    x11::start(window.window.get(), zoom)?;
                    Ok(Some(Self { stop, thread: None }))
                }
                _ => Ok(None),
            }
        }

        pub fn stop(self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread {
                let _ = thread.join();
            }
        }
    }

    mod wayland {
        use super::super::Zoom;
        use std::ffi::c_void;
        use std::os::fd::AsRawFd;
        use std::ptr::NonNull;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread::JoinHandle;
        use wayland_client::backend::{Backend, ObjectId};
        use wayland_client::globals::{GlobalListContents, registry_queue_init};
        use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat, wl_surface};
        use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
        use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::{
            self as pinch, ZwpPointerGesturePinchV1,
        };
        use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1;

        struct State {
            zoom: Zoom,
            /// The main window's surface: a pinch over a window of its own (a panel that left
            /// the main one) is not the main window's.
            surface: u32,
            gestures: ZwpPointerGesturesV1,
            seat_pointer: Option<(wl_pointer::WlPointer, ZwpPointerGesturePinchV1)>,
            /// The spread so far of a pinch over the main window.
            spread: Option<f64>,
        }

        pub fn start(
            display: NonNull<c_void>,
            surface: NonNull<c_void>,
            zoom: Zoom,
            stop: Arc<AtomicBool>,
        ) -> Result<JoinHandle<()>, String> {
            // SAFETY: winit's display lives while the window does; the thread is joined
            // (`Pinch::stop`, from `on_exit`) before the window closes. A guest backend never
            // closes the display itself.
            let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
            let conn = Connection::from_backend(backend);
            // SAFETY: the surface is the main window's, alive as long as the display is.
            let surface = unsafe { ObjectId::from_ptr(wl_surface::WlSurface::interface(), surface.as_ptr().cast()) }
                .map_err(|e| e.to_string())?
                .protocol_id();
            let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
            let qh = queue.handle();
            let gestures: ZwpPointerGesturesV1 =
                globals.bind(&qh, 1..=3, ()).map_err(|e| format!("the compositor has no pointer gestures: {e}"))?;
            let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=5, ()).map_err(|e| e.to_string())?;
            let mut state = State { zoom, surface, gestures, seat_pointer: None, spread: None };
            std::thread::Builder::new()
                .name("pinch".into())
                .spawn(move || {
                    read(&conn, &mut queue, &mut state, &stop);
                    if let Some((pointer, pinch)) = state.seat_pointer.take() {
                        pinch.destroy();
                        if pointer.version() >= 3 {
                            pointer.release();
                        }
                    }
                    if seat.version() >= 5 {
                        seat.release();
                    }
                    let _ = conn.flush();
                })
                .map_err(|e| e.to_string())
        }

        /// Reads until told to stop, looking at the flag ten times a second.
        fn read(conn: &Connection, queue: &mut wayland_client::EventQueue<State>, state: &mut State, stop: &AtomicBool) {
            while !stop.load(Ordering::Relaxed) {
                if queue.dispatch_pending(state).is_err() || conn.flush().is_err() {
                    return;
                }
                let Some(guard) = queue.prepare_read() else { continue };
                let mut fd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
                // SAFETY: one valid pollfd.
                let ready = unsafe { libc::poll(&mut fd, 1, 100) };
                if ready > 0 {
                    // Winit's thread may read them first: either way they land in our queue.
                    if let Err(wayland_client::backend::WaylandError::Io(e)) = guard.read()
                        && e.kind() != std::io::ErrorKind::WouldBlock
                    {
                        return;
                    }
                }
            }
        }

        impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
            fn event(
                _: &mut Self,
                _: &wl_registry::WlRegistry,
                _: wl_registry::Event,
                _: &GlobalListContents,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        impl Dispatch<wl_seat::WlSeat, ()> for State {
            fn event(
                state: &mut Self,
                seat: &wl_seat::WlSeat,
                event: wl_seat::Event,
                _: &(),
                _: &Connection,
                qh: &QueueHandle<Self>,
            ) {
                if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event
                    && caps.contains(wl_seat::Capability::Pointer)
                    && state.seat_pointer.is_none()
                {
                    let pointer = seat.get_pointer(qh, ());
                    let pinch = state.gestures.get_pinch_gesture(&pointer, qh, ());
                    state.seat_pointer = Some((pointer, pinch));
                }
            }
        }

        impl Dispatch<wl_pointer::WlPointer, ()> for State {
            fn event(
                _: &mut Self,
                _: &wl_pointer::WlPointer,
                _: wl_pointer::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        impl Dispatch<ZwpPointerGesturesV1, ()> for State {
            fn event(
                _: &mut Self,
                _: &ZwpPointerGesturesV1,
                _: <ZwpPointerGesturesV1 as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        impl Dispatch<ZwpPointerGesturePinchV1, ()> for State {
            fn event(
                state: &mut Self,
                _: &ZwpPointerGesturePinchV1,
                event: pinch::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    pinch::Event::Begin { surface, .. } => {
                        state.spread = (surface.id().protocol_id() == state.surface).then_some(1.0);
                    }
                    pinch::Event::Update { scale, .. } => {
                        if let Some(from) = state.spread.replace(scale) {
                            state.zoom.spread(from, scale);
                        } else {
                            state.spread = None;
                        }
                    }
                    pinch::Event::End { .. } => state.spread = None,
                    _ => {}
                }
            }
        }
    }

    mod x11 {
        use super::super::Zoom;
        use x11rb::connection::Connection;
        use x11rb::protocol::Event;
        use x11rb::protocol::xinput::{self, EventMask, XIEventMask};

        /// All master devices, XInput's `XIAllMasterDevices`.
        const ALL_MASTERS: u16 = 1;

        /// Asks a connection of our own for the window's pinches (XInput 2.4, Xorg 21.1 or
        /// Xwayland 22.1 with libinput) and reads them on a thread. Several clients may each
        /// select events on one window; winit selects no gestures.
        pub fn start(window: u32, zoom: Zoom) -> Result<(), String> {
            let (conn, _) = x11rb::connect(None).map_err(|e| e.to_string())?;
            let version = xinput::xi_query_version(&conn, 2, 4)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| format!("no XInput 2: {e}"))?;
            if (version.major_version, version.minor_version) < (2, 4) {
                return Err(format!("XInput {}.{} has no gestures", version.major_version, version.minor_version));
            }
            let pinches =
                [xinput::GESTURE_PINCH_BEGIN_EVENT, xinput::GESTURE_PINCH_UPDATE_EVENT, xinput::GESTURE_PINCH_END_EVENT]
                    .iter()
                    .fold(0u32, |mask, event| mask | 1 << event);
            let masks = [EventMask { deviceid: ALL_MASTERS, mask: vec![XIEventMask::from(pinches)] }];
            xinput::xi_select_events(&conn, window, &masks).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())?;
            std::thread::Builder::new()
                .name("pinch".into())
                .spawn(move || {
                    let fixed = |v: i32| f64::from(v) / 65536.0;
                    let mut spread = None;
                    while let Ok(event) = conn.wait_for_event() {
                        match event {
                            Event::XinputGesturePinchBegin(e) => spread = Some(fixed(e.scale)),
                            Event::XinputGesturePinchUpdate(e) => {
                                let to = fixed(e.scale);
                                if let Some(from) = spread.replace(to) {
                                    zoom.spread(from, to);
                                }
                            }
                            Event::XinputGesturePinchEnd(_) => spread = None,
                            _ => {}
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spreads_of_a_frame_make_one_zoom() {
        let pinch = Pinch::default();
        pinch.zoom.spread(1.0, 1.1);
        pinch.zoom.spread(1.1, 1.21);
        let mut raw = egui::RawInput::default();
        pinch.add_to(&mut raw);
        let [egui::Event::Zoom(factor)] = raw.events[..] else { panic!("one zoom: {:?}", raw.events) };
        assert!((factor - 1.21).abs() < 1e-5, "{factor}");
        let mut raw = egui::RawInput::default();
        pinch.add_to(&mut raw);
        assert!(raw.events.is_empty(), "a frame with no pinch has no zoom");
    }

    #[test]
    fn fingers_that_close_zoom_out() {
        let pinch = Pinch::default();
        pinch.zoom.spread(1.0, 0.5);
        let mut raw = egui::RawInput::default();
        pinch.add_to(&mut raw);
        assert!(matches!(raw.events[..], [egui::Event::Zoom(f)] if (f - 0.5).abs() < 1e-6));
    }
}
