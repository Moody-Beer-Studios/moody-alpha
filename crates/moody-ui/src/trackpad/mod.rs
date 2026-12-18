//! Trackpad drums (the design page's `trackpad`): the Mac's trackpad cut into pads, each
//! playing a row of the drum map. Where a finger lands picks the pad; how far its contact
//! spreads in the first milliseconds says how loud. A hit goes in as a note on the MIDI
//! port "Trackpad" (`moody_engine::TrackpadIn`), so the instrument, recording and step
//! input take it as they take a keyboard's.
//!
//! The fingers come from Apple's private MultitouchSupport framework (`mac.rs`), about 100
//! frames a second, on a thread of its own. Here is everything after that, testable
//! anywhere: `Pads::frame` takes a frame of contacts and makes the hits. The window's side
//! (the view, the pads it draws, the commands) is `editor/trackpad.rs`.

#[cfg(target_os = "macos")]
mod mac;

use moody_engine::TrackpadIn;
use moody_model::{Held, Moves};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How the trackpad is cut into pads.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Layout {
    Three,
    TwoByThree,
    TwoByFour,
    ThreeByFour,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::Three, Layout::TwoByThree, Layout::TwoByFour, Layout::ThreeByFour];

    /// As the drum map's file and `trackpad.layout` name it.
    pub fn key(self) -> &'static str {
        match self {
            Layout::Three => "3c",
            Layout::TwoByThree => "2x3",
            Layout::TwoByFour => "2x4",
            Layout::ThreeByFour => "3x4",
        }
    }

    pub fn from_key(key: &str) -> Option<Layout> {
        Layout::ALL.into_iter().find(|l| l.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Three => "3 columns",
            Layout::TwoByThree => "2 × 3",
            Layout::TwoByFour => "2 × 4",
            Layout::ThreeByFour => "3 × 4",
        }
    }

    /// Columns and rows, the rows counted from the edge nearest you.
    pub fn grid(self) -> (usize, usize) {
        match self {
            Layout::Three => (3, 1),
            Layout::TwoByThree => (3, 2),
            Layout::TwoByFour => (4, 2),
            Layout::ThreeByFour => (4, 3),
        }
    }

    pub fn pads(self) -> usize {
        let (cols, rows) = self.grid();
        cols * rows
    }

    /// The pad under a point of the trackpad, 0..1 each way, y up from the edge nearest
    /// you: counted along the nearest row first.
    pub fn at(self, x: f32, y: f32) -> usize {
        pad_at(self.grid(), x, y)
    }

    /// What each pad plays at first, as General MIDI's keys: kick at the near left, the snare
    /// beside it, toms to the right, hats and cymbals at the far edge.
    pub fn defaults(self) -> &'static [Option<u8>] {
        use moody_core::follow::gm::*;
        match self {
            Layout::Three => &[Some(KICK), Some(SNARE), Some(CLOSED_HAT)],
            Layout::TwoByThree => &[Some(KICK), Some(SNARE), Some(LOW_TOM), Some(CLOSED_HAT), Some(OPEN_HAT), Some(CRASH)],
            Layout::TwoByFour => &[
                Some(KICK),
                Some(SNARE),
                Some(LOW_TOM),
                Some(HIGH_TOM),
                Some(CLOSED_HAT),
                Some(OPEN_HAT),
                Some(RIDE),
                Some(CRASH),
            ],
            Layout::ThreeByFour => &[
                Some(KICK),
                Some(SNARE),
                Some(SIDE_STICK),
                Some(LOW_TOM),
                Some(CLOSED_HAT),
                Some(OPEN_HAT),
                Some(MID_TOM),
                Some(HIGH_TOM),
                Some(RIDE),
                Some(CRASH),
                None,
                None,
            ],
        }
    }
}

/// One finger in a frame. `id` is the source's own, the same while the finger stays down;
/// `x` and `y` are 0..1, y up from the edge nearest you; `size` is how much of the finger
/// touches, in the framework's own unit.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// A hit, for the window: the pad, what it played (None: the pad plays nothing; the lowest
/// note of a chord) and how loud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub pad: usize,
    pub pitch: Option<u8>,
    pub vel: u8,
}

