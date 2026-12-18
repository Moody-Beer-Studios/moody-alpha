//! A hosted plug-in, whatever its format: [`PluginHandle`] is its main-thread half and
//! [`PluginFx`] its audio half. Each format is a backend behind the [`Backend`] and
//! [`AudioHalf`] traits (CLAP in `plugin.rs`, VST3 in `vst3/`), so what holds plug-ins
//! (`Plugins`, the engine, the window) never asks which format one is. AU would be a third.
//! One hosted in a helper process is a backend too (`remote/`), whatever its format.

use std::marker::PhantomData;
use std::path::Path;
use std::time::Instant;

use moody_model::PluginFormat;

use crate::editor::{EditorBar, Place};
use crate::host::Waker;
use crate::plugin::Tick;
use crate::{BlockCosts, EditorLook, EditorTry, ParamInfo, PluginError, PluginInfo};
use moody_dsp::fx::Fx;
use moody_engine::Workgroup;

/// The main-thread calls of a hosted plug-in, as each format makes them.
pub(crate) trait Backend {
    fn info(&self) -> &PluginInfo;
    fn take_fx(&mut self) -> Option<PluginFx>;
    fn params(&self) -> Vec<ParamInfo>;
    fn param_value(&self, id: u32) -> Option<f64>;
    fn param_text(&self, id: u32, value: f64) -> Option<String>;
    fn param_from_text(&self, id: u32, text: &str) -> Option<f64>;
    fn set_param(&mut self, id: u32, value: f64);
    fn save_state(&self) -> Result<Vec<u8>, PluginError>;
    fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError>;
    fn latency(&self) -> usize;
    /// The channels of its main output as it is laid out now.
    fn channels(&self) -> Option<u32>;
    fn set_offline(&mut self) -> bool;
    /// Waited for as a render waits (`HelperConfig::RENDER`), while it is lent to one: one in
    /// a helper.
    fn set_rendering(&self, _rendering: bool) {}
    fn tick(&mut self) -> Tick;
    fn next_timer(&self) -> Option<Instant>;
    fn set_waker(&self, waker: Option<Waker>);
    fn audio_alive(&self) -> bool;
    fn host_misbehaviour(&self) -> u32;
    fn has_editor(&self) -> bool;
    fn editor_is_open(&self) -> bool;
    fn open_editor(&mut self, title: &str, place: Option<Place>, bar: &EditorBar) -> Result<(), PluginError>;
    /// What the bar over its open editor shows from now on.
    fn set_editor_bar(&mut self, bar: &EditorBar);
    fn close_editor(&mut self);
    fn editor_place(&self) -> Option<Place>;
    fn editor_title(&self) -> Option<&str>;
    #[cfg(target_os = "macos")]
    fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>;
    /// Why it no longer runs, when what hosts it is gone: only one in a helper can go
    /// without Moody going with it.
    fn failure(&self) -> Option<String> {
        None
    }
    /// The helper process that hosts it, when one does.
    fn helper_pid(&self) -> Option<u32> {
        None
    }
    /// For a render: what says, after every block, whether its audio half left a gap. None
    /// for one in this process, which cannot.
    fn watch(&self) -> Option<moody_engine::render::Watch> {
        None
    }
    /// Ends the helper process that hosts it at once, when one does.
    fn kill_helper(&self) {}
    /// What a function of `library` writes when called in the helper that hosts it.
    fn said(&self, _library: &Path, _symbol: &str) -> Option<String> {
        None
    }
    /// Whether the helper that hosts it is the active app: the user is in its editor.
    fn helper_active(&self) -> bool {
        false
    }
    /// Why it does not respond, when the helper that hosts it lives but gives nothing.
    fn stalled(&self) -> Option<String> {
        None
    }
    /// Has the audio thread of the helper that hosts it join `group`, or leave the one it
    /// is in.
    fn join_workgroup(&mut self, _group: Option<&Workgroup>, _serial: u32) {}
    /// Whether that thread is in the workgroup it was last given.
    fn in_workgroup(&self) -> bool {
        false
    }
    /// The number of the workgroup that thread says it is in; 0 for none.
    fn workgroup_joined(&self) -> u32 {
        0
    }
    /// What its blocks cost through a helper since this was last asked.
    fn block_costs(&self) -> Option<BlockCosts> {
        None
    }
    /// How long until it would count as not responding, while it has something unanswered.
    fn stall_due(&self) -> Option<std::time::Duration> {
        None
    }
    /// Asks the helper that hosts it for its state, without waiting. Whether it was asked.
    fn fetch_state(&mut self) -> bool {
        false
    }
    /// The state `fetch_state` asked for, once, when it has come.
    fn fetched_state(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// Has the helper that hosts it take its editor off the screen, or put it back.
    fn editors_away(&mut self, _away: bool) {}
    /// What its editor's window is like, when that is a helper's.
    fn editor_look(&self, _picture: bool, _colour: Option<(f64, f64, f64)>) -> Option<EditorLook> {
        None
    }
    /// Does to its editor's window, when that is a helper's, what hands would.
    fn editor_try(&self, _what: EditorTry) -> Option<(f64, f64)> {
        None
    }
}

/// The audio half of a hosted plug-in, as each format makes it.
pub(crate) trait AudioHalf: Fx {
    fn is_active(&self) -> bool;
}

/// The main-thread half of a hosted plug-in. Not `Send`: plug-ins bind these calls to the
/// thread that made them.
pub struct PluginHandle {
    backend: Box<dyn Backend>,
    /// What the bar over its editor shows, for the next one to open too.
    bar: EditorBar,
    _main_thread: PhantomData<*const ()>,
}

impl PluginHandle {
    /// Loads the bundle (once per process) and makes the plug-in with this id: a CLAP id, or
    /// for a `.vst3` bundle the class id in hex. The calling thread becomes its main thread.
    pub fn load(bundle: &Path, id: &str) -> Result<PluginHandle, PluginError> {
        Self::load_as(format_of(bundle), bundle, id)
    }

