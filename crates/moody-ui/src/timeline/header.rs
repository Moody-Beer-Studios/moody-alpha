//! The track headers: where their parts are (`HeaderLayout`), what a press on them does,
//! dragging them to move tracks, their lower edge to set a track's height and their right
//! edge to set the width of them all, and drawing them.

use super::draw::{Paint, TrackRow};
use super::{Frame, GRIP, Press};
use crate::app::{App, DEFAULT_INPUT, MAX_TRACK_H, MIN_TRACK_H, Rename};
use crate::field::TextField;
use crate::gestures::SHIFT;
use crate::gestures::{Kind, Place, headers};
use crate::kit::icon::HeadIcon;
use crate::kit::{self, Look, State, button, level};
use crate::pointer::Pointer;
use crate::takes::Row;
use crate::theme::tint;
use eframe::egui::{self, FontId, Pos2, Rect, Stroke, pos2};
use moody_model::{AutoMode, AutoOwner, AutoTarget, Input, Parent, TrackId, TrackSlot};
use serde_json::{Value, json};

/// The headers' width: what a drag of their right edge keeps it within, and what a double
/// click on the edge puts it back to.
pub(crate) const MIN_HEADER_W: f32 = 196.0;
pub(crate) const MAX_HEADER_W: f32 = 520.0;
pub(crate) const HEADER_W: f32 = 248.0;
/// How far into the headers the grip of their right edge reaches. It stays out of the lanes:
/// an item that starts at the left end is trimmed there.
const EDGE: f32 = 4.0;

/// How far a header steps in for each level of folders: its colour bar, its triangle, its
/// name and its lines of buttons. The columns of M S R, the pan and the level never move.
pub(crate) const INDENT: f32 = 10.0;

/// The colour bar's width.
pub(super) const BAR_W: f32 = 4.0;

/// The x of the colour bar of a header that begins at `left`, for a track `depth` down.
pub(super) fn bar_x(left: f32, depth: usize) -> f32 {
    left + depth as f32 * INDENT
}

/// Where the first thing of a row's header stands, `depth` down, in a column of headers
/// that begins at `left`: a folder's triangle, and the lines of buttons under it.
pub(crate) fn indent(left: f32, depth: usize) -> f32 {
    left + 8.0 + depth as f32 * INDENT
}

/// Line 1, 18 tall, 3 from the top of a row that has lines of buttons under it: the name, M
/// S R and the pan fill it, and the level block, 16 tall, stands 1 further down. In a row
/// with that line alone it is in the middle of the row's height (`line_1`).
const LINE_1: f32 = 3.0;
pub(crate) const LETTER: egui::Vec2 = egui::vec2(19.0, 18.0);
/// The line's box the middle is reckoned by, as the Proposal's `--offset`.
const LINE_BOX: f32 = 19.0;
const LETTER_GAP: f32 = 3.0;
/// Line 2 begins 24 from the row's top, and each line after it 21 further.
const LINE_2: f32 = 24.0;
const LINE_STEP: f32 = 21.0;
/// The height from which a track's header has its second line, and its third.
pub(crate) const TWO_LINES: f32 = 46.0;
pub(crate) const THREE_LINES: f32 = 68.0;
/// The heights a drag of a row's lower edge lands on when within `SNAP` of them: one, two
/// and three whole lines.
const SNAPS: [f32; 3] = [24.0, 48.0, 68.0];
const SNAP: f32 = 6.0;

/// `h`, or the height of one, two or three whole lines when it is near one.
pub(super) fn snapped(h: f32) -> f32 {
    SNAPS.into_iter().find(|snap| (h - snap).abs() < SNAP).unwrap_or(h)
}
/// From the level's left edge to where line 1's last control and the lines of buttons end,
/// and from the level's right edge to the header's.
const BEFORE_LEVEL: f32 = 6.0;
const AFTER_LEVEL: f32 = 5.0;
/// The width from which the pan shows, and from which the level is its two wider forms.
const PAN_FROM: f32 = 232.0;
const LEVEL_MID_FROM: f32 = 236.0;
const LEVEL_WIDE_FROM: f32 = 300.0;
/// Not actions: the button's press opens the list of the track's fx, and `+n` makes the
/// row taller.
const FX_LIST: &str = "the fx list";
const IO_LIST: &str = "the io list";
const CHAIN: &str = "fx.toggle_chain_bypass";
const MORE_LINES: &str = "more lines";
/// The most of an input's name a header writes.
const INPUT_CHARS: usize = 10;

/// What a header's width leaves room for: how wide the level is (under 20 it is the thin
/// meter), and whether the pan shows. M, S and R never go.
pub(crate) fn fit(width: f32) -> (f32, bool) {
    let level = match width {
        w if w >= LEVEL_WIDE_FROM => level::WIDE,
        w if w >= LEVEL_MID_FROM => level::MID,
        _ => level::THIN,
    };
    (level, width >= PAN_FROM)
}

/// Where line 1's controls end in a column of headers `width` wide that begins at `left`,
/// and the left edges of M, S and R: the same at every depth, so that a take's S stands
/// under its track's.
pub(crate) fn columns(left: f32, width: f32) -> (f32, [f32; 3]) {
    let (level, pan) = fit(width);
    let end = left + width - AFTER_LEVEL - level - BEFORE_LEVEL;
    let letters = if pan { end - 18.0 - 5.0 } else { end };
    (end, [2.0, 1.0, 0.0].map(|n| letters - LETTER.x - n * (LETTER.x + LETTER_GAP)))
}

/// Where line 1 begins in a row `h` high, from the row's top: `alone`, without a line of
/// buttons under it, it is centred in the row's height.
pub(crate) fn line_1(h: f32, alone: bool) -> f32 {
    if alone { ((h - LINE_BOX) * 0.5).floor().max(0.0) } else { LINE_1 }
}

/// How many lines of buttons a row `h` high shows under line 1.
fn lines_in(h: f32) -> usize {
    match h {
        h if h < TWO_LINES => 0,
        h if h < THREE_LINES => 1,
        h => 2 + ((h - THREE_LINES) / LINE_STEP) as usize,
    }
}

/// The least height that shows `lines` lines of buttons.
fn height_for(lines: usize) -> f32 {
    match lines {
        0 => MIN_TRACK_H,
        1 => TWO_LINES,
        n => THREE_LINES + (n - 2) as f32 * LINE_STEP,
    }
}

/// Which way a route to an outlined header goes, from the track pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routed {
    /// It sends there: amber.
    To,
    /// It gets a send from there: green.
    From,
}

/// Where the parts of a track's header are. Line 1 holds, left to right, a folder's
/// triangle, the name, the pins of its comments, mute, solo and record-arm, the pan and, at
/// the right end, the level block. From 46 points a second line holds the buttons, in this
/// order: fx with its chain's dot, io, the input and the monitor of an armed track, the instrument, the automation's icon and
/// its mode, the takes control and a folder's switch for editing its tracks as one. What does not fit wraps to the next line, of which a row of 68 points
/// shows a second and every 21 more another; a row that hides wrapped buttons ends its
/// last line in `more`. The width trades too (`fit`): a narrow header drops the pan, then
/// thins the level to a meter. Every rect is on whole points.
/// Drawing, pressing and the tests all go by this, so they cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderLayout {
    pub track: TrackId,
    /// The header of the track's own row, take rows left out.
    pub rect: Rect,
    /// Whether the row is tall enough for line 2.
    pub two_lines: bool,
    /// Where a folder's triangle is, and is clicked.
    pub triangle: Rect,
    /// Where the name is drawn, edited, and clicked to edit.
    pub name: Rect,
    /// Mute and solo: in the same columns at every depth.
    pub buttons: [Rect; 2],
    /// Record-arm, right of solo, on a track that can record, has an input and is not
    /// frozen; its room stays empty on the others.
    pub arm: Option<Rect>,
    /// The pan's knob, between R and the level: dragged, a double click centres it.
    pub pan: Option<Rect>,
    /// The level block, the meter and the volume in one; under 20 points wide it is the
    /// thin meter, the row's height.
    pub level: Rect,
    /// The clip mark in the level block; a click clears it.
    pub clip: Rect,
    /// The rails in the level block, a channel each: one on a mono track, the left and
    /// under it (beside it in the thin meter) the right on a stereo one.
    pub rails: [Option<Rect>; 2],
    /// Where the volume is written under the level while it is pointed at or held, in a
    /// row of two lines whose level is a block.
    pub value: Option<Rect>,
    /// Opens the list of the track's fx (`fxlist.rs`); none on a click track.
    pub fx: Option<Rect>,
    /// Beside it on a track whose chain is not empty: bypasses the whole chain.
    pub fx_dot: Option<Rect>,
    /// What the track gets and sends; none on a click track.
    pub io: Option<Rect>,
    /// The input an armed track records from, which opens the menu of inputs.
    pub input: Option<Rect>,
    /// After the input, on an armed track that records audio: whether it hears its input.
    pub monitor: Option<Rect>,
    /// On a track with an instrument plug-in: opens the instrument's window.
    pub instrument: Option<Rect>,
    /// Shows and hides the automation rows.
    pub auto_rows: Option<Rect>,
    /// How the track plays its automation (off, read, touch, latch), when it has lanes; a
    /// click steps on to the next (X-7).
    pub automation: Option<Rect>,
    /// The control that shows and hides a track's take lanes, when it has takes.
    pub takes: Option<Rect>,
    /// On a folder: whether the tracks inside it are edited as one (D-7).
    pub as_one: Option<Rect>,
    /// The snowflake on line 1, before the name, of a track or folder that is itself
    /// frozen: a click unfreezes. A freeze or a render in place under way fills it.
    pub freeze: Option<Rect>,
    /// At the end of the last line shown, while buttons are wrapped out of sight: where it
    /// is and how many they are.
    pub more: Option<(Rect, usize)>,
    /// The least height at which the row shows every button.
    pub full_h: f32,
    /// After the name, the pins of the conversations on the track (`comments.rs`), when
    /// it has any: the name gives way to them.
    pub comments: Option<Rect>,
}