/// What a finger does after it lands, on a track's notes (`#trackpad-notes`); drums have none
/// of it: only landing plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Notes {
    pub held: Held,
    pub moves: Moves,
    /// A finger slid along a row plays the next pad.
    pub slides: bool,
}

/// Where the song is, for a held finger's repeats: the beat `beat` at `at` (the pads' clock,
/// `Pads::now`), beats a second (the tempo, also while stopped) and the grid's step in beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub at: f64,
    pub beat: f64,
    pub per_sec: f64,
    pub step: f64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { at: 0.0, beat: 0.0, per_sec: 2.0, step: 0.25 }
    }
}

impl Clock {
    /// The step of the grid that `now` is in, counted from the song's start.
    fn step_at(&self, now: f64) -> i64 {
        ((self.beat + (now - self.at) * self.per_sec) / self.step.max(1e-3) + 1e-6).floor() as i64
    }
}

#[derive(Clone, Debug)]
struct Finger {
    pad: usize,
    began: f64,
    peak: f32,
    fired: bool,
    vel: u8,
    /// Where it is, and how high it landed (once it fired).
    x: f32,
    y: f32,
    landed_y: f32,
    /// The notes it sounds, to end when it lifts or moves on.
    sounding: Vec<u8>,
    /// The step of the grid it last played in, and how far an arpeggio has gone.
    step: i64,
    arp: usize,
}

/// How many hits the range from soft to loud is learnt from.
const LEARNT_FROM: usize = 32;
/// How loud a hit is before there is a range to go by.
const FIRST_VEL: f32 = 0.8;
/// After the last finger lifts, a tap's click or a scroll's tail can still come: they are
/// swallowed for this long too.
const AFTER_LIFT: Duration = Duration::from_millis(300);
/// How far up a held finger may wander, as a part of its pad's height, before it moves
/// anything: a finger is never quite still.
const DEAD: f32 = 0.12;
/// The controllers `Moves` sends.
const MOD_WHEEL: u8 = 1;
const BRIGHTNESS: u8 = 74;

/// The trackpad's side of it, shared with the framework's thread.
pub struct Pads {
    /// The trackpad plays: the view is on, at Fingers play, and the window is in front.
    pub playing: bool,
    /// Columns and rows it is cut into, counted from the near left.
    pub grid: (usize, usize),
    /// What each pad plays: a note, a chord, or nothing.
    pub pitches: Vec<Vec<u8>>,
    pub channel: u8,
    /// How long a contact is watched for how loud it lands, seconds.
    pub listen: f64,
    /// On a track's notes, what a finger does after it lands; None on drums.
    pub notes: Option<Notes>,
    /// Step input is on: a finger writes its landing only, no repeats or slides.
    pub stepping: bool,
    pub clock: Clock,
    fingers: HashMap<u64, Finger>,
    peaks: VecDeque<f32>,
    sink: Option<TrackpadIn>,
    /// The hits since the window last looked.
    hits: Vec<Hit>,
    lifted: Option<Instant>,
    /// What a held finger's move last sent: 0 at rest.
    moved: u16,
    /// What the times of the frames count from.
    epoch: Instant,
    repaint: Option<eframe::egui::Context>,
    /// What went wrong reading the trackpad, once.
    pub trouble: Option<String>,
    /// Every message sent, for the tests.
    #[cfg(test)]
    sent: Vec<[u8; 3]>,
}

impl Default for Pads {
    fn default() -> Self {
        Pads {
            playing: false,
            grid: Layout::TwoByFour.grid(),
            pitches: Vec::new(),
            channel: 0,
            listen: 0.012,
            notes: None,
            stepping: false,
            clock: Clock::default(),
            fingers: HashMap::new(),
            peaks: VecDeque::new(),
            sink: None,
            hits: Vec::new(),
            lifted: None,
            moved: 0,
            epoch: Instant::now(),
            repaint: None,
            trouble: None,
            #[cfg(test)]
            sent: Vec::new(),
        }
    }
}