    fn load_as(format: PluginFormat, bundle: &Path, id: &str) -> Result<PluginHandle, PluginError> {
        crate::load::load_now(format, bundle, id)
    }

    pub(crate) fn from_backend(backend: Box<dyn Backend>) -> PluginHandle {
        PluginHandle { backend, bar: EditorBar::default(), _main_thread: PhantomData }
    }

    /// Makes the plug-in a scan found, wholly on this thread, which waits for it: see
    /// `PluginLoad` for a load that does not.
    pub fn open(info: &PluginInfo) -> Result<PluginHandle, PluginError> {
        Self::load_as(info.format, &info.bundle, &info.id)
    }

    /// What the scan knew, with what loading it told: its ports, and whether it is an effect.
    pub fn info(&self) -> &PluginInfo {
        self.backend.info()
    }

    /// The audio half, once. Call its `prepare` before its first `process`.
    pub fn take_fx(&mut self) -> Option<PluginFx> {
        self.backend.take_fx()
    }

    pub fn params(&self) -> Vec<ParamInfo> {
        self.backend.params()
    }

    /// The value the plug-in holds now, in its `ParamInfo`'s range.
    pub fn param_value(&self, id: u32) -> Option<f64> {
        self.backend.param_value(id)
    }

    /// The plug-in's text for a value, such as "-6.0 dB".
    pub fn param_text(&self, id: u32, value: f64) -> Option<String> {
        self.backend.param_text(id, value)
    }

    /// The value the plug-in reads from typed text.
    pub fn param_from_text(&self, id: u32, text: &str) -> Option<f64> {
        self.backend.param_from_text(id, text)
    }

    /// Sets a parameter: it is heard from the next block (or taken in while idle).
    pub fn set_param(&mut self, id: u32, value: f64) {
        self.backend.set_param(id, value)
    }

    /// The plug-in's state as bytes, to keep in the project.
    pub fn save_state(&self) -> Result<Vec<u8>, PluginError> {
        self.backend.save_state()
    }

    /// Restores state saved by `save_state`.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError> {
        self.backend.load_state(bytes)
    }

    /// Frames of delay, as read at the last activation.
    pub fn latency(&self) -> usize {
        self.backend.latency()
    }

    /// The channels of its main output as it is laid out now: 1 on a mono track when it
    /// offers mono (E-8).
    pub fn channels(&self) -> Option<u32> {
        self.backend.channels()
    }

    /// Tells the plug-in it renders offline, not in real time (CLAP's `clap.render`, VST3's
    /// `kOffline`): it may take its time and use its best quality. For a render's own
    /// instance, before its audio half is prepared. Whether the plug-in took it (a VST3 one
    /// is not asked, only told).
    pub fn set_offline(&mut self) -> bool {
        self.backend.set_offline()
    }