impl HeaderLayout {
    /// Whether the level is the thin meter, dragged up and down.
    pub fn thin(&self) -> bool {
        self.level.width() < 20.0
    }

    /// The place of the table of gestures at `p` in this header, in the order a press is
    /// given out: the takes control, which is not in this list, is asked before.
    fn place_at(&self, p: Pos2) -> Place {
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(p));
        let [mute, solo] = self.buttons.map(Some);
        let parts = [
            (self.pan, headers::PAN),
            (Some(self.clip), headers::CLIP),
            (Some(self.level), headers::LEVEL),
            (self.more.map(|(r, _)| r), headers::MORE),
            (self.freeze, headers::FREEZE),
            (self.instrument, headers::INSTRUMENT),
            (self.fx_dot, headers::FX_DOT),
            (self.fx, headers::FX),
            (self.io, headers::IO),
            (self.monitor, headers::MONITOR),
            (self.as_one, headers::AS_ONE),
            (mute, headers::MUTE),
            (solo, headers::SOLO),
            (self.arm, headers::ARM),
            (self.auto_rows, headers::AUTO_ROWS),
            (self.automation, headers::AUTO_MODE),
            (self.input, headers::INPUT),
            (Some(self.name), headers::NAME),
        ];
        parts.into_iter().find(|(r, _)| on(*r)).map_or(headers::BACKGROUND, |(_, place)| place)
    }
}

/// What the layout of a header goes by, of its track.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Facts {
    /// How deep in folders it is.
    pub depth: usize,
    /// It has tracks inside it.
    pub folder: bool,
    pub takes: bool,
    /// It can record: it is not a click track.
    pub records: bool,
    /// It was given no input: no R, no input and no monitor.
    pub no_input: bool,
    pub armed: bool,
    /// Armed by its R, or by an action: not only because it is selected.
    pub by_hand: bool,
    /// It records audio, whose input can be heard: not a track that takes MIDI.
    pub audio: bool,
    /// Its chain has an fx.
    pub chain: bool,
    /// Its format is stereo: the level block has a rail a channel.
    pub stereo: bool,
    /// Frozen, or inside a frozen folder: it cannot be armed.
    pub frozen: bool,
    /// Itself frozen, or being frozen or rendered in place: the snowflake stands before
    /// its name.
    pub snow: bool,
    /// How wide the automation's mode word is; none on a track without automation lanes.
    pub mode_w: Option<f32>,
    pub instrument: bool,
    /// How wide the input is, with its name.
    pub input_w: f32,
}

/// A button of the lines under line 1, or the automation's two as one: they wrap together.
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Fx,
    Io,
    Input,
    Monitor,
    Instrument,
    Auto,
    Takes,
    AsOne,
    More(usize),
}

/// Where buttons of `widths` stand in lines `room` wide, each as its line and how far
/// along it: one that does not fit after another begins the next line.
fn flow(widths: impl Iterator<Item = f32>, room: f32) -> Vec<(usize, f32)> {
    let (mut line, mut x) = (0, 0.0);
    widths
        .map(|w| {
            if x > 0.0 && x + w > room {
                (line, x) = (line + 1, 0.0);
            }
            let at = (line, x);
            x += w + button::HEAD_GAP;
            at
        })
        .collect()
}

/// The layout of the header of a row spanning `y0..y0 + h`, in a column of headers `width`
/// wide that begins at `left`.
pub(super) fn header_layout(track: TrackId, left: f32, width: f32, y0: f32, h: f32, facts: Facts) -> HeaderLayout {
    let (left, width, y0) = (left.round(), width.round(), y0.round());
    let right = left + width;
    // The buttons, in the order the lines hold them. A click track has neither fx nor io.
    let auto_w = button::HEAD_W + facts.mode_w.unwrap_or(0.0);
    // The chain's dot wraps with the rack, as the mode word with its icon.
    let fx_w = button::HEAD_W + if facts.chain { button::CHAIN_GAP + button::CHAIN_W } else { 0.0 };
    let armed = facts.records && facts.armed && !facts.no_input;
    let slots: Vec<(Slot, f32)> = [
        (facts.records, Slot::Fx, fx_w),
        (facts.records, Slot::Io, button::HEAD_W),
        (armed, Slot::Input, facts.input_w),
        (armed && facts.audio, Slot::Monitor, button::HEAD_W),
        (facts.instrument, Slot::Instrument, button::HEAD_W),
        (true, Slot::Auto, auto_w),
        (facts.takes, Slot::Takes, button::HEAD_W),
        (facts.folder, Slot::AsOne, button::HEAD_W),
    ]
    .into_iter()
    .filter(|(there, ..)| *there)
    .map(|(_, slot, w)| (slot, w))
    .collect();
    let shown = lines_in(h);
    // A row with line 1 alone has it in the middle of its height.
    let top = y0 + line_1(h, shown == 0 || slots.is_empty());
    let (level_w, pan) = fit(width);
    let level = match level_w < 20.0 {
        // The thin meter is the row's height, clear of the grip at the lower edge.
        true => {
            let from = if h >= MIN_TRACK_H { y0 + LINE_1 + 1.0 } else { top + 1.0 };
            Rect::from_min_max(
                pos2(right - AFTER_LEVEL - level_w, from),
                pos2(right - AFTER_LEVEL, (y0 + h - 4.0).max(from + level::H)),
            )
        }
        false => Rect::from_min_size(pos2(right - AFTER_LEVEL - level_w, top + 1.0), egui::vec2(level_w, level::H)),
    };
    // Where line 1's controls and the lines of buttons end.
    let (end, letters) = columns(left, width);
    let pan = pan.then(|| Rect::from_min_max(pos2(end - 18.0, top), pos2(end, top + LETTER.y)));
    let letter = |n: usize| Rect::from_min_size(pos2(letters[n], top), LETTER);
    let buttons = [letter(0), letter(1)];
    let arm = (facts.records && !facts.frozen && !facts.no_input).then(|| letter(2));
    let start = indent(left, facts.depth);
    let triangle = Rect::from_min_size(pos2(start, top + 1.0), egui::vec2(16.0, 16.0));
    // A folder's lines begin under its triangle; another track's a little further in.
    let lines_left = if facts.folder { start } else { start + 4.0 };
    let name_left = if facts.folder { triangle.right() + 5.0 } else { lines_left };
    // The snowflake stands where the name began, and the name after it.
    let freeze = facts.snow.then(|| Rect::from_min_size(pos2(name_left, top), button::SNOW));
    let name_left = freeze.map_or(name_left, |snow| snow.right() + LETTER_GAP);
    let name_right = (buttons[0].left() - LETTER_GAP).max(name_left);
    let name = Rect::from_min_max(pos2(name_left, top), pos2(name_right, top + LETTER.y));
    let two_lines = h >= TWO_LINES;
    let value = (two_lines && level_w >= level::MID)
        .then(|| Rect::from_min_size(pos2(level.left(), y0 + LINE_2 + 4.0), egui::vec2(level_w, level::VALUE_H)));
    let mut layout = HeaderLayout {
        track,
        rect: Rect::from_min_max(pos2(left, y0), pos2(right - 1.0, y0 + h - 1.0)),
        two_lines,
        triangle,
        name,
        buttons,
        arm,
        pan,
        level,
        clip: level::clip_mark(level),
        rails: level::rails(level, level::Rails::of(facts.stereo)),
        value,
        fx: None,
        fx_dot: None,
        io: None,
        input: None,
        monitor: None,
        instrument: None,
        auto_rows: None,
        automation: None,
        takes: None,
        as_one: None,
        freeze,
        more: None,
        full_h: MIN_TRACK_H,
        comments: None,
    };
    let room = end - lines_left;
    let all = flow(slots.iter().map(|(_, w)| *w), room);
    let lines = all.last().map_or(0, |(line, _)| line + 1);
    layout.full_h = height_for(lines);
    if shown == 0 {
        return layout;
    }
    // A row that hides lines ends its last one in "+n": as many buttons give way as it
    // takes for that to stand on a line that shows.
    let (slots, places) = match lines <= shown {
        true => (slots, all),
        false => (0..slots.len())
            .rev()
            .find_map(|kept| {
                let more = (Slot::More(slots.len() - kept), button::head_more_width(slots.len() - kept));
                let with: Vec<(Slot, f32)> = slots[..kept].iter().copied().chain([more]).collect();
                let places = flow(with.iter().map(|(_, w)| *w), room);
                places.last().is_some_and(|(line, _)| *line < shown).then_some((with, places))
            })
            .unwrap_or_default(),
    };
    for ((slot, w), (line, x)) in slots.into_iter().zip(places) {
        let min = pos2(lines_left + x, y0 + LINE_2 + line as f32 * LINE_STEP);
        let rect = Rect::from_min_size(min, egui::vec2(w, button::HEAD_H));
        match slot {
            Slot::Fx => {
                let rack = Rect::from_min_size(min, egui::vec2(button::HEAD_W, button::HEAD_H));
                layout.fx = Some(rack);
                layout.fx_dot = facts.chain.then(|| Rect::from_min_max(pos2(rack.right() + button::CHAIN_GAP, min.y), rect.max));
            }
            Slot::Io => layout.io = Some(rect),
            Slot::Input => layout.input = Some(rect),
            Slot::Monitor => layout.monitor = Some(rect),
            Slot::Instrument => layout.instrument = Some(rect),
            Slot::Auto => {
                let icon = Rect::from_min_size(min, egui::vec2(button::HEAD_W, button::HEAD_H));
                layout.auto_rows = Some(icon);
                layout.automation = facts.mode_w.map(|_| Rect::from_min_max(icon.right_top(), rect.max));
            }
            Slot::Takes => layout.takes = Some(rect),
            Slot::AsOne => layout.as_one = Some(rect),
            Slot::More(n) => layout.more = Some((rect, n)),
        }
    }
    layout
}