/// The pad under a point, 0..1 each way, y up from the edge nearest you, in a trackpad cut
/// into `cols` × `rows`: counted along the nearest row first.
pub fn pad_at((cols, rows): (usize, usize), x: f32, y: f32) -> usize {
    let col = (x.clamp(0.0, 0.9999) * cols as f32) as usize;
    let row = (y.clamp(0.0, 0.9999) * rows as f32) as usize;
    row * cols + col
}

impl Pads {
    /// Seconds on the pads' own clock, which the frames' times count by.
    pub fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// A source's whole frame at `now` (seconds): every finger down. A finger not seen before
    /// has landed; one missing has lifted. `group` is the trackpad, for a source that reports
    /// each apart: its number is in the top half of each id, and a frame lifts only its own.
    pub fn frame(&mut self, now: f64, group: Option<u32>, contacts: &[Contact]) {
        if !self.playing {
            self.let_go();
            return;
        }
        let mine = |id: u64| group.is_none_or(|g| (id >> 32) as u32 == g);
        let gone: Vec<u64> =
            self.fingers.keys().filter(|id| mine(**id) && !contacts.iter().any(|c| c.id == **id)).copied().collect();
        for id in gone {
            let mut f = self.fingers.remove(&id).expect("listed");
            // Lifted before its window closed: it hits with what it had.
            if !f.fired {
                self.fire(&mut f, now);
            }
            self.silence(&f.sounding);
            if self.fingers.is_empty() {
                self.lifted = Some(Instant::now());
            }
        }
        for c in contacts {
            match self.fingers.get_mut(&c.id) {
                Some(f) => {
                    if !f.fired {
                        f.peak = f.peak.max(c.size);
                    }
                    (f.x, f.y) = (c.x, c.y);
                }
                None => {
                    let pad = pad_at(self.grid, c.x, c.y);
                    let f = Finger {
                        pad,
                        began: now,
                        peak: c.size,
                        fired: false,
                        vel: 0,
                        x: c.x,
                        y: c.y,
                        landed_y: c.y,
                        sounding: Vec::new(),
                        step: 0,
                        arp: 0,
                    };
                    self.fingers.insert(c.id, f);
                }
            }
        }
        let mut ids: Vec<u64> = self.fingers.keys().copied().collect();
        // Landed first, played first: a chord's notes keep their order.
        ids.sort_by(|a, b| self.fingers[a].began.total_cmp(&self.fingers[b].began).then(a.cmp(b)));
        for id in ids {
            let mut f = self.fingers.remove(&id).expect("listed");
            if !f.fired && now - f.began >= self.listen - 1e-9 {
                self.fire(&mut f, now);
            } else if f.fired {
                self.held(&mut f, now);
            }
            self.fingers.insert(id, f);
        }
        self.express();
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
    }

    /// The loudness of a contact whose peak was `peak`: through the range of the last hits.
    fn velocity(&mut self, peak: f32) -> u8 {
        self.peaks.push_back(peak);
        if self.peaks.len() > LEARNT_FROM {
            self.peaks.pop_front();
        }
        let lo = self.peaks.iter().copied().fold(f32::MAX, f32::min);
        let hi = self.peaks.iter().copied().fold(f32::MIN, f32::max);
        let v = if self.peaks.len() >= 2 && hi - lo > 1e-6 {
            0.15 + 0.85 * ((peak - lo) / (hi - lo)).clamp(0.0, 1.0)
        } else {
            FIRST_VEL
        };
        (v * 127.0).round().clamp(1.0, 127.0) as u8
    }

    fn fire(&mut self, f: &mut Finger, now: f64) {
        f.fired = true;
        f.vel = self.velocity(f.peak);
        f.landed_y = f.y;
        f.step = self.clock.step_at(now);
        let pitches = self.pitches.get(f.pad).cloned().unwrap_or_default();
        // An arpeggio starts on its lowest note; the rest come a step each.
        let arpeggio = self.notes.is_some_and(|n| n.held == Held::Arpeggio) && !self.stepping;
        f.sounding = if arpeggio { pitches.iter().take(1).copied().collect() } else { pitches.clone() };
        f.arp = 0;
        self.sound(&f.sounding, f.vel);
        self.hits.push(Hit { pad: f.pad, pitch: pitches.first().copied(), vel: f.vel });
    }