    /// While it is lent to a render, it is waited for as long as a render waits for its own
    /// (a helper's), instead of as long as the device allows.
    pub fn set_rendering(&self, rendering: bool) {
        self.backend.set_rendering(rendering);
    }

    /// Handles what the plug-in asked for since the last call. Call it every frame.
    pub fn tick(&mut self) -> Tick {
        self.backend.tick()
    }

    /// When the plug-in's soonest timer is due, if it has any.
    pub fn next_timer(&self) -> Option<Instant> {
        self.backend.next_timer()
    }

    /// What wakes the window when the plug-in or its editor asks for something.
    pub fn set_waker(&self, waker: Option<Waker>) {
        self.backend.set_waker(waker)
    }

    /// Whether its audio half is out there: taken and not dropped yet. Once it is gone the
    /// handle is all that is left of the plug-in and can be dropped without a care.
    pub fn audio_alive(&self) -> bool {
        self.backend.audio_alive()
    }

    /// Messages the plug-in logged saying Moody misbehaved.
    pub fn host_misbehaviour(&self) -> u32 {
        self.backend.host_misbehaviour()
    }

    /// Whether the plug-in has an editor Moody can show on this platform, as far as is known
    /// without making one: a VST3 plug-in tells only when asked for its view.
    pub fn has_editor(&self) -> bool {
        self.backend.has_editor()
    }

    /// Whether its editor is open and shown.
    pub fn editor_is_open(&self) -> bool {
        self.backend.editor_is_open()
    }

    /// Opens the editor in a window titled `title`, with its top-left corner at `place` (else
    /// in the middle of the screen); one already open is brought to the front. Only on the
    /// main thread, which must be the one AppKit runs on.
    pub fn open_editor(&mut self, title: &str, place: Option<Place>) -> Result<(), PluginError> {
        self.backend.open_editor(title, place, &self.bar)
    }

    /// What the host bar over its editor shows: the track, whether it works and Moody's
    /// colours. Kept for an editor yet to open; one open is told only of a change.
    pub fn set_editor_bar(&mut self, bar: &EditorBar) {
        if *bar != self.bar {
            self.bar = bar.clone();
            self.backend.set_editor_bar(bar);
        }
    }

    pub fn editor_bar(&self) -> &EditorBar {
        &self.bar
    }

    /// Closes the editor, if open, before its window goes.
    pub fn close_editor(&mut self) {
        self.backend.close_editor()
    }

    /// Where its editor window is now; none while it has no window of Moody's.
    pub fn editor_place(&self) -> Option<Place> {
        self.backend.editor_place()
    }

    /// The title its editor window was opened with.
    pub fn editor_title(&self) -> Option<&str> {
        self.backend.editor_title()
    }

