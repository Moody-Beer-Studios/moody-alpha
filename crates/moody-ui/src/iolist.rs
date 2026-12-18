//! The list the io button of a track's header opens (Track Headers Compared, `#try`): what
//! the track is connected to, in one place, without the mixer. Top to bottom: its input,
//! which a click opens the choice of in place; the tracks it gets a send from; its sends,
//! each with a dot that switches it off, where it goes, a level block as the track's own
//! and a cross that removes it, and "Add a send", which lists what it can reach; and its
//! output, with the track's own level after it. Its heading is the track's name, and at
//! its right what its signal is: the format (mono, stereo) and the polarity.
//!
//! It hangs as the fx list does (`fxlist::Hung`): under its button until that is pressed
//! again, Escape, or a press beside it. A name under the pointer, a send's or the output's,
//! outlines the header it goes to (`App::routing`), as the io button itself does for all
//! of a track's routes.

use crate::app::{App, InputChoice};
use crate::fxlist::{CROSS, CROSS_INSET, Hung, PAD};
use crate::gestures::iolist as places;
use crate::gestures::{Kind, SHIFT};
use crate::kit::icon::HeadIcon;
use crate::kit::{self, State, button, level};
use crate::panel::DoubleClick;
use crate::pointer::{Part, Pointer};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, pos2, vec2};
use moody_model::{AutoOwner, AutoTarget, Parent, SendId, TrackId};
use serde_json::json;

const WIDTH: f32 = 280.0;
const ROW_H: f32 = 24.0;
/// A line of the choice of inputs and of the tracks a send can go to.
const PICK_H: f32 = 20.0;
/// The column of the words In, Gets, Sends and Out, and the room at the list's ends.
const LABEL: f32 = 44.0;
const SIDE: f32 = 10.0;
/// A send's dot, at the start of its line; the output's arrow begins there too.
const LEAD: f32 = 20.0;
/// A level block in the list: the mock's 96 points.
const LEVEL_W: f32 = 96.0;
/// Between the two buttons of the heading.
const TITLE_GAP: f32 = 3.0;
/// How much is left of them on a frozen track, where they do nothing.
const TITLE_OFF: f32 = 0.55;

/// A level block of the list: a send's, or the track's own.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Which {
    Send(SendId),
    Own,
}

/// A level block held since its press.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    which: Which,
    at: Pos2,
    orig: f64,
}

#[derive(Default)]
pub(crate) struct IoList {
    hung: Hung,
    /// The choice of inputs is open under the input's line.
    choosing: bool,
    /// The tracks a send can go to stand where "Add a send" was.
    adding: bool,
    held: Option<Held>,
    click: DoubleClick<Which>,
    /// The track the name under the pointer goes to.
    aim: Option<TrackId>,
}

/// A send's line.
#[derive(Clone, Debug, PartialEq)]
pub struct IoSendRow {
    pub send: SendId,
    pub to: TrackId,
    pub rect: Rect,
    /// The dot that switches it off.
    pub dot: Rect,
    /// Where it goes: under the pointer it outlines that track's header.
    pub name: Rect,
    pub level: Rect,
    /// The cross that removes it, drawn while the pointer is on the line.
    pub remove: Rect,
}

/// Where the parts of the open list are.
#[derive(Clone, Debug, PartialEq)]
pub struct IoListLayout {
    pub track: TrackId,
    pub rect: Rect,
    pub heading: Rect,
    /// At the heading's right: the track's format, one ring or two, and then its polarity.
    pub format: Rect,
    pub phase: Rect,
    /// The input's line; none on a click track.
    pub input: Option<Rect>,
    /// The choice of inputs, while it is open: a line each.
    pub inputs: Vec<Rect>,
    /// The tracks it gets a send from, when any.
    pub gets: Option<Rect>,
    pub sends: Vec<IoSendRow>,
    /// "Add a send", while what it can reach is not listed.
    pub add: Option<Rect>,
    /// What a send can be added to, while that is listed.
    pub dests: Vec<(TrackId, Rect)>,
    /// In their place when there is nothing left to send to.
    pub none_left: Option<Rect>,
    /// The output's line: where the track plays to, and its own level.
    pub out: Rect,
    pub out_name: Rect,
    /// The folder the track plays through: what its output's name outlines.
    pub out_to: Option<TrackId>,
    pub level: Rect,
}