/// The input of an audio track as its header has room for it: "2", "7–8".
fn input_short(input: Input) -> String {
    match input.count {
        1 => input.first.to_string(),
        n => format!("{}–{}", input.first, input.first + n - 1),
    }
}

/// `name` cut to what a header writes of an input, ending in "…" where it is longer.
fn cut_short(name: &str) -> String {
    match name.chars().count() > INPUT_CHARS {
        true => name.chars().take(INPUT_CHARS - 1).chain(['…']).collect(),
        false => name.to_string(),
    }
}

/// A MIDI input as the header has room for it: "MIDI", "MIDI 2" for a channel, or the port.
pub(crate) fn midi_label(midi: &moody_model::MidiIn) -> String {
    match (&midi.port, midi.channel) {
        (None, None) => "MIDI".into(),
        (None, Some(c)) => format!("MIDI {}", c + 1),
        (Some(port), None) => port.clone(),
        (Some(port), Some(c)) => format!("{port} {}", c + 1),
    }
}

pub(crate) fn input_name(input: Input) -> String {
    match input.count {
        1 => format!("in {}", input.first),
        n => format!("in {}–{}", input.first, input.first + n - 1),
    }
}

/// Where a dragged track header would land.
pub(crate) struct HeaderDrop {
    /// The folder it goes into; none is the top level.
    pub(crate) parent: Option<TrackId>,
    /// Its place among the tracks of the folder that stay.
    pub(crate) index: usize,
    pub(crate) shown: DropShown,
}

pub(crate) enum DropShown {
    /// Into the folder: its header is lit.
    Onto(TrackId),
    /// Between rows: a line at the top or bottom edge of `row`, indented to `depth`.
    Line { row: usize, below: bool, depth: usize },
}

impl App {
    /// Where the parts of the header of the track on `row` are on screen.
    pub(crate) fn header_layout(&self, lanes: Rect, row: &Row) -> HeaderLayout {
        let y0 = lanes.top() + row.top - self.scroll_y;
        let track = self.session.project().track(row.track);
        let facts = Facts {
            depth: row.depth,
            folder: track.is_some_and(|t| !t.children.is_empty()),
            takes: track.is_some_and(|t| t.has_takes()),
            records: track.is_none_or(|t| !t.is_click()),
            no_input: track.is_some_and(|t| t.props.no_input),
            armed: track.is_some_and(|t| t.props.armed),
            by_hand: !self.armed_by_selection(row.track),
            audio: track.is_some_and(|t| !t.takes_midi()),
            chain: track.is_some_and(|t| !t.props.fx.is_empty()),
            stereo: track.is_some_and(|t| t.props.format.is_stereo()),
            frozen: track.is_some_and(|t| t.props.freeze.is_some()) || self.frozen_in(row.track).is_some(),
            snow: self.snowflake_of(row.track),
            mode_w: track.filter(|t| !t.automation.lanes.is_empty()).map(|t| button::head_word_width(t.automation.mode.name())),
            instrument: self.instrument_of(row.track).is_some(),
            input_w: track.map_or(0.0, |t| button::head_input_width(&self.input_shown(t))),
        };
        let mut layout = header_layout(row.track, lanes.left() - self.header_w, self.header_w, y0, row.h, facts);
        let pins = self.header_pins(row.track);
        if pins > 0 {
            let room = pins as f32 * kit::comment::STEP + 1.0;
            let name = layout.name;
            let left = (name.right() - room).max(name.left());
            layout.name = Rect::from_min_max(name.min, pos2(left - 2.0, name.bottom()));
            let top = name.center().y - kit::comment::ROOM.y * 0.5;
            layout.comments = Some(Rect::from_min_size(pos2(left, top), egui::vec2(room, kit::comment::ROOM.y)));
        }
        layout
    }

    /// What a header writes of the input `track` records from: the channels of an audio
    /// input, or what a track that takes MIDI hears, cut to the header's room.
    fn input_shown(&self, track: &moody_model::Track) -> String {
        match &track.props.midi_in {
            Some(midi) => cut_short(&self.midi_in_label(midi)),
            None => input_short(track.props.input.unwrap_or(DEFAULT_INPUT)),
        }
    }

    /// The headers' right edge when `p` is on it: the grip that sets their width, as high
    /// as the timeline: beside the ruler and the global lanes, the tracks' rows, the empty
    /// space under the last of them, the pinned rows and the foot.
    pub(crate) fn edge_at(&self, lanes: Rect, p: Pos2) -> bool {
        let top = lanes.top() - super::RULER_H - self.global_h();
        p.x >= lanes.left() - EDGE && p.x < lanes.left() && p.y >= top && p.y < self.window.bottom()
    }

    /// A press on the headers' right edge: a second one soon after the first puts the
    /// width back to the default; else it begins a drag.
    pub(super) fn press_header_edge(&mut self, f: &Frame, p: Pos2) -> bool {
        if !self.edge_at(f.lanes, p) || self.rename.is_some() {
            return false;
        }
        self.press_on(headers::EDGE);
        match self.edge_click.take() {
            Some(at) if f.now - at < 0.5 => {
                self.does(Kind::Double);
                self.header_w_dragged = Some(HEADER_W);
            }
            _ => {
                self.edge_click = Some(f.now);
                self.press = Press::HeaderEdge { at: p.x, base: self.header_w };
            }
        }
        true
    }

    /// Follows a drag of the headers' right edge.
    pub(super) fn drag_header_edge(&mut self, p: Pos2) {
        let Press::HeaderEdge { at, base } = self.press else { return };
        // It holds from the press: there is no distance to start it.
        self.does(Kind::Drag);
        self.header_w_dragged = Some((base + p.x - at).round().clamp(MIN_HEADER_W, MAX_HEADER_W));
        if (p.x - at).abs() > 2.0 {
            self.edge_click = None;
        }
    }

    /// Whether the clip mark of the header of `track` is lit: it has clipped since the mark
    /// was last clicked.
    pub fn header_clipped(&self, track: TrackId) -> bool {
        self.clipped.contains(&track)
    }

    /// How wide the track headers are.
    pub fn header_width(&self) -> f32 {
        self.header_w_dragged.unwrap_or(self.header_w)
    }

    /// As `header_layout`, for the row at `row` in the track list.
    fn header_at(&self, lanes: Rect, row: usize) -> Option<HeaderLayout> {
        self.track_rows().get(row).map(|r| self.header_layout(lanes, r))
    }

    /// Where the name of the track on `row` is drawn in its header, and clicked to edit.
    fn name_rect(&self, lanes: Rect, row: usize) -> Rect {
        self.header_at(lanes, row).map_or(Rect::NOTHING, |h| h.name)
    }

    /// The track whose header's lower edge is under `p`: the grip that sets its height.
    pub(crate) fn grip_at(&self, lanes: Rect, p: Pos2) -> Option<TrackId> {
        if p.x >= lanes.left() || p.x < lanes.left() - self.header_w || p.y < lanes.top() {
            return None;
        }
        let y = p.y - lanes.top() + self.scroll_y;
        let spot = self.spot(y).filter(|spot| spot.lane.is_none())?;
        let row = &self.track_rows()[spot.row];
        (y >= row.top + row.h - GRIP).then_some(row.track)
    }

    /// The tracks a height set on `track` is given to: all the selected ones when it is
    /// one of them, else only it.
    fn height_targets(&self, track: TrackId) -> Vec<TrackId> {
        let selected = &self.session.view().selection.tracks;
        match selected.contains(&track) {
            true => self.track_rows().into_iter().map(|r| r.track).filter(|id| selected.contains(id)).collect(),
            false => vec![track],
        }
    }

    /// A press on a header's lower edge: a second one soon after puts the height of the
    /// track, or of all the selected, back to the default; else it begins a drag.
    fn press_grip(&mut self, track: TrackId, p: Pos2, now: f64) {
        let tracks = self.height_targets(track);
        self.press_on(headers::GRIP);
        match self.grip_click.take() {
            Some((last, at)) if last == track && now - at < 0.5 => {
                self.does(Kind::Double);
                for id in &tracks {
                    self.track_scale.remove(id);
                }
            }
            _ => {
                self.grip_click = Some((track, now));
                let (at, base, before) = (p.y, self.height_of(track), self.track_scale.clone());
                self.press = Press::Grip { at, base, tracks, before };
            }
        }
    }

    /// Follows a drag of the lower edge: all its tracks get the height the pointer is at.
    pub(super) fn drag_grip(&mut self, p: Pos2) {
        let Press::Grip { at, base, tracks, .. } = &self.press else { return };
        let h = (base + p.y - at).clamp(MIN_TRACK_H, MAX_TRACK_H);
        let tracks = tracks.clone();
        // It holds from the press: there is no distance to start it.
        self.does(Kind::Drag);
        // Near the default it lands on it, and the tracks have no height of their own; near
        // one, two and three whole lines it lands on those.
        let default = (h - self.track_h).abs() < 2.0;
        let h = snapped(h);
        for id in tracks {
            match default {
                true => self.track_scale.remove(&id),
                false => self.track_scale.insert(id, h / self.track_h),
            };
        }
    }