    /// A fired finger that stays: it slides to the next pad of its row, or repeats on the
    /// grid, as the notes' settings say.
    fn held(&mut self, f: &mut Finger, now: f64) {
        let Some(notes) = self.notes.filter(|_| !self.stepping) else { return };
        let cols = self.grid.0.max(1);
        let under = pad_at(self.grid, f.x, f.y);
        if notes.slides && under != f.pad && under / cols == f.pad / cols {
            let pitches = self.pitches.get(under).cloned().unwrap_or_default();
            if !pitches.is_empty() {
                // Legato: the next note starts before the last one ends.
                self.sound(&pitches, f.vel);
                let old = std::mem::replace(&mut f.sounding, pitches.clone());
                self.silence(&old);
                f.pad = under;
                f.arp = 0;
                self.hits.push(Hit { pad: under, pitch: pitches.first().copied(), vel: f.vel });
            }
        }
        if notes.held == Held::Sustain {
            return;
        }
        let step = self.clock.step_at(now);
        if step <= f.step {
            return;
        }
        f.step = step;
        let pitches = self.pitches.get(f.pad).cloned().unwrap_or_default();
        if pitches.is_empty() {
            return;
        }
        let next = match notes.held {
            Held::Arpeggio => {
                f.arp = (f.arp + 1) % pitches.len();
                vec![pitches[f.arp]]
            }
            _ => pitches,
        };
        let old = std::mem::take(&mut f.sounding);
        self.silence(&old);
        self.sound(&next, f.vel);
        f.sounding = next;
    }

    /// What the held fingers' moves send: the highest of them, from where each landed, a
    /// pad's height for the whole range.
    fn express(&mut self) {
        let Some(notes) = self.notes else { return };
        let rows = self.grid.1.max(1) as f32;
        let up = self
            .fingers
            .values()
            .filter(|f| f.fired)
            .map(|f| (((f.y - f.landed_y) * rows - DEAD) / (1.0 - DEAD)).clamp(0.0, 1.0))
            .fold(0.0, f32::max);
        self.move_to(notes.moves, up);
    }

    fn move_to(&mut self, moves: Moves, up: f32) {
        let value = match moves {
            Moves::Off => 0,
            Moves::Bend => (up * 8191.0).round() as u16,
            _ => (up * 127.0).round() as u16,
        };
        if value == self.moved {
            return;
        }
        self.moved = value;
        let ch = self.channel & 15;
        match moves {
            Moves::Off => {}
            Moves::ModWheel => self.send([0xB0 | ch, MOD_WHEEL, value as u8]),
            Moves::Brightness => self.send([0xB0 | ch, BRIGHTNESS, value as u8]),
            Moves::Bend => {
                let v = 8192 + value;
                self.send([0xE0 | ch, (v & 0x7F) as u8, (v >> 7) as u8]);
            }
        }
    }

    fn sound(&mut self, pitches: &[u8], vel: u8) {
        for p in pitches {
            self.send([0x90 | self.channel, *p, vel]);
        }
    }

    fn silence(&mut self, pitches: &[u8]) {
        for p in pitches {
            self.send([0x80 | self.channel, *p, 0]);
        }
    }

    fn send(&mut self, bytes: [u8; 3]) {
        #[cfg(test)]
        self.sent.push(bytes);
        if let Some(sink) = &self.sink {
            sink.send(bytes);
        }
    }

    /// Every finger let go of: what sounds ends, and a move goes back to rest.
    fn let_go(&mut self) {
        self.lifted = None;
        let sounding: Vec<u8> = self.fingers.drain().flat_map(|(_, f)| f.sounding).collect();
        self.silence(&sounding);
        if let Some(notes) = self.notes {
            self.move_to(notes.moves, 0.0);
        }
        self.moved = 0;
    }

    /// Fingers on the trackpad now.
    pub fn down(&self) -> usize {
        self.fingers.len()
    }

    /// The pads held down now, each with how loud its finger landed.
    pub fn held_pads(&self) -> Vec<(usize, u8)> {
        self.fingers.values().filter(|f| f.fired).map(|f| (f.pad, f.vel)).collect()
    }

