//! Playing and stopping, the loop and the route.

use super::*;

impl App {
    pub(crate) fn seek(&mut self, secs: f64) {
        self.engine.seek(secs);
        self.heard = (secs, Instant::now());
        // A device's next callback may still report where it was; a stepped one cannot.
        self.hold_until = (!self.engine.stepped()).then(|| Instant::now() + Duration::from_millis(80));
    }

    pub(crate) fn toggle_play(&mut self) {
        if self.measuring.is_some() {
            return;
        }
        if self.recording.is_some() || self.playing {
            self.stop(self.settings.text("stop_returns") != "off");
        } else if self.render_borrows() {
            self.message = LENT.into();
        } else if self.output_missing() {
            self.message = WAITING.into();
        } else {
            self.play_origin = Some(self.cursor());
            // An arrangement plays from the playhead when it is in one of its sections,
            // else from its first. Round a loop the timeline plays as it lies.
            self.sync_route();
            let from = self.arrangement_start(self.cursor()).filter(|_| self.route_sent.is_some()).unwrap_or(self.cursor());
            self.session.view_mut().cursor = from;
            let sections = &self.session.project().props.sections;
            let played = self.arrangement().map(|a| a.played(sections)).unwrap_or_default();
            self.entry_now = played.iter().position(|s| from >= s.start - 1e-9 && from < s.end());
            self.seek(from);
            // The first stretch that holds the place, whichever the transport stood in.
            let leg = self.legs().iter().position(|l| from >= l.start - 1e-9 && from < l.end - 1e-9);
            if let Some(leg) = leg.filter(|_| self.route_sent.is_some()) {
                self.engine.seek_leg(leg, from);
            }
            self.engine.play();
            self.playing = true;
            self.engine_played = false;
            self.follow = true;
        }
    }

    /// Gives the engine the stretches of the arrangement chosen, or none: while a take is
    /// made and round a loop the timeline plays as it lies.
    pub(crate) fn sync_route(&mut self) {
        let legs: Vec<(f64, f64)> = self.legs().iter().map(|l| (l.start, l.end)).collect();
        let wanted = Some(legs).filter(|l| !l.is_empty() && self.recording.is_none() && !self.loop_on());
        if wanted != self.route_sent {
            self.engine.set_route(wanted.clone());
            self.route_sent = wanted;
        }
    }

    /// Whether a loop is on: then the timeline plays as it lies, round it.
    pub(crate) fn loop_on(&self) -> bool {
        self.loop_span().is_some()
    }

    /// What the loop goes round while it is on: the range, else the whole song, from its
    /// start to where its last item ends. None for a song with nothing in it.
    pub fn loop_span(&self) -> Option<(f64, f64)> {
        let song = || Some((0.0, self.session.project().end())).filter(|(_, end)| *end > 0.0);
        self.looping.then(|| self.session.view().range.or_else(song)).flatten()
    }

    /// Follows an arrangement as it plays: which entry it is in, by the stretch the engine
    /// says it is in, and its end, where the engine stops by itself and the window stops
    /// as Space would.
    pub(super) fn follow_route(&mut self) {
        if !self.playing || self.route_sent.is_none() {
            self.entry_now = None;
            return;
        }
        let project = self.session.project();
        let played = self.arrangement().map(|a| a.played(&project.props.sections)).unwrap_or_default();
        let legs = self.legs();
        let cursor = self.cursor();
        if let Some(n) = self.engine.leg().filter(|n| *n < legs.len()) {
            // Of the entries that make up the stretch, the one the playhead is in.
            let until = legs.get(n + 1).map_or(played.len(), |next| next.entry);
            let holds = |e: &usize| played.get(*e).is_some_and(|s| cursor >= s.start - 1e-9 && cursor < s.end());
            self.entry_now = (legs[n].entry..until).find(holds).or(self.entry_now);
        }
        let engine = self.engine.playing();
        self.engine_played |= engine;
        if self.engine_played && !engine && self.recording.is_none() {
            self.stop(self.settings.text("stop_returns") != "off");
        }
    }

    /// Enter: stops the way Space does not (the setting `stop_returns`): in place when
    /// Space returns, back where it started when Space stays. Does nothing while stopped.
    pub(super) fn stop_and_return(&mut self) {
        if self.measuring.is_none() && (self.playing || self.recording.is_some()) {
            self.stop(self.settings.text("stop_returns") == "off");
        }
    }

    /// Stops playback or a recording, which ends as it does either way, and with `back`
    /// puts the playhead where playback or the recording started.
    pub(crate) fn stop(&mut self, back: bool) {
        if self.recording.is_some() {
            self.stop_recording();
        }
        if self.playing {
            self.engine.stop();
            self.playing = false;
        }
        self.stepped = None;
        self.queued = None;
        // The engine is not sought: it is when playback starts, and a seek would clear what
        // the meters measured, which is read once the music has stopped.
        if let Some(origin) = self.play_origin.take().filter(|_| back) {
            self.act("cursor.set", json!({ "seconds": origin }));
            self.returned = Some(self.sought);
        }
    }

    /// Whether the transport is running.
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Whether the loop is on: round the range, else round the whole song.
    pub fn looping(&self) -> bool {
        self.looping
    }

    /// `L`: loops playback over the range, else over the whole song, or stops looping. Not
    /// while recording: a recording begun with the loop on goes round it until it is
    /// stopped (R-6).
    pub(super) fn toggle_loop(&mut self) {
        if self.recording.is_some() {
            return;
        }
        if !self.looping && self.session.view().range.is_none() && self.session.project().end() <= 0.0 {
            return self.message = "nothing to loop".into();
        }
        self.looping = !self.looping;
    }
}