    /// The window around its editor, for tests to look into. None for a plug-in in a helper
    /// process, whose window is that process's: `editor_look` is for that one.
    #[cfg(target_os = "macos")]
    pub fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        self.backend.editor_window()
    }

    /// Whether the helper process that hosts it is the active app, which it is while the
    /// user is in its editor: Moody's editors are then in front as much as when Moody is.
    pub fn helper_active(&self) -> bool {
        self.backend.helper_active()
    }

    /// Has the audio thread of the helper that hosts the plug-in join `group` (the workgroup
    /// of the audio device that plays), leaving the one it is in, or leave it for none.
    /// `serial` tells this hand-over from the others, and is never 0. Nothing for a plug-in
    /// in this process, whose audio thread is the device's own.
    pub fn join_workgroup(&mut self, group: Option<&Workgroup>, serial: u32) {
        self.backend.join_workgroup(group, serial)
    }

    /// Whether the helper's audio thread is in the workgroup it was last given: it joins
    /// between blocks, a moment after it was told.
    pub fn in_workgroup(&self) -> bool {
        self.backend.in_workgroup()
    }

    /// The `serial` of the workgroup the helper's audio thread says it is in now; 0 while it
    /// is in none.
    pub fn workgroup_joined(&self) -> u32 {
        self.backend.workgroup_joined()
    }

    /// What the blocks of a plug-in in a helper cost since this was last asked; none for one
    /// in this process.
    pub fn block_costs(&self) -> Option<BlockCosts> {
        self.backend.block_costs()
    }

    /// Why the plug-in does not respond, while the helper process that hosts it lives but
    /// gives nothing: its audio thread has not played the block it was asked for, or its
    /// main thread's run loop has not turned, for as long as `HelperConfig::stall`. It may be
    /// busy; it is not killed, and this is none again once it answers. None for one hosted
    /// in this process, which could not be asked.
    pub fn stalled(&self) -> Option<String> {
        self.backend.stalled()
    }

    /// How long until `stalled` would say so, while the helper has left something unanswered:
    /// for a window that sleeps to come round then.
    pub fn stall_due(&self) -> Option<std::time::Duration> {
        self.backend.stall_due()
    }

    /// Asks the helper that hosts the plug-in for its state without waiting for it, as
    /// `save_state` does: `fetched_state` gives it when it has come. Whether it was asked: not
    /// while an earlier ask is unanswered, and never of a plug-in in this process, whose
    /// state is at hand.
    pub fn fetch_state(&mut self) -> bool {
        self.backend.fetch_state()
    }

    /// The state `fetch_state` asked for, once, when the helper has answered.
    pub fn fetched_state(&mut self) -> Option<Vec<u8>> {
        self.backend.fetched_state()
    }

    /// Has the helper that hosts it keep its editor's window off the screen (when neither
    /// Moody nor a helper is the active app: being another app's, it would not come back
    /// with Moody's windows), or put it back. Nothing for one hosted in this process, whose
    /// window comes and goes with Moody's.
    pub fn editors_away(&mut self, away: bool) {
        self.backend.editors_away(away)
    }

    /// What the editor's window of a plug-in in a helper is like and holds, for tests and
    /// for looking at it: with its picture as a PNG when `picture`, and with `colour` (sRGB)
    /// as the picture's colour space has it, to compare its pixels with. None while it has no
    /// window, and for one hosted in this process (see `editor_window`).
    pub fn editor_look(&self, picture: bool, colour: Option<(f64, f64, f64)>) -> Option<EditorLook> {
        self.backend.editor_look(picture, colour)
    }

    /// For tests: does to the editor's window of a plug-in in a helper what a user's hands
    /// would. What `EditorTry::WouldResize` asks is the answer.
    #[doc(hidden)]
    pub fn editor_try(&self, what: EditorTry) -> Option<(f64, f64)> {
        self.backend.editor_try(what)
    }

    /// Why the plug-in no longer runs, when the helper process that hosted it is gone (it
    /// crashed, was killed, or stopped answering while being set up). Its audio half plays
    /// silence from then on. None for one that runs, and always for one hosted in process.
    pub fn failure(&self) -> Option<String> {
        self.backend.failure()
    }

    /// The helper process that hosts it; none for one hosted in this process.
    pub fn helper_pid(&self) -> Option<u32> {
        self.backend.helper_pid()
    }

    /// For a render's instance: what tells the render, after every block, that the plug-in
    /// gave none back (its helper was late or gone), so that the file fails instead of
    /// having a gap. None for one in this process.
    pub fn watch(&self) -> Option<moody_engine::render::Watch> {
        self.backend.watch()
    }

    /// Ends the helper process that hosts it at once, without asking it to quit: for a
    /// render that is cancelled while it waits for one that hangs.
    pub fn kill_helper(&self) {
        self.backend.kill_helper()
    }

    /// For tests of the helper: what a function of `library` (`fn(buf, len) -> len`) writes
    /// when it is called in the helper that hosts the plug-in, which is where the test
    /// plug-ins count what their host did wrong. None for one hosted in this process.
    #[doc(hidden)]
    pub fn said_in_helper(&self, library: &Path, symbol: &str) -> Option<String> {
        self.backend.said(library, symbol)
    }
}

impl Drop for PluginHandle {
    /// The editor goes first: its window must never outlive the plug-in.
    fn drop(&mut self) {
        self.backend.close_editor();
    }
}

impl std::fmt::Debug for PluginHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let info = self.backend.info();
        f.debug_struct("PluginHandle").field("format", &info.format).field("id", &info.id).field("bundle", &info.bundle).finish()
    }
}

/// The audio-thread half of a hosted plug-in.
///
/// `prepare` activates the plug-in, which both formats ask for on the main thread: call it
/// from the thread that made the handle. Drop it off the audio thread too, as dropping the
/// last half destroys the plug-in.
pub struct PluginFx(Box<dyn AudioHalf>);