    /// The folder whose triangle is under `p`, if any.
    fn disclosure_at(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)]) -> Option<TrackId> {
        if p.x >= lanes.left() || p.y < lanes.top() {
            return None;
        }
        let row = self.row_at_y(lanes, p.y);
        let &(id, _) = rows.get(row)?;
        let folder = !self.session.project().track(id)?.children.is_empty();
        (folder && self.header_at(lanes, row)?.triangle.contains(p)).then_some(id)
    }

    /// The tracks a drag of the header of `track` moves: all the selected ones when it is
    /// one of them, each with the tracks inside it, and only it otherwise. In display order.
    pub(crate) fn dragged_tracks(&self, track: TrackId) -> Vec<TrackId> {
        let project = self.session.project();
        let selected = &self.session.view().selection.tracks;
        if !selected.contains(&track) {
            return vec![track];
        }
        let inside_selected = |id: TrackId| {
            let mut up = project.slot_of(id).and_then(|s| if let Parent::Track(p) = s.parent { Some(p) } else { None });
            while let Some(parent) = up {
                if selected.contains(&parent) {
                    return true;
                }
                up = project.slot_of(parent).and_then(|s| if let Parent::Track(p) = s.parent { Some(p) } else { None });
            }
            false
        };
        let found = project.tracks_flat().into_iter().map(|(t, _)| t.id);
        found.filter(|id| selected.contains(id) && !inside_selected(*id)).collect()
    }

    /// Where letting go of the headers of `dragged` at `p` would put them: into the track
    /// under the middle of `p`, or between rows near their edges. None where they would
    /// not move, or would put a track inside itself.
    fn header_drop(&self, lanes: Rect, p: Pos2, rows: &[(TrackId, usize)], dragged: &[TrackId]) -> Option<HeaderDrop> {
        // Under the lanes are the pinned rows: a track let go there goes to the end of the
        // list, never to a row scrolled beneath them. Above the lanes is the first row in sight,
        // not one scrolled out of it.
        let p = pos2(p.x, p.y.max(lanes.top()));
        let row = if p.y >= lanes.bottom() { rows.len() } else { self.row_at_y(lanes, p.y) };
        let at = rows.get(row).map(|_| {
            let (y0, y1) = self.row_span(lanes, row);
            (row, (p.y - y0) / (y1 - y0))
        });
        let open = |id: TrackId| !self.session.view().folded.contains(&id);
        self.track_drop(rows, at, dragged, &open)
    }

    /// Where `dragged` would go when let go `at` a row of `rows` (the row and how far down it,
    /// 0 to 1), or after the last row: onto the middle half of a row, into that folder;
    /// above or below it, beside it. `open` says whether a folder's tracks follow its row.
    pub(crate) fn track_drop(
        &self,
        rows: &[(TrackId, usize)],
        at: Option<(usize, f32)>,
        dragged: &[TrackId],
        open: &dyn Fn(TrackId) -> bool,
    ) -> Option<HeaderDrop> {
        let project = self.session.project();
        let within = |id: TrackId| {
            let mut at = Some(id);
            while let Some(id) = at {
                if dragged.contains(&id) {
                    return true;
                }
                at = match project.slot_of(id) {
                    Some(TrackSlot { parent: Parent::Track(up), .. }) => Some(up),
                    _ => None,
                };
            }
            false
        };
        let siblings = |parent: Parent| match parent {
            Parent::Root => project.tracks.as_slice(),
            Parent::Track(id) => project.track(id).map_or(&[][..], |t| t.children.as_slice()),
        };
        // The tracks go in at `at` among the siblings of `parent`, counted with them in.
        let place = |parent: Parent, at: usize, shown: DropShown| {
            let list = siblings(parent);
            let index = at - list[..at.min(list.len())].iter().filter(|t| dragged.contains(&t.id)).count();
            // Where they are already, one after the other, is not a move.
            let slots: Option<Vec<TrackSlot>> = dragged.iter().map(|id| project.slot_of(*id)).collect();
            let in_place =
                slots.is_some_and(|slots| slots.iter().enumerate().all(|(n, s)| s.parent == parent && s.index == index + n));
            if in_place {
                return None;
            }
            let parent = match parent {
                Parent::Root => None,
                Parent::Track(id) => Some(id),
            };
            Some(HeaderDrop { parent, index, shown })
        };
        let root = Parent::Root;
        let Some((row, part, (target, depth))) = at.and_then(|(row, part)| rows.get(row).map(|r| (row, part, *r))) else {
            let last = rows.len().checked_sub(1)?;
            return place(root, project.tracks.len(), DropShown::Line { row: last, below: true, depth: 0 });
        };
        if within(target) {
            return None;
        }
        let slot = project.slot_of(target)?;
        if (0.25..=0.75).contains(&part) {
            return place(Parent::Track(target), siblings(Parent::Track(target)).len(), DropShown::Onto(target));
        }
        if part < 0.25 {
            return place(slot.parent, slot.index, DropShown::Line { row, below: false, depth });
        }
        // Under an open folder is where its first child would go.
        match open(target) && !siblings(Parent::Track(target)).is_empty() {
            true => place(Parent::Track(target), 0, DropShown::Line { row, below: true, depth: depth + 1 }),
            false => place(slot.parent, slot.index + 1, DropShown::Line { row, below: true, depth }),
        }
    }

    /// Follows a header drag: once it has moved, the drop is worked out afresh.
    pub(super) fn drag_header(&mut self, p: Pos2, lanes: Rect, rows: &[(TrackId, usize)]) {
        let Press::Header { track, at, moved, .. } = &self.press else { return };
        if !*moved && (p - *at).length() < 4.0 {
            return;
        }
        let track = *track;
        self.does(Kind::Drag);
        let found = self.header_drop(lanes, p, rows, &self.dragged_tracks(track));
        if let Press::Header { moved, drop, .. } = &mut self.press {
            (*moved, *drop) = (true, found);
        }
    }

    /// Whether `p` is in the name being edited; none when no name is.
    fn in_rename(&self, f: &Frame, p: Pos2) -> Option<bool> {
        let rename = self.rename.as_ref()?;
        if rename.control.is_some() || rename.drum.is_some() {
            return Some(false);
        }
        if let Some(lane) = rename.lane {
            return self.take_name_rect(f.lanes, lane).map(|r| r.contains(p));
        }
        let row = f.rows.iter().position(|r| r.0 == rename.track)?;
        Some(self.name_rect(f.lanes, row).contains(p))
    }

    /// A press outside the name being edited commits it; one inside belongs to the text.
    /// Whether the press is still the timeline's.
    pub(super) fn press_rename(&mut self, f: &Frame) -> bool {
        match (f.pressed && self.rename.is_some(), f.over) {
            (true, Some(p)) if self.in_rename(f, p) == Some(true) => {
                self.press_on(headers::NAME_FIELD);
                false
            }
            (true, _) => {
                self.finish_rename(true);
                f.pressed
            }
            _ => f.pressed,
        }
    }

    /// A press on the lower edge of a track's header, unless a name is being edited.
    pub(super) fn press_track_grip(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(track) = self.grip_at(f.lanes, p).filter(|_| self.rename.is_none()) else { return false };
        self.press_grip(track, p, f.now);
        true
    }

    /// A press on a folder's triangle folds or unfolds it.
    pub(super) fn press_folder(&mut self, f: &Frame, p: Pos2) -> bool {
        let Some(folder) = self.disclosure_at(f.lanes, p, &f.rows) else { return false };
        self.did(headers::TRIANGLE, Kind::Click);
        self.act("track.toggle_folded", json!({ "track": folder.to_string() }));
        true
    }

    /// A press left of the lanes: on a take's row header, or on a track's.
    pub(super) fn press_headers(&mut self, f: &Frame, p: Pos2) -> bool {
        if !(p.x < f.lanes.left() && p.y >= f.lanes.top()) {
            return false;
        }
        if !self.press_take_header(p, f.lanes, f.now) {
            self.press_track_header(f, p);
        }
        true
    }

    /// A press on a track's header: its buttons, its input, and the selection of tracks;
    /// a plain press elsewhere on it grabs it for a drag.
    fn press_track_header(&mut self, f: &Frame, p: Pos2) {
        let (lanes, rows, mods) = (f.lanes, &f.rows, f.mods);
        let row = f.track_at(self, p).and_then(|track| rows.iter().position(|r| r.0 == track));
        let Some((row, head)) = row.and_then(|row| Some((row, self.header_at(lanes, row)?))) else {
            if self.row_at_y(lanes, p.y) >= rows.len() {
                self.press_on(headers::BELOW);
            }
            return self.click_below(f, p);
        };
        let track = head.track;
        self.press_on(head.place_at(p));
        // The pan, the level and its clip mark are their own whatever is held: ⇧ makes a
        // drag finer, as on the strip. Inside a frozen folder they are in its files and do
        // not answer: the status line says where to unfreeze.
        let mix = head.pan.is_some_and(|r| r.contains(p)) || (head.level.contains(p) && !head.clip.contains(p));
        if let Some(why) = self.frozen_with(track).filter(|_| mix) {
            self.message = why;
            return;
        }
        if head.pan.is_some_and(|r| r.contains(p)) {
            return self.press_pan(track, p, f.now, None);
        }
        if head.clip.contains(p) {
            self.does(Kind::Click);
            self.clipped.remove(&track);
            return;
        }
        if head.level.contains(p) {
            return self.press_pan(track, p, f.now, Some(&head));
        }
        // The monitor is its own track's whatever is held, and selects nothing, as R: a
        // track armed only by being selected would be disarmed by selecting another.
        if head.monitor.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            let on = self.session.project().track(track).is_some_and(|t| !t.props.monitor);
            return self.act(MONITORS, json!({ "tracks": track.to_string(), "on": on }));
        }
        // M, S and R switch at the press, and a swipe carries the state over others of their
        // kind. ⌘ on S solos the track alone; on M and R it is a plain press (⇧ selects).
        let [mute, solo] = head.buttons.map(Some);
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(p));
        if on(solo) && mods.command && !mods.shift {
            self.does(Kind::Click);
            return self.act("track.solo_alone", json!({ "track": track.to_string() }));
        }
        if !mods.shift {
            let switch = [mute, solo, head.arm].into_iter().zip(SWITCHES.iter().copied());
            if let Some((_, action)) = switch.into_iter().find(|(r, _)| on(*r)) {
                self.does(Kind::Click);
                return self.press_switch(track, action, p);
            }
        }
        // The buttons, by the action each runs.
        let buttons = [
            (head.freeze, "track.toggle_freeze"),
            (head.instrument, "track.open_instrument"),
            (head.fx_dot, CHAIN),
            (head.fx, FX_LIST),
            (head.as_one, "track.toggle_edit_as_one"),
            (mute, "track.toggle_mute"),
            (solo, "track.toggle_solo"),
            (head.arm, "track.toggle_arm"),
            (head.auto_rows, "automation.toggle"),
            (head.automation, "automation.set_mode"),
            (head.io, IO_LIST),
            (head.more.map(|(r, _)| r), MORE_LINES),
        ];
        let button = buttons.iter().find(|(r, _)| r.is_some_and(|r| r.contains(p))).map(|(_, action)| *action);
        let on_input = head.input.is_some_and(|r| r.contains(p));
        let selected = self.session.view().selection.tracks.contains(&track);
        // A plain press on a header that is not a button grabs it for a drag.
        let grab = !mods.command && !mods.shift && button.is_none() && !on_input;
        // What is not grabbed acts here, at the press; what is, when it is let go.
        if !grab {
            self.does(Kind::Click);
        }
        if mods.command {
            let tracks = &mut self.session.view_mut().selection.tracks;
            if !tracks.remove(&track) {
                tracks.insert(track);
            }
            self.track_anchor = Some(track);
        } else if mods.shift {
            // From the track last clicked to this one, added to what is selected.
            let from = self.track_anchor.and_then(|a| rows.iter().position(|r| r.0 == a)).unwrap_or(row);
            let range = rows[from.min(row)..=from.max(row)].iter().map(|r| r.0);
            self.session.view_mut().selection.tracks.extend(range);
        } else if !selected || (button.is_none() && !grab) {
            // A button works on all selected tracks when its track is one of them.
            self.session.view_mut().selection.tracks = [track].into();
            self.track_anchor = Some(track);
        }
        let plain = !mods.command && !mods.shift;
        match button {
            // Freezing is a command: it renders before it acts.
            Some("track.toggle_freeze") if plain => self.run_command("track.toggle_freeze", Value::Null),
            // Its own track's, whatever else is selected: one window opens.
            Some("track.open_instrument") if plain => {
                self.run_command("track.open_instrument", json!({ "track": track.to_string() }))
            }
            Some(FX_LIST) if plain => self.toggle_fx_list(track, head.fx.unwrap_or(Rect::NOTHING)),
            // Its own track's chain. A frozen track plays its rendered audio: nothing to switch.
            Some(CHAIN) if plain => {
                let live = self.frozen_in(track).is_none();
                if live && self.session.project().track(track).is_some_and(|t| t.props.freeze.is_none()) {
                    self.act(CHAIN, json!({ "track": track.to_string() }));
                }
            }
            Some(IO_LIST) if plain => self.toggle_io_list(track, head.io.unwrap_or(Rect::NOTHING)),
            // The view's, as a drag of the lower edge: its own row, tall enough for every line.
            Some(MORE_LINES) if plain => {
                self.track_scale.insert(track, head.full_h.max(self.height_of(track)) / self.track_h);
            }
            // Its own track's rows, whatever else is selected.
            Some("automation.toggle") if plain => self.act("automation.toggle", json!({ "track": track.to_string() })),
            Some("automation.set_mode") if plain => {
                let mode = self.session.project().track(track).map_or(AutoMode::Read, |t| t.automation.mode.next());
                self.act("automation.set_mode", json!({ "mode": mode.name() }));
            }
            Some(action) if plain => self.act(action, Value::Null),
            None if plain && on_input => {
                let input = head.input.unwrap_or(Rect::NOTHING);
                self.open_input_menu(track, pos2(input.left(), input.bottom() + 1.0));
            }
            _ => {}
        }
        if grab {
            let name = plain && button.is_none() && head.name.contains(p);
            self.press = Press::Header { track, at: p, moved: false, drop: None, name };
        }
    }

    /// A press on M, S or R of `track`: M and S work on the selected tracks when it is one
    /// of them (else it is selected alone first), R on its own track and selects nothing.
    /// All of them get the opposite of what they all have, as a toggle does.
    fn press_switch(&mut self, track: TrackId, action: &'static str, at: Pos2) {
        let swipe = self.switch_pressed(track, action, at);
        self.preview_swipe(&swipe);
        self.press = Press::Switch(swipe);
    }

    /// What a press on M, S or R of `track` (by the action that sets it) switches, and to
    /// what; a header's and a strip's alike.
    pub(crate) fn switch_pressed(&mut self, track: TrackId, action: &'static str, at: Pos2) -> Swipe {
        let selection = &self.session.view().selection.tracks;
        let tracks: Vec<TrackId> = match action {
            "track.set_arm" => vec![track],
            _ if selection.contains(&track) => selection.iter().copied().collect(),
            _ => {
                self.session.view_mut().selection.tracks = [track].into();
                self.track_anchor = Some(track);
                vec![track]
            }
        };
        let all_on = tracks.iter().filter_map(|id| self.session.project().track(*id)).all(|t| switch_of(t, action));
        Swipe { action, on: !all_on, tracks, last: at }
    }

    /// The swipe as it stands, as a preview: one undo step when let go.
    pub(crate) fn preview_swipe(&mut self, swipe: &Swipe) {
        let ids: Vec<String> = swipe.tracks.iter().map(TrackId::to_string).collect();
        self.preview(swipe.action, json!({ "on": swipe.on, "tracks": ids.join(" ") }));
    }

    /// A swipe from M, S or R over the same button of other headers: each it passes takes
    /// the state of the first.
    pub(super) fn drag_switch(&mut self, f: &Frame, p: Pos2) {
        let Press::Switch(swipe) = &mut self.press else { return };
        let (action, path) = (swipe.action, swipe.path_to(p));
        // Every point of the way since the last frame: a quick swipe skips no row.
        let passed: Vec<TrackId> = path.into_iter().filter_map(|p| self.switch_at(f, p, action)).collect();
        let Press::Switch(swipe) = &mut self.press else { return };
        if passed.into_iter().fold(false, |new, track| swipe.passes(track) | new) {
            let swipe = swipe.clone();
            self.does(Kind::Drag);
            self.preview_swipe(&swipe);
        }
    }

    /// The track whose button for `action` is under `p`; a click track has no R.
    fn switch_at(&self, f: &Frame, p: Pos2, action: &str) -> Option<TrackId> {
        if p.x >= f.lanes.left() || p.y < f.lanes.top() {
            return None;
        }
        let row = f.track_at(self, p).and_then(|track| f.rows.iter().position(|r| r.0 == track))?;
        let head = self.header_at(f.lanes, row)?;
        let [mute, solo] = head.buttons.map(Some);
        let button = match action {
            "track.set_mute" => mute,
            "track.set_solo" => solo,
            _ => head.arm,
        };
        let no_arm = self.session.project().track(head.track).is_some_and(|t| !crate::app::can_arm(t));
        (button.is_some_and(|r| r.contains(p)) && !(action == "track.set_arm" && no_arm)).then_some(head.track)
    }

    /// The track whose header's pan is under `p`.
    pub(super) fn pan_at(&self, f: &Frame, p: Pos2) -> Option<TrackId> {
        if p.x >= f.lanes.left() || p.y < f.lanes.top() {
            return None;
        }
        let row = f.track_at(self, p).and_then(|track| f.rows.iter().position(|r| r.0 == track))?;
        self.header_at(f.lanes, row).filter(|h| h.pan.is_some_and(|r| r.contains(p))).map(|h| h.track)
    }

    /// The track whose io button is under `p`.
    pub(super) fn io_at(&self, f: &Frame, p: Pos2) -> Option<TrackId> {
        if p.x >= f.lanes.left() || p.y < f.lanes.top() {
            return None;
        }
        let row = f.track_at(self, p).and_then(|track| f.rows.iter().position(|r| r.0 == track))?;
        self.header_at(f.lanes, row).filter(|h| h.io.is_some_and(|r| r.contains(p))).map(|h| h.track)
    }

    /// The headers to outline: where the name under the pointer in the io list goes; else
    /// what the track whose io button is pointed at sends to, and what sends to it, by
    /// sends that are on.
    pub(crate) fn routing(&self) -> Vec<(TrackId, Routed)> {
        if let Some(to) = self.io_list_aim() {
            return vec![(to, Routed::To)];
        }
        let Some(track) = self.io_pointed.and_then(|id| self.session.project().track(id)) else { return Vec::new() };
        let to = track.props.sends.iter().filter(|send| !send.mute).map(|send| (send.to, Routed::To));
        let from = self.senders_to(track.id).into_iter().filter(|id| *id != track.id).map(|id| (id, Routed::From));
        to.chain(from).collect()
    }

    /// The header whose level block is under `p`.
    pub(super) fn level_at(&self, f: &Frame, p: Pos2) -> Option<HeaderLayout> {
        if p.x >= f.lanes.left() || p.y < f.lanes.top() {
            return None;
        }
        let row = f.track_at(self, p).and_then(|track| f.rows.iter().position(|r| r.0 == track))?;
        self.header_at(f.lanes, row).filter(|h| h.level.contains(p))
    }

    /// The pan works on `track` alone, as the mixer's does: several tracks dragged to one
    /// place would undo what they were panned apart for.
    fn pan_only(&mut self, track: TrackId) {
        self.only_track(track);
    }

    /// Makes `track` the selection: what an action of the selected tracks then works on.
    pub(crate) fn only_track(&mut self, track: TrackId) {
        self.session.view_mut().selection.tracks = [track].into();
        self.track_anchor = Some(track);
    }

    /// A press on a header's pan, or on the level block of `level`: a second one soon after
    /// the first centres it or puts the volume back to 0 dB, as on the mixer strip; else a
    /// drag begins from where it stands, or where its automation has it.
    fn press_pan(&mut self, track: TrackId, p: Pos2, now: f64, level: Option<&HeaderLayout>) {
        let gain = level.is_some();
        let (owner, target) = (AutoOwner::Track(track), if gain { AutoTarget::Gain } else { AutoTarget::Pan });
        if self.pan_click.second((track, gain), now) {
            self.does(Kind::Double);
            self.pan_only(track);
            if !self.automate_once(owner, &target, 0.0) {
                match gain {
                    true => self.act("track.set_gain", json!({ "db": 0.0 })),
                    false => self.act("track.set_pan", json!({ "pan": 0.0 })),
                }
            }
        } else {
            let orig = self.shown_value(owner, &target).unwrap_or(0.0);
            // The whole law over the block's width, or up the thin meter's height.
            let gain = level.map(|head| match head.thin() {
                true => LevelDrag { span: head.level.height().max(level::LEAST_RISE), up: true },
                false => LevelDrag { span: head.level.width().max(level::LEAST_SPAN), up: false },
            });
            self.press = Press::Pan { track, at: p, orig, gain };
        }
    }

    /// Follows a drag of a header's pan or level: one undo step, finer while ⇧ is held,
    /// written to its lane in a pass or kept where its automation has it (X-7).
    pub(super) fn drag_pan(&mut self, p: Pos2, fine: bool) {
        let Press::Pan { track, at, orig, gain } = self.press else { return };
        let d = self.finer.moved(p, fine, crate::finer::FINE);
        if (p - at).length() > 2.0 {
            // A press that has become a drag is not the first of a double click.
            self.pan_click.forget();
        }
        // Back where it was pressed is no edit: a click leaves no undo step.
        if d == eframe::egui::Vec2::ZERO && !self.session.previewing() {
            return;
        }
        self.does_live(Kind::Drag, SHIFT);
        self.pan_only(track);
        let owner = AutoOwner::Track(track);
        if let Some(LevelDrag { span, up }) = gain {
            // Right is louder on the block, up on the thin meter.
            let db = level::dragged(orig, if up { -d.y } else { d.x }, span);
            if !self.automate(owner, &AutoTarget::Gain, db) {
                self.preview("track.set_gain", json!({ "db": db }));
            }
            return;
        }
        // Up or right turns it right, as a knob does in Logic and Cubase.
        let pan = kit::knob::dragged(orig, d);
        if !self.automate(owner, &AutoTarget::Pan, pan) {
            self.preview("track.set_pan", json!({ "pan": pan }));
        }
    }

    /// The pan's knob, lit from the top to where the track stands, or where its automation
    /// has it.
    fn draw_pan(&self, d: &Paint, head_clip: &egui::Painter, layout: &HeaderLayout, track: &moody_model::Track) {
        let Some(pan) = layout.pan else { return };
        let held = matches!(self.press, Press::Pan { track: id, gain: None, .. } if id == track.id);
        let pointed = matches!(self.press, Press::None) && d.f.over.is_some_and(|p| pan.contains(p));
        let state = match (held, pointed) {
            (true, _) => kit::State::Press,
            (false, true) => kit::State::Hover,
            _ => kit::State::Rest,
        };
        let at = self.shown_value(AutoOwner::Track(track.id), &AutoTarget::Pan).unwrap_or(track.props.pan);
        kit::knob::pan(head_clip, &self.theme, pan, kit::knob::Knob::Header, at as f32, state, false);
        // Its position where the level's value shows: beside the knob it would push M, S
        // and R out of their columns.
        if let (Some(value), true) = (layout.value, held || pointed) {
            let ink = if held { self.theme.text } else { self.theme.dim };
            let font = FontId::monospace(level::VALUE_FONT);
            head_clip.text(value.right_top(), egui::Align2::RIGHT_TOP, kit::knob::pan_text(at as f32), font, ink);
        }
    }

    /// The level block: the track's meter, its volume where the fader stands or where its
    /// automation has it, and the volume in figures under it while it is pointed at or held.
    fn draw_level(&self, d: &Paint, head_clip: &egui::Painter, layout: &HeaderLayout, track: &moody_model::Track) {
        let held = matches!(self.press, Press::Pan { track: id, gain: Some(_), .. } if id == track.id);
        let pointed = matches!(self.press, Press::None) && d.f.over.is_some_and(|p| layout.level.contains(p));
        let state = match (held, pointed) {
            (true, _) => kit::State::Press,
            (false, true) => kit::State::Hover,
            _ => kit::State::Rest,
        };
        let volume = self.shown_value(AutoOwner::Track(track.id), &AutoTarget::Gain).unwrap_or(track.props.gain_db);
        // A rail a channel of the track's format, whatever the meter reads: an armed track's
        // one input shows on both rails of a stereo track.
        let (now, hold) = self.meter(track.id).map_or(([crate::meter::FLOOR; 2], [crate::meter::FLOOR; 2]), |m| (m.db, m.hold));
        let rails = level::Rails::of(track.props.format.is_stereo());
        let shown = level::Level { now, hold, rails, clip: self.clipped.contains(&track.id), volume };
        level::draw(head_clip, &self.theme, layout.level, &shown, state);
        if let (Some(value), true) = (layout.value, held || pointed) {
            level::value(head_clip, &self.theme, value.right_top(), volume, held);
        }
    }

    /// A click on a header, let go without a drag: it selects just that track, and a
    /// second click on the name soon after the first edits it.
    pub(super) fn click_header(&mut self, track: TrackId, name: bool, now: f64) {
        self.does(Kind::Click);
        self.session.view_mut().selection.tracks = [track].into();
        self.track_anchor = Some(track);
        // A second click on the name soon after the first edits it. Clicks are
        // counted at the release, so that a click and then a drag is no rename.
        match self.header_click.take() {
            Some((last, at)) if name && last == track && now - at < 0.5 => {
                self.does(Kind::Double);
                let text = self.session.project().track(track).map(|t| t.props.name.clone());
                self.rename =
                    text.map(|text| Rename { track, text: TextField::selected(text), lane: None, control: None, drum: None });
            }
            _ if name => self.header_click = Some((track, now)),
            _ => {}
        }
    }

    /// Lets go of dragged headers where `drop` says.
    pub(super) fn drop_headers(&mut self, drop: HeaderDrop) {
        self.header_click = None;
        let parent = drop.parent.map(|id| id.to_string()).unwrap_or_default();
        self.act("track.move_to", json!({ "parent": parent, "index": drop.index }));
    }

    /// A track's header: its background, colour, fold triangle, name, M S R, the pan, the
    /// level and the lines of buttons.
    pub(super) fn draw_header(&self, d: &Paint, t: &TrackRow, layout: &HeaderLayout) {
        let (rect, lanes) = (d.f.rect, d.f.lanes);
        let (track, props, (y0, y1)) = (t.track, &t.track.props, (t.y0, t.y1));
        let track_selected = self.session.view().selection.tracks.contains(&track.id);
        // A selected header is a cool blue, not the grey of a selected line of a list; a
        // folder's is a step lighter than a track's, so that the tree is read in the grounds.
        let head = match (track_selected, track.children.is_empty()) {
            (true, _) => self.theme.header_selected,
            (false, false) => self.theme.header_folder,
            (false, true) => self.theme.panel,
        };
        let ground = Rect::from_min_max(pos2(rect.left(), y0), pos2(lanes.left() - 1.0, y1 - 1.0));
        d.head_clip.rect_filled(ground, 0.0, head);
        // The line under the row, or the window's ground would show there, near black.
        d.head_clip.rect_filled(
            Rect::from_min_max(pos2(rect.left(), y1 - 1.0), pos2(lanes.left() - 1.0, y1)),
            0.0,
            self.theme.line,
        );
        // A line of the History window under the pointer lights the tracks it touched.
        if self.history_shown() && self.history.lit.contains(&track.id) {
            d.head_clip.rect_stroke(ground, 0.0, egui::Stroke::new(1.5, self.theme.accent), egui::StrokeKind::Inside);
        }
        // What the io button under the pointer, or a name in the io list, is connected to.
        if let Some((_, way)) = self.routing().iter().find(|(id, _)| *id == track.id) {
            let ink = match way {
                Routed::To => self.theme.accent,
                Routed::From => self.theme.meter,
            };
            d.head_clip.rect_stroke(ground, 0.0, egui::Stroke::new(2.0, ink), egui::StrokeKind::Inside);
        }
        // At the header's edge, square and the row's full height, as the header's background.
        let x = bar_x(rect.left(), t.depth);
        d.head_clip.rect_filled(
            Rect::from_min_max(pos2(x, y0), pos2(x + BAR_W, y1 - 1.0)),
            0.0,
            tint(t.colour, 1.0, self.theme.bg),
        );
        self.draw_group_mark(&d.head_clip, rect.left(), track.id, t.depth, (y0, y1));
        // The controls keep to their row: a low one cuts its lines off, and never draws
        // them over the row below.
        let head_clip = &d.head_clip.with_clip_rect(ground.intersect(d.head_clip.clip_rect()));
        if !track.children.is_empty() {
            let open = !self.session.view().folded.contains(&track.id);
            button::disclosure(head_clip, layout.triangle.center(), open, self.theme.dim);
        }
        if let Some(r) = layout.freeze {
            let pointer = d.f.hover.filter(|_| matches!(self.press, Press::None));
            self.draw_freeze_button(head_clip, r, track.id, State::at(r, pointer, d.f.down));
        }
        self.draw_header_name(head_clip, t, layout.name);
        // The pointer lifts a button only while nothing is held: not in passing with a drag.
        let pointer = d.f.hover.filter(|_| matches!(self.press, Press::None));
        let states = [("M", props.mute, self.theme.mute_fill), ("S", props.solo, self.theme.solo_fill)];
        let arm = layout.arm.map(|r| (r, ("R", props.armed, self.theme.arm_fill)));
        for (letter, (label, on, lit)) in layout.buttons.into_iter().zip(states).chain(arm) {
            let look = self.theme.letter_button(State::at(letter, pointer, d.f.down), on.then_some(lit));
            button::letter(head_clip, letter, label, look);
        }
        self.draw_pan(d, head_clip, layout, track);
        self.draw_level(d, head_clip, layout, track);
        // The lines of buttons: faint at rest, dim on a row that is selected or pointed at.
        let row_lit = track_selected || pointer.is_some_and(|p| ground.contains(p));
        let state = |r: Rect| State::at(r, pointer, d.f.down);
        let look = |r: Rect, on: bool| self.theme.head_button(state(r), on, row_lit);
        // What a group's own button adds to the group's ground: nothing at rest.
        let within = |r: Rect, on: bool, group: Look| match (on, state(r)) {
            (false, State::Rest | State::NotNow) => Look::new(egui::Color32::TRANSPARENT, group.ink),
            (on, state) => self.theme.head_button(state, on, row_lit),
        };
        if let Some(r) = layout.fx {
            // A unit for each fx that runs, up to three; dark while none does, and while
            // the track is frozen and plays its rendered audio instead.
            let runs = props.fx.iter().filter(|slot| !slot.bypass).count();
            let chain = chain_of(props, self.frozen_in(track.id).is_some());
            // The rack and its dot rest on one ground, lifted whole by the pointer on the dot.
            let on_dot = layout.fx_dot.is_some_and(|dot| state(dot) != State::Rest) && chain != button::Chain::Frozen;
            let group = self.theme.head_group(on_dot);
            button::head_ground(head_clip, layout.fx_dot.map_or(r, |dot| r.union(dot)), group);
            let look = within(r, self.fx_list_of() == Some(track.id), group);
            // Dim, border and all, while nothing of it is heard.
            let asleep = chain != button::Chain::On || (runs == 0 && !props.fx.is_empty());
            let ink = if asleep { self.theme.faint.gamma_multiply(0.45) } else { look.ink };
            button::head_ground(head_clip, r, look);
            kit::icon::fx_rack(head_clip, r.center(), ink, if chain == button::Chain::On { runs.min(3) } else { 0 });
            if let Some(dot) = layout.fx_dot {
                button::chain_dot(head_clip, &self.theme, dot, chain, state(dot));
            }
        }
        if let Some(r) = layout.io {
            // In above and out below: the upper green while the track gets a send, else red
            // while it is armed and its input is live; the lower amber while it sends.
            let project = self.session.project();
            let sends = props.sends.iter().any(|send| !send.mute);
            let gets =
                project.tracks_flat().iter().any(|(other, _)| other.props.sends.iter().any(|s| s.to == track.id && !s.mute));
            let live = props.armed && crate::app::can_arm(track);
            // On a ground of its own, dim, on every row: what it says is read at rest.
            let group = self.theme.head_group(false);
            button::head_ground(head_clip, r, group);
            let look = within(r, self.io_list_of() == Some(track.id), group);
            let rest = look.ink;
            let input = if gets {
                self.theme.meter
            } else if live {
                self.theme.armed
            } else {
                rest
            };
            button::head_ground(head_clip, r, look);
            kit::icon::io(head_clip, r.center(), input, if sends { self.theme.accent } else { rest });
        }
        if let Some(r) = layout.input {
            let open = self.input_menu.as_ref().is_some_and(|m| m.track == track.id);
            let state = if open { State::Press } else { state(r) };
            button::head_input(head_clip, &self.theme, r, &self.input_shown(track), state);
        }
        if let Some(r) = layout.monitor {
            let look = if props.monitor { self.theme.head_lit(state(r), self.theme.accent) } else { look(r, false) };
            button::head_icon(head_clip, r, HeadIcon::Mon, look);
        }
        if let Some(r) = layout.instrument {
            button::head_icon(head_clip, r, HeadIcon::Inst, look(r, self.instrument_open(track.id)));
        }
        if let Some(r) = layout.auto_rows {
            // The icon and the mode word are one thing, lit together while the track's
            // rows show: its own, whatever the others'.
            let shown = self.session.view().auto_shown.contains(&track.id);
            // With rows, the icon and the mode are a group on one ground, lifted whole by the
            // pointer on the mode; without, the icon is a button as the others.
            let mut icon = match layout.automation {
                Some(word) => {
                    let group = self.theme.head_group(state(word) != State::Rest);
                    button::head_ground(head_clip, r.union(word), group);
                    // Quiet while it reads, lit while it may write, struck through while off.
                    let now = track.automation.mode;
                    let ink = if matches!(now, AutoMode::Touch | AutoMode::Latch) { self.theme.accent } else { group.ink };
                    let look = Look::new(egui::Color32::TRANSPARENT, ink);
                    button::head_word(head_clip, word, now.name(), look, now == AutoMode::Off);
                    within(r, false, group)
                }
                None => look(r, shown),
            };
            // What is open under the row is said in the accent.
            if shown {
                icon.ink = self.theme.accent;
            }
            button::head_icon(head_clip, r, HeadIcon::Auto, icon);
        }
        if let Some(r) = layout.takes {
            let shown = self.session.view().takes_shown.contains(&track.id);
            let mut look = look(r, shown);
            if shown {
                look.ink = self.theme.accent;
            }
            button::head_icon(head_clip, r, HeadIcon::Lanes, look);
        }
        if let Some(r) = layout.as_one {
            self.draw_as_one(head_clip, r, track, look(r, false));
        }
        if let Some((r, n)) = layout.more {
            button::head_more(head_clip, &self.theme, r, n, state(r));
        }
        // A press on M, S or R keeps the tip up; a swipe from it is a drag, which hides it.
        if matches!(self.press, Press::None | Press::Switch(_)) {
            self.header_tips(&d.f.pointer, track, layout);
        }
    }

    /// Every button of the header names itself after a rest, with its key and action.
    fn header_tips(&self, pointer: &Pointer, track: &moody_model::Track, layout: &HeaderLayout) {
        // A button whose list is open says nothing: its tip would lie over the list.
        let shut = |open: Option<TrackId>| open != Some(track.id);
        if let Some(rect) = layout.io.filter(|_| shut(self.io_list_of())) {
            self.tip(pointer, rect, "Io: its input, its sends and where it plays to", "");
        }
        let [mute, solo] = layout.buttons.map(Some);
        let named = [
            (mute, "track.toggle_mute"),
            (solo, "track.toggle_solo"),
            (layout.arm, "track.toggle_arm"),
            (layout.as_one, "track.toggle_edit_as_one"),
            (layout.monitor, "track.toggle_monitor"),
        ];
        for (rect, action) in named {
            if let Some(rect) = rect {
                self.tip_of(pointer, rect, action);
            }
        }
        if let Some(rect) = layout.takes {
            // T opens folders too, so it is another action's.
            self.tip_or_key_of(pointer, rect, "lanes.toggle", "track.toggle_open");
        }
        let inside = self.frozen_in(track.id);
        if let Some(rect) = layout.freeze {
            // What a press does to this track, as it stands.
            let folder = !track.children.is_empty();
            let says = match (self.freeze_state(track.id), folder) {
                (crate::freeze::FreezeState::Freezing(_), _) => "Freezing: click to stop".to_string(),
                (crate::freeze::FreezeState::Thawed(why), _) => {
                    format!("Frozen, but it plays live ({why}). Click to freeze it again")
                }
                (crate::freeze::FreezeState::Frozen, true) => {
                    "Frozen: the folder's whole sub-mix plays as rendered audio. Click to unfreeze".into()
                }
                (crate::freeze::FreezeState::Frozen, false) => {
                    "Frozen: the chain is rendered to audio and its fx are off. Click to unfreeze".into()
                }
                _ => "Rendering in place: click to stop".to_string(),
            };
            self.tip(pointer, rect, says, "track.toggle_freeze");
        }
        if let Some(above) = &inside {
            // Its fader and pan are in the folder's files.
            let says = format!("Frozen with {above}: unfreeze it there");
            self.tip(pointer, layout.level, says.clone(), "");
            if let Some(rect) = layout.pan {
                self.tip(pointer, rect, says, "");
            }
        }
        if let Some(rect) = layout.auto_rows {
            // Its own track's: the key shows and hides every track's.
            let shown = self.session.view().auto_shown.contains(&track.id);
            let n = track.automation.lanes.len();
            self.tip(pointer, rect, format!("{} its automation rows ({n})", if shown { "Hide" } else { "Show" }), "");
        }
        if let Some(rect) = layout.instrument {
            let name = self.instrument_of(track.id).and_then(|fx| crate::mixer::fx_title(self, fx));
            self.tip(pointer, rect, name.unwrap_or_else(|| "Instrument".into()), "track.open_instrument");
        }
        if let Some(rect) = layout.fx.filter(|_| shut(self.fx_list_of())) {
            // The rack lights a bar for each of the first three; the tip counts them all.
            let name = match track.props.fx.len() {
                0 => "No fx: add one".to_string(),
                n => format!("{n} fx: open the chain"),
            };
            self.tip(pointer, rect, name, "");
        }
        if let Some(rect) = layout.fx_dot {
            let chain = chain_of(&track.props, inside.is_some());
            let says = match (chain, &inside) {
                (button::Chain::Frozen, Some(above)) => {
                    format!("Frozen with {above}: the chain plays as rendered audio. Unfreeze it there")
                }
                (button::Chain::Frozen, None) => "Frozen: the chain plays as rendered audio. Unfreeze to switch it".into(),
                (button::Chain::Bypassed, _) => "Switch the chain back on".to_string(),
                (button::Chain::On, _) => "Bypass the whole chain".to_string(),
            };
            self.tip(pointer, rect, says, if chain == button::Chain::Frozen { "" } else { CHAIN });
        }
        if let Some(rect) = layout.input.filter(|_| shut(self.input_menu.as_ref().map(|m| m.track))) {
            self.tip(pointer, rect, "Input: choose another", "");
        }
        if let Some((rect, n)) = layout.more {
            self.tip(pointer, rect, format!("{n} more: make the row taller"), "");
        }
        if let Some(rect) = layout.automation {
            let next = track.automation.mode.next().name();
            self.tip(pointer, rect, format!("Automation {}: next {next}", track.automation.mode.name()), "automation.set_mode");
        }
    }

    /// A track's edit group (D-7), faint so that it does not read as a colour bar. In a
    /// folder edited as one, the folder's own bar runs on down the edge of its tracks, as the
    /// switch on its header is what made them one. A group made by hand is a line in the
    /// group's own colour just right of each track's bar. Either is unbroken from row to row,
    /// and hollow while groups are suspended.
    pub(super) fn draw_group_mark(
        &self,
        head_clip: &egui::Painter,
        left: f32,
        track: TrackId,
        depth: usize,
        (y0, y1): (f32, f32),
    ) {
        let Some((group, n)) = self.session.group_of(track) else { return };
        let flat = self.session.project().tracks_flat();
        let folder = group.folder.and_then(|id| flat.iter().find(|(f, _)| f.id == id));
        let (x, w, colour) = match folder {
            Some((folder, depth)) => (bar_x(left, *depth), BAR_W, tint(self.track_colour(&flat, folder), 1.0, self.theme.bg)),
            None => (bar_x(left, depth) + BAR_W + 1.0, 3.0, self.group_colour(n)),
        };
        let faint = colour.gamma_multiply(0.4);
        // From the line above the row, so that it joins the bar or the line of the row above.
        let mark = Rect::from_min_max(pos2(x, y0 - 1.0), pos2(x + w, y1 - 1.0));
        if self.session.view().groups_suspended {
            head_clip.rect_stroke(mark.shrink2(egui::vec2(0.0, 2.0)), 1.0, Stroke::new(1.0, faint), egui::StrokeKind::Inside);
        } else {
            head_clip.rect_filled(mark, 0.0, faint);
        }
    }

    /// The colour of the `n`th edit group, of those made by hand: of its line.
    fn group_colour(&self, n: usize) -> egui::Color32 {
        let palette = &self.theme.tracks;
        tint(palette[(n * 3 + 1) % palette.len().max(1)], 1.0, self.theme.bg)
    }

    /// A folder's switch for editing its tracks as one: four blocks. Lit in the folder's
    /// colour, of the bar that runs on down its tracks, so the two are seen to belong
    /// together; hollow, as the bar is, while groups are suspended; `off` when it is.
    fn draw_as_one(&self, head_clip: &egui::Painter, button: Rect, folder: &moody_model::Track, off: Look) {
        let on = folder.props.edit_as_one;
        let suspended = self.session.view().groups_suspended;
        let lit = tint(self.track_colour(&self.session.project().tracks_flat(), folder), 1.0, self.theme.bg);
        let look = match (on, suspended) {
            (true, false) => Look::new(lit, self.theme.panel),
            (true, true) => Look::new(egui::Color32::TRANSPARENT, lit),
            (false, _) => off,
        };
        button::head_icon(head_clip, button, HeadIcon::Group, look);
        if on && suspended {
            button::edge(head_clip, button, button::HEAD_R, lit);
        }
    }

    /// The track's name in `name`, or the field it is being edited in.
    fn draw_header_name(&self, head_clip: &egui::Painter, t: &TrackRow, name: Rect) {
        let props = &t.track.props;
        match self
            .rename
            .as_ref()
            .filter(|r| r.track == t.track.id && r.lane.is_none() && r.control.is_none() && r.drum.is_none())
        {
            Some(rename) => {
                let field = name;
                let at = pos2(field.left() + 4.0, field.center().y);
                crate::kit::value::typing(head_clip, &self.theme, field, &rename.text, at, crate::kit::font::bold(12.0));
            }
            None => {
                // A name too long for the room before the buttons ends in "…".
                let colour = if props.mute { self.theme.dim } else { self.theme.text };
                let mut job = egui::text::LayoutJob::simple_singleline(props.name.clone(), crate::kit::font::bold(12.0), colour);
                // With air before M, as the mock's name has.
                job.wrap = egui::text::TextWrapping::truncate_at_width((name.width() - 6.0).max(0.0));
                let galley = head_clip.layout_job(job);
                let at = pos2(name.left(), name.center().y - galley.size().y * 0.5);
                head_clip.galley(at, galley, colour);
            }
        }
    }

    /// The line or the lit header of the drop being aimed at, among the frame's `rows`.
    pub(super) fn draw_header_drop(&self, painter: &egui::Painter, lanes: Rect, rows: &[(TrackId, usize)]) {
        let Press::Header { drop: Some(drop), .. } = &self.press else { return };
        let left = lanes.left() - self.header_w;
        let painter = painter.with_clip_rect(Rect::from_min_max(pos2(left, lanes.top()), pos2(lanes.left(), lanes.bottom())));
        match drop.shown {
            DropShown::Onto(id) => {
                let Some(row) = rows.iter().position(|r| r.0 == id) else { return };
                let (y0, y1) = self.row_span(lanes, row);
                let r = Rect::from_min_max(pos2(left, y0), pos2(lanes.left() - 1.0, y1 - 1.0));
                painter.rect_filled(r, 0.0, self.theme.accent.gamma_multiply(0.25));
                painter.rect_stroke(r, 0.0, Stroke::new(2.0, self.theme.accent), egui::StrokeKind::Inside);
            }
            DropShown::Line { row, below, depth } => {
                let (y0, y1) = self.row_span(lanes, row);
                let y = if below { y1 - 1.0 } else { y0 };
                let from = indent(left, depth);
                painter.line_segment([pos2(from, y), pos2(lanes.left() - 1.0, y)], Stroke::new(2.0, self.theme.accent));
            }
        }
    }
}