impl IoListLayout {
    /// Where the lines begin, after the column of their words.
    fn lines_left(&self) -> f32 {
        self.rect.left() + SIDE + LABEL
    }
}

impl App {
    /// The choices of the input of `track`, as its header's menu has them: device inputs,
    /// or what a track that takes MIDI can hear.
    fn io_inputs(&self, track: &moody_model::Track) -> Vec<InputChoice> {
        let none = std::iter::once(InputChoice::None);
        match track.takes_midi() {
            true => none.chain(self.midi_choices(track.id).into_iter().map(InputChoice::Midi)).collect(),
            false => none.chain(self.input_choices().into_iter().map(InputChoice::Audio)).collect(),
        }
    }

    /// The tracks a send of `track` can be added to: every track but itself, one whose
    /// signal comes back to it (which `send.add` refuses), a folder it plays through
    /// already and one it sends to already.
    pub(crate) fn send_targets(&self, track: TrackId) -> Vec<TrackId> {
        let project = self.session.project();
        let Some(from) = project.track(track) else { return Vec::new() };
        let mut above = Vec::new();
        let mut up = project.slot_of(track).map(|slot| slot.parent);
        while let Some(Parent::Track(folder)) = up {
            above.push(folder);
            up = project.slot_of(folder).map(|slot| slot.parent);
        }
        let sent = |to: TrackId| from.props.sends.iter().any(|send| send.to == to);
        let can = |to: TrackId| to != track && !project.reaches(to, track) && !above.contains(&to) && !sent(to);
        project.tracks_flat().into_iter().map(|(t, _)| t.id).filter(|id| can(*id)).collect()
    }

    /// The sends of `track` that leave the frozen folder it is inside: their level and mute
    /// play after the folder's files. None when it is not inside one.
    pub(crate) fn sends_leaving(&self, track: TrackId) -> Vec<SendId> {
        let Some(above) = self.session.project().frozen_above(track) else { return Vec::new() };
        let leaving = moody_engine::freeze::leaving(above);
        leaving.into_iter().filter(|(from, _)| from.id == track).map(|(_, send)| send.id).collect()
    }

    /// The tracks that send to `track`, by sends that are on.
    pub(crate) fn senders_to(&self, track: TrackId) -> Vec<TrackId> {
        let tracks = self.session.project().tracks_flat();
        let sends = |t: &moody_model::Track| t.props.sends.iter().any(|send| send.to == track && !send.mute);
        tracks.into_iter().filter(|(t, _)| sends(t)).map(|(t, _)| t.id).collect()
    }

