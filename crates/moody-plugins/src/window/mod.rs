//! The window around a plug-in's editor, which only the platform can make. On macOS it is
//! an AppKit panel; elsewhere editors are not available yet (and `clap.posix-fd-support`,
//! which Linux editors need beside timers, is not hosted).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(crate) use mac::*;

#[cfg(not(target_os = "macos"))]
mod none;
#[cfg(not(target_os = "macos"))]
pub(crate) use none::*;

/// Whether this process is the active app, as AppKit has it; none off the thread AppKit runs
/// on and where there is no AppKit. What the window tells `Plugins::set_app_active`.
pub fn app_is_active() -> Option<bool> {
    app_active()
}

/// ⌘` and ⇧⌘` as a helper hands them to Moody (as the keymap writes them): on to the next
/// of Moody's windows and editors, or back to the one before.
pub(crate) const CYCLE: &str = "cmd+`";
pub(crate) const CYCLE_BACK: &str = "cmd+shift+`";

/// Keeps editor windows off the screen: they are made and hold the plug-in's view, but are
/// never shown. For tests, which must not flash windows at whoever sits at the machine.
pub fn keep_editors_off_screen(off: bool) {
    OFF_SCREEN.store(off, std::sync::atomic::Ordering::Relaxed);
}

static OFF_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn off_screen() -> bool {
    OFF_SCREEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// This process is a helper that hosts a plug-in for a Moody elsewhere (`remote/`): its
/// editor windows live in an app that is hardly ever the active one, so they do not hide
/// with it, come to the front regardless of it, go and come back when Moody says so
/// (`set_away`), and hand Moody the key equivalents the plug-in does not use, as there is no
/// menu bar here for them to reach.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn be_a_helper() {
    HELPER.store(true, std::sync::atomic::Ordering::Relaxed);
}

static HELPER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn in_helper() -> bool {
    HELPER.load(std::sync::atomic::Ordering::Relaxed)
}

/// In a helper: neither Moody nor any of its helpers is the active app, so editor windows
/// stay off the screen until one is again, and then come back with Moody's.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn set_away(away: bool) {
    AWAY.store(away, std::sync::atomic::Ordering::Relaxed);
}

static AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn away() -> bool {
    AWAY.load(std::sync::atomic::Ordering::Relaxed)
}