    /// How far up the held fingers have moved, 0 to 1, as last sent.
    pub fn moved(&self) -> f32 {
        let most = if self.notes.is_some_and(|n| n.moves == Moves::Bend) { 8191.0 } else { 127.0 };
        self.moved as f32 / most
    }

    /// A finger is down, or one lifted a moment ago: a click or a scroll now is the
    /// trackpad's, not the pointer's.
    pub fn busy(&self) -> bool {
        self.playing && (!self.fingers.is_empty() || self.lifted.is_some_and(|t| t.elapsed() < AFTER_LIFT))
    }

    pub fn take_hits(&mut self) -> Vec<Hit> {
        std::mem::take(&mut self.hits)
    }
}

/// The trackpad as the window holds it: the pads, shared with the framework's thread.
#[derive(Clone, Default)]
pub struct Trackpad {
    pads: Arc<Mutex<Pads>>,
    /// The real window's context, once it runs: only then is the trackpad read.
    window: Option<eframe::egui::Context>,
    started: bool,
    /// The pointer is held still.
    held: bool,
}

impl Trackpad {
    pub fn pads(&self) -> MutexGuard<'_, Pads> {
        self.pads.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The real window runs: the trackpad can be read once it is wanted.
    pub fn in_window(&mut self, ctx: eframe::egui::Context) {
        self.pads().repaint = Some(ctx.clone());
        self.window = Some(ctx);
    }

    pub fn connect(&mut self, sink: TrackpadIn) {
        self.pads().sink = Some(sink);
    }

    /// Starts reading the trackpad, the first time it plays, in the real window only.
    pub fn start(&mut self) {
        if self.started || self.window.is_none() {
            return;
        }
        self.started = true;
        #[cfg(target_os = "macos")]
        if let Err(why) = mac::listen(self.pads.clone()) {
            self.pads().trouble = Some(why);
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.pads().trouble = Some("the trackpad's fingers are read on a Mac only".into());
        }
    }

