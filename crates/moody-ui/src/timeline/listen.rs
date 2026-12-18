//! Listening (the design page's `tools`): an `⌥`-press in the upper half of the ruler plays
//! the whole mix from the pointer until it is let go; then the transport is as it was.
//! Dragging sideways starts it again from the pointer.

use super::Frame;
use crate::app::App;
use crate::gestures::Kind;
use eframe::egui::Pos2;

/// How far the pointer goes before the listening starts again from it.
const RESTART_AFTER: f32 = 4.0;

/// A listening press, held.
pub(crate) struct Listen {
    /// Where the playhead was, and whether it played.
    cursor: f64,
    playing: bool,
    /// Where it last started from, and whether it moved since the press.
    at: Pos2,
    moved: bool,
}

impl App {
    /// Plays the whole mix from under `p` until let go.
    pub(super) fn start_listen(&mut self, f: &Frame, p: Pos2) {
        let (cursor, playing) = (self.cursor(), self.playing());
        self.listen = Some(Listen { cursor, playing, at: p, moved: false });
        self.listen_from(f, p);
        if !self.playing() {
            self.toggle_play();
        }
    }

    /// Plays from under `p`, snapped as the playhead is.
    fn listen_from(&mut self, f: &Frame, p: Pos2) {
        let at = self.place_near(self.time_of(f.lanes, p.x), f.snap, &self.snap_points(false, false)).max(0.0);
        self.session.view_mut().cursor = at;
        self.seek(at);
    }

    /// A drag while held: it starts again from the pointer once it has gone far enough.
    pub(super) fn drag_listen(&mut self, f: &Frame, p: Pos2) {
        let Some(listen) = &mut self.listen else { return };
        if (p.x - listen.at.x).abs() < RESTART_AFTER {
            return;
        }
        (listen.at, listen.moved) = (p, true);
        self.listen_from(f, p);
    }

    /// Let go: the transport goes back to where it was, stopped or playing.
    pub(super) fn release_listen(&mut self) {
        let Some(listen) = self.listen.take() else { return };
        self.does(if listen.moved { Kind::Drag } else { Kind::Click });
        if !listen.playing && self.playing() {
            self.stop(false);
        }
        self.session.view_mut().cursor = listen.cursor;
        self.seek(listen.cursor);
    }

    /// Whether a listening press is held.
    pub fn listening(&self) -> bool {
        self.listen.is_some()
    }
}