    /// Where the open list's parts are; none while none is open.
    pub fn io_list_layout(&self) -> Option<IoListLayout> {
        let id = self.io_list.hung.track()?;
        let project = self.session.project();
        let track = project.track(id)?;
        let input = !track.is_click();
        let inputs = if input && self.io_list.choosing { self.io_inputs(track).len() } else { 0 };
        let gets = !self.senders_to(id).is_empty();
        let sends = &track.props.sends;
        let dests = if self.io_list.adding { self.send_targets(id) } else { Vec::new() };
        // Add a send, or what it can reach, or a line that says there is nothing left.
        let picks = if self.io_list.adding { dests.len().max(1) as f32 * PICK_H } else { ROW_H };
        let rows = 1 + usize::from(input) + usize::from(gets) + sends.len() + 1;
        let height = 2.0 * PAD + rows as f32 * ROW_H + inputs as f32 * PICK_H + picks;
        let rect = self.io_list.hung.rect(self.window, vec2(WIDTH, height))?;
        let mut y = rect.top() + PAD;
        let mut line = |h: f32| {
            let row = Rect::from_min_size(pos2(rect.left(), y), vec2(WIDTH, h));
            y += h;
            row
        };
        let left = rect.left() + SIDE + LABEL;
        let level_of = |row: Rect| {
            let right = row.right() - CROSS_INSET - CROSS - 4.0;
            Rect::from_min_size(pos2(right - LEVEL_W, row.center().y - level::H * 0.5), vec2(LEVEL_W, level::H))
        };
        let lead = |row: Rect| Rect::from_min_size(pos2(left, row.top()), vec2(LEAD, row.height()));
        let name_of =
            |row: Rect| Rect::from_min_max(pos2(left + LEAD, row.top()), pos2(level_of(row).left() - 6.0, row.bottom()));
        let heading = line(ROW_H);
        let title = |n: f32| {
            let right = heading.right() - SIDE - n * (button::TITLE.x + TITLE_GAP);
            Rect::from_min_size(pos2(right - button::TITLE.x, heading.top() + 2.0), button::TITLE)
        };
        let input = input.then(|| line(ROW_H));
        let inputs = (0..inputs).map(|_| line(PICK_H)).collect();
        let gets = gets.then(|| line(ROW_H));
        let sends = sends
            .iter()
            .map(|send| {
                let row = line(ROW_H);
                let remove =
                    Rect::from_center_size(pos2(row.right() - CROSS_INSET - CROSS * 0.5, row.center().y), vec2(CROSS, CROSS));
                IoSendRow {
                    send: send.id,
                    to: send.to,
                    rect: row,
                    dot: lead(row),
                    name: name_of(row),
                    level: level_of(row),
                    remove,
                }
            })
            .collect();
        let adding = self.io_list.adding;
        let add = (!adding).then(|| line(ROW_H));
        let none_left = (adding && dests.is_empty()).then(|| line(PICK_H));
        let dests = dests.into_iter().map(|to| (to, line(PICK_H))).collect();
        let out = line(ROW_H);
        let out_to = match project.slot_of(id).map(|slot| slot.parent) {
            Some(Parent::Track(folder)) => Some(folder),
            _ => None,
        };
        Some(IoListLayout {
            track: id,
            rect,
            heading,
            format: title(1.0),
            phase: title(0.0),
            input,
            inputs,
            gets,
            sends,
            add,
            dests,
            none_left,
            out,
            out_name: Rect::from_min_max(pos2(left, out.top()), pos2(level_of(out).left() - 6.0, out.bottom())),
            out_to,
            level: level_of(out),
        })
    }

    /// The io button of `track`, pressed: its list opens under it, or stays closed when it
    /// was the one open.
    pub(crate) fn toggle_io_list(&mut self, track: TrackId, button: Rect) {
        if self.io_list.hung.toggle(track, button) {
            (self.io_list.choosing, self.io_list.adding) = (false, false);
            // One list hangs from a header at a time.
            self.close_fx_list();
        }
    }

    pub(crate) fn io_list_of(&self) -> Option<TrackId> {
        self.io_list.hung.track()
    }

    /// The track whose header the name under the pointer in the list goes to.
    pub(crate) fn io_list_aim(&self) -> Option<TrackId> {
        self.io_list.aim
    }

    /// Closes the list; whether one was open.
    pub(crate) fn close_io_list(&mut self) -> bool {
        (self.io_list.choosing, self.io_list.adding, self.io_list.aim) = (false, false, None);
        self.io_list.hung.close()
    }

    /// Escape: a level block that is held goes back to where it was and the list stays;
    /// else the list closes. Whether there was either.
    pub(crate) fn io_list_escape(&mut self) -> bool {
        let Some(held) = self.io_list.held.take() else { return self.close_io_list() };
        self.session.cancel_preview();
        if let Some(track) = self.io_list.hung.track() {
            self.let_go(AutoOwner::Track(track), &target_of(held.which));
        }
        self.io_list.click.forget();
        true
    }