    /// Holds the pointer still while the trackpad plays (the setting), in the real window.
    pub fn hold_pointer(&mut self, hold: bool) {
        if hold == self.held || self.window.is_none() {
            return;
        }
        self.held = hold;
        #[cfg(target_os = "macos")]
        mac::hold_pointer(hold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing() -> Pads {
        Pads {
            playing: true,
            pitches: [36, 38, 45, 50, 42, 0, 51, 49].map(|p| if p == 0 { vec![] } else { vec![p] }).to_vec(),
            ..Pads::default()
        }
    }

    fn at(id: u64, x: f32, y: f32, size: f32) -> Contact {
        Contact { id, x, y, size }
    }

    #[test]
    fn a_finger_hits_the_pad_under_it_once_its_window_has_closed() {
        let mut p = playing();
        p.frame(0.0, None, &[at(1, 0.1, 0.1, 0.4)]);
        assert!(p.take_hits().is_empty(), "still listening");
        p.frame(0.006, None, &[at(1, 0.1, 0.1, 0.6)]);
        p.frame(0.012, None, &[at(1, 0.1, 0.1, 0.5)]);
        assert_eq!(p.take_hits(), [Hit { pad: 0, pitch: Some(36), vel: 102 }], "the first hit has no range yet");
        // Resting, moving or staying: nothing more.
        p.frame(0.1, None, &[at(1, 0.9, 0.9, 0.5)]);
        assert!(p.take_hits().is_empty());
        assert_eq!(p.down(), 1);
        p.frame(0.2, None, &[]);
        assert_eq!(p.down(), 0);
    }

    #[test]
    fn a_landing_that_spreads_further_is_louder() {
        let mut p = playing();
        let mut hit = |id: u64, t: f64, peak: f32| {
            p.frame(t, None, &[at(id, 0.3, 0.2, 0.1)]);
            p.frame(t + 0.006, None, &[at(id, 0.3, 0.2, peak)]);
            p.frame(t + 0.02, None, &[]);
            p.take_hits()[0].vel
        };
        hit(1, 0.0, 0.2);
        hit(2, 1.0, 1.0);
        let soft = hit(3, 2.0, 0.3);
        let hard = hit(4, 3.0, 0.9);
        assert!(soft < hard, "{soft} {hard}");
        assert!(hit(5, 4.0, 0.05) == 19, "below the range is the softest");
    }

    #[test]
    fn a_finger_lifted_before_its_window_ends_still_hits_and_the_pad_s_place_is_kept() {
        let mut p = playing();
        p.grid = Layout::Three.grid();
        p.pitches = vec![vec![36], vec![38], vec![42]];
        p.frame(0.0, None, &[at(1, 0.5, 0.9, 0.3)]);
        p.frame(0.004, None, &[]);
        assert_eq!(p.take_hits(), [Hit { pad: 1, pitch: Some(38), vel: 102 }]);
    }

    #[test]
    fn two_trackpads_fingers_are_kept_apart() {
        let mut p = playing();
        let a = |n: u64| n | (1 << 32);
        let b = |n: u64| n | (2 << 32);
        p.frame(0.0, Some(1), &[at(a(1), 0.1, 0.1, 0.3)]);
        p.frame(0.0, Some(2), &[at(b(1), 0.9, 0.9, 0.3)]);
        assert_eq!(p.down(), 2);
        // The second trackpad's frame lifts only its own fingers.
        p.frame(0.02, Some(2), &[]);
        assert_eq!(p.down(), 1);
        // The lifted one hits as it lifts; the other once its window has closed.
        let pads: Vec<usize> = p.take_hits().iter().map(|h| h.pad).collect();
        assert_eq!(pads, [7, 0]);
    }

    #[test]
    fn nothing_hits_while_it_does_not_play() {
        let mut p = Pads { playing: false, ..playing() };
        p.frame(0.0, None, &[at(1, 0.1, 0.1, 0.4)]);
        p.frame(0.05, None, &[at(1, 0.1, 0.1, 0.4)]);
        assert!(p.take_hits().is_empty());
        assert_eq!(p.down(), 0);
        assert!(!p.busy());
    }

    /// A strip of C major from C4, eight pads in a row, playing notes.
    fn strip(held: Held, moves: Moves) -> Pads {
        Pads {
            playing: true,
            grid: (8, 1),
            pitches: [60, 62, 64, 65, 67, 69, 71, 72].map(|p| vec![p]).to_vec(),
            notes: Some(Notes { held, moves, slides: true }),
            ..Pads::default()
        }
    }

    fn sent(p: &mut Pads) -> Vec<[u8; 3]> {
        std::mem::take(&mut p.sent)
    }

    #[test]
    fn a_held_note_lasts_until_its_finger_lifts() {
        let mut p = strip(Held::Sustain, Moves::Off);
        p.frame(0.0, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.02, None, &[at(1, 0.05, 0.5, 0.4)]);
        assert_eq!(sent(&mut p), [[0x90, 60, 102]]);
        for k in 0..50 {
            p.frame(0.03 + k as f64 * 0.01, None, &[at(1, 0.06, 0.5, 0.5)]);
        }
        assert!(sent(&mut p).is_empty(), "held: nothing more");
        assert_eq!(p.held_pads(), [(0, 102)]);
        p.frame(1.0, None, &[]);
        assert_eq!(sent(&mut p), [[0x80, 60, 0]]);
    }

    #[test]
    fn moving_a_held_finger_up_turns_the_mod_wheel_and_back_down_at_rest() {
        let mut p = strip(Held::Sustain, Moves::ModWheel);
        p.frame(0.0, None, &[at(1, 0.3, 0.2, 0.4)]);
        p.frame(0.02, None, &[at(1, 0.3, 0.2, 0.4)]);
        sent(&mut p);
        // A finger wanders a little without moving anything.
        p.frame(0.03, None, &[at(1, 0.3, 0.25, 0.4)]);
        assert!(sent(&mut p).is_empty());
        p.frame(0.04, None, &[at(1, 0.3, 0.6, 0.4)]);
        p.frame(0.05, None, &[at(1, 0.3, 0.9, 0.4)]);
        let wheel: Vec<u8> = sent(&mut p).iter().inspect(|m| assert_eq!(m[..2], [0xB0, 1])).map(|m| m[2]).collect();
        assert!(wheel.len() == 2 && wheel[0] < wheel[1] && wheel[1] <= 127, "{wheel:?}");
        p.frame(0.1, None, &[]);
        assert_eq!(sent(&mut p), [[0x80, 64, 0], [0xB0, 1, 0]], "E4 ends, the wheel goes back");
    }

    #[test]
    fn a_bend_goes_up_from_the_middle() {
        let mut p = strip(Held::Sustain, Moves::Bend);
        p.frame(0.0, None, &[at(1, 0.3, 0.0, 0.4)]);
        p.frame(0.02, None, &[at(1, 0.3, 0.0, 0.4)]);
        p.frame(0.03, None, &[at(1, 0.3, 1.0, 0.4)]);
        assert_eq!(sent(&mut p).last(), Some(&[0xE0, 0x7F, 0x7F]), "all the way up");
        p.frame(0.04, None, &[]);
        assert_eq!(sent(&mut p).last(), Some(&[0xE0, 0, 64]), "the middle again");
    }

    #[test]
    fn a_finger_slid_along_its_row_plays_the_next_note_legato() {
        let mut p = strip(Held::Sustain, Moves::Off);
        p.frame(0.0, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.02, None, &[at(1, 0.05, 0.5, 0.4)]);
        sent(&mut p);
        p.frame(0.05, None, &[at(1, 0.2, 0.5, 0.4)]);
        assert_eq!(sent(&mut p), [[0x90, 62, 102], [0x80, 60, 0]], "the next starts before the last ends");
        assert_eq!(p.held_pads(), [(1, 102)]);
        // With step input a finger writes its landing only.
        p.stepping = true;
        p.frame(0.08, None, &[at(1, 0.4, 0.5, 0.4)]);
        assert!(sent(&mut p).is_empty());
    }

    #[test]
    fn a_held_finger_repeats_on_the_grid_and_an_arpeggio_climbs_its_chord() {
        let mut p = strip(Held::Repeat, Moves::Off);
        // Two beats a second, sixteenths: a step every 0.125 s from 0.
        p.clock = Clock { at: 0.0, beat: 0.0, per_sec: 2.0, step: 0.25 };
        p.frame(0.05, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.07, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.11, None, &[at(1, 0.05, 0.5, 0.4)]);
        assert_eq!(sent(&mut p), [[0x90, 60, 102]], "the landing, then nothing before the step");
        p.frame(0.13, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.2, None, &[at(1, 0.05, 0.5, 0.4)]);
        assert_eq!(sent(&mut p), [[0x80, 60, 0], [0x90, 60, 102]], "once a step");

        let mut p = strip(Held::Arpeggio, Moves::Off);
        p.pitches[0] = vec![60, 64, 67];
        p.frame(0.0, None, &[at(1, 0.05, 0.5, 0.4)]);
        p.frame(0.02, None, &[at(1, 0.05, 0.5, 0.4)]);
        for k in 1..=3 {
            p.frame(k as f64 * 0.125 + 0.001, None, &[at(1, 0.05, 0.5, 0.4)]);
        }
        let ons: Vec<u8> = sent(&mut p).iter().filter(|m| m[0] == 0x90).map(|m| m[1]).collect();
        assert_eq!(ons, [60, 64, 67, 60]);
    }

    #[test]
    fn a_layout_counts_its_pads_from_the_near_left() {
        assert_eq!(Layout::TwoByFour.at(0.0, 0.0), 0);
        assert_eq!(Layout::TwoByFour.at(0.99, 0.0), 3);
        assert_eq!(Layout::TwoByFour.at(0.0, 0.99), 4);
        assert_eq!(Layout::ThreeByFour.at(0.6, 0.5), 6);
        assert_eq!(Layout::Three.at(0.5, 0.99), 1);
        for l in Layout::ALL {
            assert_eq!(l.defaults().len(), l.pads(), "{l:?}");
            assert_eq!(Layout::from_key(l.key()), Some(l));
        }
    }
}
