//! ⌘` and ⇧⌘`: on to the next of Moody's windows, or back to the one before, as AppKit goes
//! round one app's windows, with the editors of plug-ins in helpers among them. Those are
//! other apps' windows, which AppKit never goes to, so Moody goes round itself: the menu
//! bar's watch on the keys takes the press in Moody's windows (`menubar::take_cycles`), and a
//! helper hands Moody the press in its editor (`Plugins::take_editor_cycles`).

use crate::App;
use moody_model::FxId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow};

enum Stop {
    Window(Retained<NSWindow>),
    Editor(FxId),
}

impl App {
    /// Each frame: the presses of ⌘` since the last.
    pub(crate) fn cycle_windows(&mut self) {
        let mut presses: Vec<(Option<FxId>, bool)> = crate::menubar::take_cycles().into_iter().map(|back| (None, back)).collect();
        presses.extend(self.plugins.take_editor_cycles().into_iter().map(|(fx, back)| (Some(fx), back)));
        for (from, back) in presses {
            self.cycle_from(from, back);
        }
    }

    /// From the editor of slot `from`, or else Moody's key window: Moody's windows in the
    /// order they were made, then the editors in helpers.
    fn cycle_from(&mut self, from: Option<FxId>, back: bool) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        let shown = |w: &NSWindow| w.isVisible() && !w.isMiniaturized() && w.canBecomeKeyWindow();
        let mut stops: Vec<Stop> = app.windows().iter().filter(|w| shown(w)).map(Stop::Window).collect();
        stops.extend(self.plugins.editors_in_helpers().into_iter().map(Stop::Editor));
        let key = app.keyWindow();
        let here = stops.iter().position(|stop| match (stop, from) {
            (Stop::Editor(fx), Some(from)) => *fx == from,
            (Stop::Window(w), None) => key.as_ref().is_some_and(|key| key == w),
            _ => false,
        });
        let n = stops.len();
        let next = match here {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None => 0,
        };
        match stops.get(next) {
            Some(Stop::Window(window)) => {
                // A helper that had the keyboard has handed Moody being the active app.
                app.activate();
                window.makeKeyAndOrderFront(None);
            }
            Some(Stop::Editor(fx)) => {
                self.open_plugin_editor(*fx);
            }
            None => {}
        }
    }
}