    /// Takes the pointer in the list, before the parts under it: a press on a line acts,
    /// one beside the list closes it and goes on to what it lands on.
    pub(crate) fn io_list_pointer(&mut self) {
        self.io_list.hung.begin();
        self.io_list.aim = None;
        let Some(layout) = self.io_list_layout() else {
            self.close_io_list();
            self.io_list.held = None;
            return;
        };
        let pointer = self.pointer_in(Part::IoList, layout.rect);
        self.io_list.hung.hover = pointer.over;
        if let Some(held) = self.io_list.held {
            return self.hold_io_level(&layout, held, &pointer);
        }
        self.io_list.aim = pointer.over.and_then(|p| {
            let send = layout.sends.iter().find(|row| row.name.contains(p)).map(|row| row.to);
            send.or(layout.out_to.filter(|_| layout.out_name.contains(p)))
        });
        let Some(p) = pointer.press() else {
            self.io_list_tips(&layout, &pointer);
            if pointer.pressed {
                self.close_io_list();
                self.io_list.hung.close_beside(layout.track);
            }
            return;
        };
        let track = layout.track;
        // Inside a frozen folder all of it is in the folder's files, but the dot and the
        // level of a send that leaves the folder.
        if let Some(why) = self.frozen_with(track) {
            let leaves = self.sends_leaving(track);
            let free = |row: &IoSendRow| leaves.contains(&row.send) && (row.dot.contains(p) || row.level.contains(p));
            if !layout.sends.iter().any(free) {
                self.press_on(places::IOLIST_FROZEN);
                self.message = why;
                return;
            }
        }
        let title = layout.format.contains(p) || layout.phase.contains(p);
        let frozen = self.session.project().track(track).filter(|t| title && t.props.freeze.is_some());
        if let Some(name) = frozen.map(|t| t.props.name.clone()) {
            // In its file: the format and the polarity are what was rendered.
            self.press_on(places::IOLIST_FROZEN);
            self.message = format!("“{name}” is frozen: unfreeze it to change its format or its polarity");
        } else if layout.format.contains(p) {
            self.did(places::IOLIST_FORMAT, Kind::Click);
            self.only_track(track);
            let mono = self.session.project().track(track).is_some_and(|t| !t.props.format.is_stereo());
            self.act("track.set_format", json!({ "format": if mono { "stereo" } else { "mono" } }));
        } else if layout.phase.contains(p) {
            self.did(places::IOLIST_PHASE, Kind::Click);
            self.only_track(track);
            self.act("track.toggle_phase", serde_json::Value::Null);
        } else if layout.input.is_some_and(|row| row.contains(p)) {
            self.did(places::IOLIST_INPUT, Kind::Click);
            (self.io_list.choosing, self.io_list.adding) = (!self.io_list.choosing, false);
        } else if let Some(n) = layout.inputs.iter().position(|row| row.contains(p)) {
            self.did(places::IOLIST_INPUT_CHOICE, Kind::Click);
            let choice = self.session.project().track(track).and_then(|t| self.io_inputs(t).into_iter().nth(n));
            if let Some(choice) = choice {
                self.only_track(track);
                self.give_input(choice);
            }
            self.close_io_list();
        } else if let Some(row) = layout.sends.iter().find(|row| row.rect.contains(p)) {
            let send = json!({ "send": row.send.to_string() });
            if row.dot.contains(p) {
                self.did(places::IOLIST_SEND_DOT, Kind::Click);
                self.act("send.toggle_mute", send);
            } else if row.remove.contains(p) {
                self.did(places::IOLIST_SEND_REMOVE, Kind::Click);
                self.act("send.remove", send);
            } else if row.level.contains(p) {
                self.press_on(places::IOLIST_SEND_LEVEL);
                self.press_io_level(track, Which::Send(row.send), p, &pointer);
            } else {
                self.press_on(places::IOLIST_SEND_NAME);
            }
        } else if layout.add.is_some_and(|row| row.contains(p)) {
            self.did(places::IOLIST_ADD, Kind::Click);
            (self.io_list.adding, self.io_list.choosing) = (true, false);
        } else if let Some((to, _)) = layout.dests.iter().find(|(_, row)| row.contains(p)) {
            self.did(places::IOLIST_DEST, Kind::Click);
            // `send.add` is of the selected tracks.
            self.only_track(track);
            self.act("send.add", json!({ "to": to.to_string() }));
            self.io_list.adding = false;
        } else if layout.level.contains(p) {
            self.press_on(places::IOLIST_LEVEL);
            self.press_io_level(track, Which::Own, p, &pointer);
        } else if layout.out_name.contains(p) {
            self.did(places::IOLIST_OUT, Kind::Click);
            // A track in a folder plays through it: there is nothing to choose.
            if layout.out_to.is_none() {
                self.close_io_list();
                self.run_menu_with("track.set_output", json!({ "track": track.to_string() }));
            }
        } else {
            self.press_on(places::IOLIST_REST);
        }
    }