impl App {
    /// The headers' right edge, lit from the ruler to the foot while the pointer is on it or
    /// it is dragged.
    pub(super) fn draw_header_edge(&self, painter: &egui::Painter, f: &Frame) {
        let held = matches!(self.press, Press::HeaderEdge { .. });
        let pointed = matches!(self.press, Press::None) && f.over.or(f.below).is_some_and(|p| self.edge_at(f.lanes, p));
        if !(held || pointed) {
            return;
        }
        let edge = Rect::from_min_max(pos2(f.lanes.left() - EDGE, f.rect.top()), pos2(f.lanes.left(), f.rect.bottom()));
        painter.rect_filled(edge, 0.0, self.theme.accent.gamma_multiply(0.45));
    }
}

/// How a drag of a level block goes: over `span` points for the whole of its law, sideways
/// or, on the thin meter, `up`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LevelDrag {
    pub span: f32,
    pub up: bool,
}

/// How the chain of a track with `props` stands: a frozen track's cannot be switched, nor
/// that of a track `inside` a frozen folder.
pub(crate) fn chain_of(props: &moody_model::TrackProps, inside: bool) -> button::Chain {
    match (props.freeze.is_some() || inside, props.fx_bypass && !props.fx.is_empty()) {
        (true, _) => button::Chain::Frozen,
        (false, true) => button::Chain::Bypassed,
        (false, false) => button::Chain::On,
    }
}