impl PluginFx {
    pub(crate) fn new(half: impl AudioHalf + 'static) -> PluginFx {
        PluginFx(Box::new(half))
    }

    /// Whether the last `prepare` activated the plug-in. When it did not, `process` passes the
    /// audio through untouched.
    pub fn is_active(&self) -> bool {
        self.0.is_active()
    }

    /// As the engine takes an fx, without a second box around it.
    pub fn boxed(self) -> Box<dyn Fx> {
        self.0
    }
}

impl Fx for PluginFx {
    fn prepare(&mut self, rate: f64, max_block: usize) {
        self.0.prepare(rate, max_block)
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.0.process(l, r)
    }

    fn latency(&self) -> usize {
        self.0.latency()
    }

    fn tail(&self) -> f64 {
        self.0.tail()
    }

    fn reset(&mut self) {
        self.0.reset()
    }

    fn set_param(&mut self, id: u32, value: f64) {
        self.0.set_param(id, value)
    }

    fn idle(&mut self) {
        self.0.idle()
    }

    fn set_channels(&mut self, channels: usize) -> bool {
        self.0.set_channels(channels)
    }

    fn process_mono(&mut self, x: &mut [f32], spare: &mut [f32]) {
        self.0.process_mono(x, spare)
    }

    fn takes_notes(&self) -> bool {
        self.0.takes_notes()
    }

    fn notes(&mut self, events: &[moody_dsp::midi::MidiEvent], from: u32) {
        self.0.notes(events, from)
    }

    fn transport(&mut self, transport: &moody_dsp::midi::Transport) {
        self.0.transport(transport)
    }
}

impl std::fmt::Debug for PluginFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginFx").field("active", &self.is_active()).finish()
    }
}

/// Fills a plug-in's main input port from a stereo pair, or from one channel when `r` is
/// none: a mono port gets the pair halved and summed, a stereo one the channel on both
/// sides; channels past two get silence.
pub(crate) fn to_port(port: &mut [Vec<f32>], l: &[f32], r: Option<&[f32]>) {
    let frames = l.len();
    match (port, r) {
        ([mono], Some(r)) => {
            for ((m, a), b) in mono.iter_mut().zip(l).zip(r) {
                *m = 0.5 * (a + b);
            }
        }
        ([mono], None) => mono[..frames].copy_from_slice(l),
        ([a, b, rest @ ..], r) => {
            a[..frames].copy_from_slice(l);
            b[..frames].copy_from_slice(r.unwrap_or(l));
            rest.iter_mut().for_each(|c| c[..frames].fill(0.0));
        }
        ([], _) => {}
    }
}

/// Takes what a plug-in's main output port gave into a stereo pair, or into one channel
/// when `r` is none: a mono port on both sides, a stereo one halved and summed. No port
/// (or a failed call) gives silence.
pub(crate) fn from_port(port: &[Vec<f32>], l: &mut [f32], r: Option<&mut [f32]>) {
    let frames = l.len();
    match (port, r) {
        ([mono], r) => {
            l.copy_from_slice(&mono[..frames]);
            if let Some(r) = r {
                r.copy_from_slice(&mono[..frames]);
            }
        }
        ([a, b, ..], Some(r)) => {
            l.copy_from_slice(&a[..frames]);
            r.copy_from_slice(&b[..frames]);
        }
        ([a, b, ..], None) => {
            for ((x, a), b) in l.iter_mut().zip(a).zip(b) {
                *x = 0.5 * (a + b);
            }
        }
        ([], r) => {
            l.fill(0.0);
            if let Some(r) = r {
                r.fill(0.0);
            }
        }
    }
}

/// Which format a bundle is, by its extension: `.vst3`, else CLAP.
pub fn format_of(bundle: &Path) -> PluginFormat {
    match bundle.extension() {
        Some(e) if e.eq_ignore_ascii_case("vst3") => PluginFormat::Vst3,
        _ => PluginFormat::Clap,
    }
}

/// Lists every plug-in in a bundle: what the scan helper runs. Opening a bundle can crash or
/// hang, so the app calls this only through `moody-scan`. CLAP plug-ins are made to learn
/// their ports; VST3 ones are listed from their factory alone, without making any.
pub fn describe_bundle(path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    match format_of(path) {
        PluginFormat::Clap => crate::plugin::describe_clap_bundle(path),
        PluginFormat::Vst3 => crate::vst3::describe_vst3_bundle(path),
    }
}