    /// A press on a level block of the list: a second one soon after the first puts it back
    /// to 0 dB; else a drag begins from where it stands, or where its automation has it.
    fn press_io_level(&mut self, track: TrackId, which: Which, p: Pos2, pointer: &Pointer) {
        let (owner, target) = (AutoOwner::Track(track), target_of(which));
        if self.io_list.click.second(which, pointer.now) {
            self.does(Kind::Double);
            if which == Which::Own {
                self.only_track(track);
            }
            if !self.automate_once(owner, &target, 0.0) {
                match which {
                    Which::Send(send) => self.act("send.set_level", json!({ "send": send.to_string(), "db": 0.0 })),
                    Which::Own => self.act("track.set_gain", json!({ "db": 0.0 })),
                }
            }
            return;
        }
        let Some(orig) = self.shown_value(owner, &target) else { return };
        self.finer = crate::finer::Finer::new(p, pointer.mods.shift);
        self.io_list.held = Some(Held { which, at: p, orig });
    }

    /// Follows a held level block: one undo step, finer while ⇧ is held, written to its
    /// lane in a pass or kept where its automation has it, as the header's own.
    fn hold_io_level(&mut self, layout: &IoListLayout, held: Held, pointer: &Pointer) {
        let (owner, target) = (AutoOwner::Track(layout.track), target_of(held.which));
        if !(pointer.down || pointer.released) {
            // Let go where no release was seen: what was dragged stays.
            self.io_list.held = None;
            self.let_go(owner, &target);
            self.session.commit_preview();
            return;
        }
        let p = pointer.hover.unwrap_or(held.at);
        let d = self.finer.moved(p, pointer.mods.shift, crate::finer::FINE);
        if (p - held.at).length() > 2.0 {
            // A press that has become a drag is not the first of a double click.
            self.io_list.click.forget();
        }
        // Back where it was pressed is no edit: a click leaves no undo step.
        if d != egui::Vec2::ZERO || self.session.previewing() {
            self.does_live(Kind::Drag, SHIFT);
            let db = level::dragged(held.orig, d.x, LEVEL_W);
            if held.which == Which::Own {
                self.only_track(layout.track);
            }
            if !self.automate(owner, &target, db) {
                match held.which {
                    Which::Send(send) => self.preview("send.set_level", json!({ "send": send.to_string(), "db": db })),
                    Which::Own => self.preview("track.set_gain", json!({ "db": db })),
                }
            }
        }
        if pointer.released {
            self.io_list.held = None;
            // A lane the block wrote in touch goes back to its curve.
            self.let_go(owner, &target);
            self.session.commit_preview();
        }
    }