/// Whether `track` has the switch that `action` sets.
fn switch_of(track: &moody_model::Track, action: &str) -> bool {
    match action {
        "track.set_mute" => track.props.mute,
        "track.set_solo" => track.props.solo,
        _ => track.props.armed,
    }
}

/// What a press and a swipe over M, S and R run, on a header and a strip.
pub(crate) const SWITCHES: &[&str] = &["track.set_mute", "track.set_solo", "track.set_arm"];
/// What the monitor button of an armed track runs, to the opposite of what it shows.
pub(crate) const MONITORS: &str = "track.set_monitor";

/// A press on M, S or R and the swipe from it: `action` sets the switch, `on` is the state
/// every track passed gets, `tracks` what has it so far.
#[derive(Clone, Debug)]
pub(crate) struct Swipe {
    pub action: &'static str,
    pub on: bool,
    pub tracks: Vec<TrackId>,
    /// Where the pointer was in the frame before.
    pub last: Pos2,
}

impl Swipe {
    /// The way from the pointer's last place to `to`, a point every 2 points, and `to`
    /// made the last place.
    pub(crate) fn path_to(&mut self, to: Pos2) -> Vec<Pos2> {
        let from = std::mem::replace(&mut self.last, to);
        let steps = ((to - from).length() / 2.0).ceil().max(1.0) as usize;
        (1..=steps).map(|n| from + (to - from) * (n as f32 / steps as f32)).collect()
    }

    /// The swipe reaches `track`: whether that is news.
    pub(crate) fn passes(&mut self, track: TrackId) -> bool {
        let new = !self.tracks.contains(&track);
        if new {
            self.tracks.push(track);
        }
        new
    }
}