    /// Draws the open list over the window's parts.
    pub(crate) fn io_list_ui(&mut self, ctx: &egui::Context) {
        let Some(layout) = self.io_list_layout() else { return };
        let Some(track) = self.session.project().track(layout.track) else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("io-list")));
        let t = &self.theme;
        let (body, small) = (FontId::proportional(12.0), FontId::proportional(10.0));
        let hover = self.io_list.hung.hover.filter(|_| self.io_list.held.is_none());
        let held = self.io_list.held.map(|held| held.which);
        kit::menu::raised(&painter, t, layout.rect);
        let lift = |rect: Rect| {
            if hover.is_some_and(|p| rect.contains(p)) {
                kit::menu::raised_lit(&painter, t, rect);
            }
        };
        let side = layout.rect.left() + SIDE;
        let left = layout.lines_left();
        // The input, a send and the output stand on a ground of their own.
        let thing = |rect: Rect| {
            kit::menu::rest(&painter, t, rect);
            lift(rect);
        };
        let word = |row: Rect, word: &str| {
            painter.text(pos2(side, row.center().y), Align2::LEFT_CENTER, word, small.clone(), t.faint);
        };
        // A line's ground, from the column of the words to the list's end.
        let line = |row: Rect| Rect::from_min_max(pos2(left - PAD, row.top()), row.max);
        let heading = format!("{} · I/O", track.props.name);
        let galley = crate::scroll::fitted(&painter, &heading, small.clone(), t.dim, layout.format.left() - 6.0 - side);
        painter.galley(pos2(side, layout.heading.center().y - galley.size().y * 0.5), galley, t.dim);
        // What the signal is, at the heading's end: on a frozen track it is what was
        // rendered, and neither answers.
        let frozen = track.props.freeze.is_some() || self.frozen_in(track.id).is_some();
        let mut title = painter.clone();
        if frozen {
            title.multiply_opacity(TITLE_OFF);
        }
        let state = |rect: Rect| if frozen { State::Rest } else { State::hovered(rect, hover) };
        let sign = if track.props.format.is_stereo() { HeadIcon::Stereo } else { HeadIcon::Mono };
        button::head_icon(&title, layout.format, sign, t.head_button(state(layout.format), false, false));
        button::phase(&title, t, layout.phase, track.props.phase, state(layout.phase));

        if let Some(row) = layout.input {
            word(row, "In");
            thing(line(row));
            // Dim while it has none: the line is where it is given one again.
            let armed = track.props.armed && !track.props.no_input;
            let ink = match (armed, track.props.no_input) {
                (true, _) => t.armed,
                (false, true) => t.dim,
                (false, false) => t.text,
            };
            HeadIcon::Input.draw(&painter, pos2(left + LEAD * 0.5, row.center().y), ink);
            let now = self.input_choice_label(&App::input_now(track));
            let says = if armed { format!("{now} · armed") } else { now };
            let name = crate::scroll::fitted(&painter, &says, body.clone(), ink, row.right() - SIDE - (left + LEAD));
            painter.galley(pos2(left + LEAD, row.center().y - name.size().y * 0.5), name, ink);
        }
        let current = App::input_now(track);
        for (row, choice) in layout.inputs.iter().zip(self.io_inputs(track)) {
            lift(line(*row));
            let now = choice == current;
            let ink = if now { t.accent } else { t.text };
            let says = self.input_choice_label(&choice);
            let says = if now { format!("{says} ✓") } else { says };
            painter.text(pos2(left + LEAD, row.center().y), Align2::LEFT_CENTER, says, FontId::proportional(11.0), ink);
        }
        if let Some(row) = layout.gets {
            word(row, "Gets");
            let names: Vec<&str> = self
                .senders_to(track.id)
                .into_iter()
                .filter_map(|id| self.session.project().track(id).map(|t| t.props.name.as_str()))
                .collect();
            let names = crate::scroll::fitted(&painter, names.join(", "), body.clone(), t.meter, row.right() - SIDE - left);
            painter.galley(pos2(left, row.center().y - names.size().y * 0.5), names, t.meter);
        }
        let loudest = |db: [f32; 2]| db[0].max(db[1]);
        let (now, hold) =
            self.meter(track.id).map_or((crate::meter::FLOOR, crate::meter::FLOOR), |m| (loudest(m.db), loudest(m.hold)));
        let block = |painter: &egui::Painter, rect: Rect, which: Which, shown: level::Level| {
            let held = held == Some(which);
            let pointed = hover.is_some_and(|p| rect.contains(p));
            let state = match (held, pointed) {
                (true, _) => State::Press,
                (false, true) => State::Hover,
                _ => State::Rest,
            };
            level::draw(painter, t, rect, &shown, state);
            // The value shows only while the block is pointed at or held.
            if held || pointed {
                level::value_in(painter, t, rect, shown.volume, held);
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        };
        for (n, row) in layout.sends.iter().enumerate() {
            let Some(send) = track.props.sends.iter().find(|s| s.id == row.send) else { continue };
            if n == 0 {
                word(row.rect, "Sends");
            }
            thing(line(row.rect));
            // No cross inside a frozen folder: no send goes while its files stand.
            if hover.is_some_and(|p| row.rect.contains(p)) && self.frozen_in(track.id).is_none() {
                button::close(&painter, t, row.remove, State::hovered(row.remove, hover));
            }
            button::bypass(&painter, t, row.dot.center(), button::Bypass::Line, !send.mute);
            let to = self.session.project().track(send.to).map_or("?", |to| to.props.name.as_str());
            let aimed = hover.is_some_and(|p| row.name.contains(p));
            let ink = match (send.mute, aimed) {
                (true, _) => t.faint,
                (false, true) => t.accent,
                (false, false) => t.text,
            };
            // One taken before the fader says so, quietly: it has no switch here yet.
            let pre = if send.pre { 24.0 } else { 0.0 };
            let name = crate::scroll::fitted(&painter, format!("→ {to}"), body.clone(), ink, row.name.width() - pre);
            let at = pos2(row.name.left(), row.rect.center().y - name.size().y * 0.5);
            let end = at.x + name.size().x;
            painter.galley(at, name, ink);
            if send.mute {
                let y = row.rect.center().y.round() + 0.5;
                painter.line_segment([pos2(at.x, y), pos2(end, y)], egui::Stroke::new(1.0, ink));
            }
            if send.pre {
                painter.text(pos2(end + 6.0, row.rect.center().y), Align2::LEFT_CENTER, "pre", small.clone(), t.faint);
            }
            let volume =
                self.shown_value(AutoOwner::Track(track.id), &AutoTarget::Send { send: send.id }).unwrap_or(send.gain_db);
            // What the send passes on: the track's level by its own, nothing while it is off.
            let through = |db: f32| if send.mute || db <= crate::meter::FLOOR { crate::meter::FLOOR } else { db + volume as f32 };
            let shown =
                level::Level { now: [through(now); 2], hold: [through(hold); 2], rails: level::Rails::Band, clip: false, volume };
            let mut dimmed = painter.clone();
            if send.mute {
                dimmed.multiply_opacity(0.5);
            }
            block(&dimmed, row.level, Which::Send(send.id), shown);
        }
        if let Some(row) = layout.add {
            if layout.sends.is_empty() {
                word(row, "Sends");
            }
            lift(line(row));
            painter.text(pos2(left + LEAD * 0.5, row.center().y), Align2::CENTER_CENTER, "+", body.clone(), t.dim);
            painter.text(pos2(left + LEAD, row.center().y), Align2::LEFT_CENTER, "Add a send", body.clone(), t.dim);
        }
        if let Some(row) = layout.none_left {
            let at = pos2(left + LEAD, row.center().y);
            painter.text(at, Align2::LEFT_CENTER, "Nothing left to send to", FontId::proportional(11.0), t.faint);
        }
        for (to, row) in &layout.dests {
            lift(line(*row));
            let name = self.session.project().track(*to).map_or("?", |to| to.props.name.as_str());
            let room = row.right() - SIDE - (left + LEAD);
            let name = crate::scroll::fitted(&painter, format!("→ {name}"), FontId::proportional(11.0), t.text, room);
            painter.galley(pos2(left + LEAD, row.center().y - name.size().y * 0.5), name, t.text);
        }
        word(layout.out, "Out");
        kit::menu::rest(&painter, t, line(layout.out));
        let aimed = layout.out_to.is_some() && hover.is_some_and(|p| layout.out_name.contains(p));
        let ink = if aimed { t.accent } else { t.text };
        let (says, _) = self.output_label(Some(track));
        let name = crate::scroll::fitted(&painter, &says, body, ink, layout.out_name.width() - 6.0);
        painter.galley(pos2(layout.out_name.left() + 6.0, layout.out.center().y - name.size().y * 0.5), name, ink);
        let volume = self.shown_value(AutoOwner::Track(track.id), &AutoTarget::Gain).unwrap_or(track.props.gain_db);
        let shown = level::Level {
            now: [now; 2],
            hold: [hold; 2],
            rails: level::Rails::Band,
            clip: self.header_clipped(track.id),
            volume,
        };
        block(&painter, layout.level, Which::Own, shown);
    }

    /// What the list's small controls are, after a rest on them.
    fn io_list_tips(&self, layout: &IoListLayout, pointer: &Pointer) {
        let Some(track) = self.session.project().track(layout.track) else { return };
        // Inside a frozen folder they say where to unfreeze, below.
        if self.frozen_in(layout.track).is_none() {
            let frozen = track.props.freeze.is_some();
            let phase = match (frozen, track.props.phase) {
                (true, true) => "Polarity inverted. Frozen: unfreeze to change it",
                (true, false) => "Polarity. Frozen: unfreeze to change it",
                (false, true) => "Polarity inverted: put it back",
                (false, false) => "Invert the polarity",
            };
            self.tip(pointer, layout.phase, phase, if frozen { "" } else { "track.toggle_phase" });
            let format = match (frozen, track.props.format.is_stereo()) {
                (true, true) => "Stereo. Frozen: unfreeze to change it",
                (true, false) => "Mono. Frozen: unfreeze to change it",
                (false, true) => "Stereo: make it mono",
                (false, false) => "Mono: make it stereo",
            };
            self.tip(pointer, layout.format, format, if frozen { "" } else { "track.set_format" });
        }
        if let Some(row) = layout.input.filter(|_| self.frozen_in(layout.track).is_none()) {
            let says = match track.props.no_input {
                true => "No input: it has no R and nothing is recorded on it. Click to give it one",
                false => "Its input: click to choose another, or none",
            };
            self.tip(pointer, row, says, "");
        }
        for row in &layout.sends {
            let off = track.props.sends.iter().any(|send| send.id == row.send && send.mute);
            self.tip(pointer, row.dot, if off { "Switch the send back on" } else { "Switch the send off" }, "send.toggle_mute");
            self.tip(pointer, row.remove, "Remove the send", "send.remove");
        }
        // Inside a frozen folder: what is in its files says so, over what it would say.
        if let Some(folder) = self.frozen_in(layout.track) {
            let leaves = self.sends_leaving(layout.track);
            let says = format!("Frozen with {folder}: unfreeze it there");
            let held =
                layout.sends.iter().filter(|row| !leaves.contains(&row.send)).flat_map(|row| [row.dot, row.level, row.remove]);
            let gone = layout.sends.iter().filter(|row| leaves.contains(&row.send)).map(|row| row.remove);
            let own =
                [Some(layout.format), Some(layout.phase), Some(layout.level), layout.input, layout.add].into_iter().flatten();
            for rect in held.chain(gone).chain(own) {
                self.tip(pointer, rect, says.clone(), "");
            }
        }
    }
}

/// What a level block of the list moves.
fn target_of(which: Which) -> AutoTarget {
    match which {
        Which::Send(send) => AutoTarget::Send { send },
        Which::Own => AutoTarget::Gain,
    }
}
