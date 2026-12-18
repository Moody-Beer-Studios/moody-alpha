//! The inspector in the left zone (the design page's `hiding` and `plugins`): the selected
//! track's routing, instrument, fx chain and sends, the second way to a track's fx besides
//! the header's list and the mixer. Its fx lines are the header list's: a dot that
//! bypasses, a name that opens the fx's window, and "Add fx". It shows the first selected
//! track in the order of the tracks and follows the selection; `I` and the top bar's
//! button open and close it. A click on a part's heading folds the part.

use crate::app::App;
use crate::fxlist::{
    FxLinePlaces, FxListRow, Let, SendLinePlaces, SendRow, draw_add_fx, draw_fx_line, draw_gap, fx_tag, tag_end,
};
use crate::gestures::Kind;
use crate::gestures::inspector as places;
use crate::pointer::Part;
use crate::scroll::Axis;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::TrackId;
use serde_json::{Value, json};

/// The zone's width, as the design page's mock has it.
pub(crate) const WIDTH: f32 = 240.0;
const TITLE_H: f32 = 36.0;
const HEAD_H: f32 = 26.0;
const ROW_H: f32 = 22.0;
const GAP: f32 = 3.0;
/// Room left and right of the lines, and under the last line of a part.
const PAD: f32 = 8.0;
/// The side of the swatch of the track's colour in the title.
const SWATCH: f32 = 12.0;
/// The dot's room at the start of a line: a press there bypasses.
const DOT_W: f32 = 24.0;

/// The places of the inspector's lines.
const LINE: FxLinePlaces =
    FxLinePlaces { dot: places::DOT, name: places::NAME, remove: places::REMOVE, replace: places::REPLACE, add: places::ADD };
const SEND: SendLinePlaces = SendLinePlaces { line: places::SEND, remove: places::SEND_REMOVE };

/// The parts of the inspector, in the order it shows them, as the design page's mock has
/// them; each folds under its heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Routing,
    Instrument,
    Fx,
    Sends,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Routing => "ROUTING",
            Section::Instrument => "INSTRUMENT",
            Section::Fx => "FX",
            Section::Sends => "SENDS",
        }
    }
}

pub(crate) const COMMAND: &str = "view.toggle_inspector";

/// What the left zone shows: one of two things, switched by the two buttons at the top
/// bar's left edge, as Cubase's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    Inspector,
    Tracks,
}

impl Left {
    /// As the view file keeps it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Left::Inspector => "inspector",
            Left::Tracks => "tracks",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Left> {
        [Left::Inspector, Left::Tracks].into_iter().find(|left| left.name() == name)
    }
}

pub(crate) struct Inspector {
    /// What the left zone shows; none while it is closed.
    pub(crate) shows: Option<Left>,
    /// Where the zone was drawn last frame.
    pub(crate) rect: Rect,
    scroll: f32,
    pub(crate) hover: Option<Pos2>,
    /// The name of a line, held since its press.
    pub(crate) held: Option<crate::fxlist::Held>,
    /// The parts folded under their headings, by `Section`; for every track alike.
    folded: [bool; 4],
}

impl Default for Inspector {
    fn default() -> Self {
        Inspector { shows: None, rect: Rect::NOTHING, scroll: 0.0, hover: None, held: None, folded: [false; 4] }
    }
}

/// Where the parts of the inspector are, scrolled as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorLayout {
    /// The whole zone.
    pub rect: Rect,
    /// The track it shows: the first selected one; none while no track is selected.
    pub track: Option<TrackId>,
    /// The track's colour, name and kind; with no track, the line that asks for one.
    pub title: Rect,
    /// The swatch of the track's colour before its name, which opens the colour picker.
    pub swatch: Option<Rect>,
    /// The headings of the parts: Routing, Instrument (while the track has one), Fx, Sends.
    pub headings: Vec<(Section, Rect)>,
    /// Routing's lines: the input the track records from (none for the click) and where
    /// it goes.
    pub input: Option<Rect>,
    pub output: Option<Rect>,
    pub instrument: Option<FxListRow>,
    /// A line for each fx of the chain but the instrument, in the chain's order.
    pub fx: Vec<FxListRow>,
    pub add: Option<Rect>,
    /// A line for each send, and "Add send".
    pub sends: Vec<SendRow>,
    pub add_send: Option<Rect>,
    /// Where what it shows ends, unscrolled: more than the zone's height when it scrolls.
    pub height: f32,
}

impl App {
    /// The track the inspector shows: the first selected, in the order of the tracks.
    fn inspected(&self) -> Option<TrackId> {
        let selected = &self.session.view().selection.tracks;
        self.session.project().tracks_flat().iter().map(|(t, _)| t.id).find(|id| selected.contains(id))
    }

    /// Where the inspector's parts are; none while it is closed.
    pub fn inspector_layout(&self) -> Option<InspectorLayout> {
        if self.inspector.shows != Some(Left::Inspector) {
            return None;
        }
        let rect = self.inspector.rect;
        let top = rect.top() - self.inspector.scroll;
        let title = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), TITLE_H));
        let mut layout = InspectorLayout {
            rect,
            track: None,
            title,
            swatch: None,
            headings: Vec::new(),
            input: None,
            output: None,
            instrument: None,
            fx: Vec::new(),
            add: None,
            sends: Vec::new(),
            add_send: None,
            height: TITLE_H,
        };
        let Some(track) = self.inspected().and_then(|id| self.session.project().track(id)) else { return Some(layout) };
        layout.track = Some(track.id);
        layout.swatch = Some(Rect::from_center_size(pos2(rect.left() + 16.0, title.center().y), vec2(SWATCH, SWATCH)));
        let folded = self.inspector.folded;
        let mut y = title.bottom();
        // A part's heading; whether the part is open under it.
        let part = |layout: &mut InspectorLayout, section: Section, y: &mut f32| {
            layout.headings.push((section, Rect::from_min_size(pos2(rect.left(), *y), vec2(rect.width(), HEAD_H))));
            *y += HEAD_H;
            !folded[section as usize]
        };
        let line = |y: f32| Rect::from_min_max(pos2(rect.left() + PAD, y), pos2(rect.right() - PAD, y + ROW_H));
        if part(&mut layout, Section::Routing, &mut y) {
            if !track.is_click() {
                layout.input = Some(line(y));
                y += ROW_H + GAP;
            }
            layout.output = Some(line(y));
            y += ROW_H + PAD;
        }
        let row = |fx, y: f32| FxListRow::new(fx, line(y), DOT_W);
        let instrument = self.instrument_of(track.id);
        if let Some(fx) = instrument
            && part(&mut layout, Section::Instrument, &mut y)
        {
            layout.instrument = Some(row(fx, y));
            y += ROW_H + PAD;
        }
        if part(&mut layout, Section::Fx, &mut y) {
            for slot in track.props.fx.iter().filter(|slot| Some(slot.id) != instrument) {
                layout.fx.push(row(slot.id, y));
                y += ROW_H + GAP;
            }
            layout.add = Some(line(y));
            y += ROW_H + PAD;
        }
        if part(&mut layout, Section::Sends, &mut y) {
            for send in &track.props.sends {
                layout.sends.push(SendRow::new(send.id, line(y)));
                y += ROW_H + GAP;
            }
            layout.add_send = Some(line(y));
            y += ROW_H + PAD;
        }
        layout.height = y - top;
        Some(layout)
    }

    /// The left zone shows `what`, in place of the other, or closes when `what` is shown:
    /// `view.toggle_inspector`, `view.toggle_track_list` and their buttons.
    pub(crate) fn toggle_left(&mut self, what: Left) {
        self.inspector.shows = (self.inspector.shows != Some(what)).then_some(what);
        self.inspector.scroll = 0.0;
        // A filter out of sight takes no more typing.
        self.track_list.filtering = false;
    }

    /// The left zone, while the inspector is open: takes its pointer and draws it.
    pub(crate) fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        self.inspector.rect = rect;
        let pointer = self.pointer_in(Part::Left, rect);
        self.inspector.hover = pointer.over;
        let wheel = crate::scroll::wheel(&self.turned(&pointer)).y;
        if wheel != 0.0 {
            self.did(places::ANYWHERE, Kind::Wheel);
            let most = self.inspector_layout().map_or(0.0, |l| (l.height - rect.height()).max(0.0));
            self.inspector.scroll = (self.inspector.scroll - wheel).clamp(0.0, most);
        }
        // What it shows may have shrunk under the scroll: a shorter chain, another track.
        let most = self.inspector_layout().map_or(0.0, |l| (l.height - rect.height()).max(0.0));
        self.inspector.scroll = self.inspector.scroll.min(most);
        let Some(layout) = self.inspector_layout() else {
            self.inspector.held = None;
            return;
        };
        if let (Some(held), Some(track)) = (self.inspector.held.take(), layout.track) {
            let (movable, chain) = self.movable_lines(track, &layout.fx);
            match self.hold_fx_line(held, &pointer, &movable, &chain) {
                Let::Holding(held) => self.inspector.held = Some(held),
                Let::Clicked(fx) => self.open_fx_window(fx),
                Let::Done => {}
            }
        }
        if let Some(p) = pointer.over.filter(|_| pointer.secondary) {
            if let Some(row) = layout.instrument.iter().chain(&layout.fx).find(|row| row.rect.contains(p)) {
                self.right_on_fx_line(&LINE, row, p);
            } else if let Some(row) = layout.sends.iter().find(|row| row.rect.contains(p)) {
                self.right_on_send_line(&SEND, row, p);
            }
        }
        if let Some(p) = pointer.press() {
            self.inspector_press(&layout, p);
        }
        self.draw_inspector(ui, &layout);
    }

    fn inspector_press(&mut self, layout: &InspectorLayout, p: Pos2) {
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(p));
        let Some(track) = layout.track else { return self.press_on(places::REST) };
        if let Some(swatch) = layout.swatch.filter(|r| r.expand(4.0).contains(p)) {
            self.did(places::SWATCH, Kind::Click);
            return self.toggle_colour_picker(swatch.left_bottom() + vec2(-4.0, 6.0));
        }
        if let Some(row) = layout.instrument.iter().chain(&layout.fx).find(|row| row.rect.contains(p)) {
            self.inspector.held = self.press_fx_line(&LINE, row, p);
        } else if on(layout.add) {
            self.press_add_fx(&LINE, track);
        } else if let Some(row) = layout.sends.iter().find(|row| row.rect.contains(p)) {
            self.press_send_line(&SEND, row, p);
        } else if on(layout.add_send) {
            self.did(places::ADD_SEND, Kind::Click);
            // What it sends from is the selection: the track shown, alone.
            self.session.view_mut().selection.tracks = [track].into();
            self.track_anchor = Some(track);
            self.run_menu_with("send.add", Value::Null);
        } else if let Some(input) = layout.input.filter(|r| r.contains(p)) {
            self.did(places::INPUT, Kind::Click);
            // Beside the line: the menu is the timeline's, drawn over it.
            self.open_input_menu(track, pos2(layout.rect.right() + 4.0, input.top()));
        } else if on(layout.output) {
            self.did(places::OUTPUT, Kind::Click);
            self.press_inspector_output(track);
        } else if let Some((section, _)) = layout.headings.iter().find(|(_, r)| r.contains(p)) {
            self.did(places::HEADING, Kind::Click);
            let folded = &mut self.inspector.folded[*section as usize];
            *folded = !*folded;
        } else {
            self.press_on(places::REST);
        }
    }

    /// Routing's Out, pressed: asks where the track goes, as its strip's output does. A
    /// track in a folder plays through it, and there is nothing to choose.
    fn press_inspector_output(&mut self, track: TrackId) {
        let project = self.session.project();
        if project.slot_of(track).is_some_and(|s| matches!(s.parent, moody_model::Parent::Track(_))) {
            return;
        }
        if project.track(track).is_some_and(|t| t.props.midi_out.is_some()) {
            // Its MIDI goes to a port (I-5): the port and channel are what it chooses.
            self.session.view_mut().selection.tracks = [track].into();
            self.run_menu_with("track.set_midi_output", json!({}));
        } else {
            self.run_menu_with("track.set_output", json!({ "track": track.to_string() }));
        }
    }

    fn draw_inspector(&self, ui: &egui::Ui, layout: &InspectorLayout) {
        let t = &self.theme;
        let rect = layout.rect;
        ui.painter().rect_filled(rect, 0.0, t.panel);
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, t.line));
        let painter = crate::scroll::view(ui.painter(), rect.with_max_x(rect.right() - 1.0), Axis::Down);
        let Some(track) = layout.track.and_then(|id| self.session.project().track(id)) else {
            let ask = "Select a track to see its routing, instrument, fx and sends here.";
            let galley = painter.layout(ask.into(), FontId::proportional(12.0), t.faint, rect.width() - 32.0);
            painter.galley(pos2(rect.left() + 16.0, rect.top() + 16.0), galley, t.faint);
            return;
        };
        // The title: the track's colour, its name and what kind of track it is.
        let flat = self.session.project().tracks_flat();
        let n = flat.iter().position(|(tr, _)| tr.id == track.id).unwrap_or(0);
        let colour = t.track_colour(&flat, n);
        let mid = layout.title.center().y;
        let swatch = layout.swatch.unwrap_or(Rect::from_center_size(pos2(rect.left() + 16.0, mid), vec2(SWATCH, SWATCH)));
        // A button to the colour picker: ringed under the pointer, and while the picker is open.
        let open = self.colour_picker_layout().is_some();
        let state = crate::kit::State::hovered(swatch.expand(4.0), self.inspector.hover);
        crate::kit::swatch::swatch(&painter, t, swatch, colour, open, state);
        let kind = match () {
            _ if !track.children.is_empty() => "folder",
            _ if track.is_click() => "click",
            _ if track.takes_midi() => "MIDI",
            _ => "audio",
        };
        let small = FontId::proportional(11.0);
        let said = painter.text(pos2(rect.right() - 10.0, mid), Align2::RIGHT_CENTER, kind, small, t.faint);
        let room = said.left() - 8.0 - (swatch.right() + 8.0);
        let name = crate::scroll::fitted(&painter, &track.props.name, FontId::proportional(14.0), t.text, room);
        painter.galley(pos2(swatch.right() + 8.0, mid - name.size().y * 0.5), name, t.text);
        // The parts: a heading that folds it, then its lines.
        let heading = FontId::proportional(10.5);
        let over = |r: Rect| self.inspector.hover.is_some_and(|p| r.contains(p));
        for (section, head) in &layout.headings {
            painter.hline(head.x_range(), head.top(), Stroke::new(1.0, t.line));
            let ink = if over(*head) { t.text } else { t.dim };
            let open = !self.inspector.folded[*section as usize];
            crate::kit::button::disclosure(&painter, pos2(head.left() + 14.0, head.center().y), open, ink);
            painter.text(pos2(head.left() + 24.0, head.center().y), Align2::LEFT_CENTER, section.title(), heading.clone(), ink);
        }
        let ground = |r: Rect| if over(r) { t.button_hover } else { t.button };
        // Routing: what it records from and where it goes, each a menu's button.
        let (to, missing) = self.output_label(Some(track));
        let in_folder =
            self.session.project().slot_of(track.id).is_some_and(|s| matches!(s.parent, moody_model::Parent::Track(_)));
        let input = match &track.props.midi_in {
            _ if track.props.no_input => crate::app::NO_INPUT.to_string(),
            Some(midi) => self.midi_in_label(midi),
            None => crate::timeline::header::input_name(track.props.input.unwrap_or(crate::app::DEFAULT_INPUT)),
        };
        let to = to.trim_start_matches("→ ").to_string();
        let lines = [(layout.input, "In", input, true, false), (layout.output, "Out", to, !in_folder, missing)];
        for (rect, key, value, chooses, missing) in lines {
            let Some(rect) = rect else { continue };
            if chooses {
                painter.rect_filled(rect, 4.0, ground(rect));
                crate::kit::button::menu_mark(&painter, rect, t.dim);
            }
            let mid = rect.center().y;
            painter.text(pos2(rect.left() + 6.0, mid), Align2::LEFT_CENTER, key, FontId::proportional(10.0), t.faint);
            let ink = match () {
                _ if missing => t.armed,
                _ if chooses => t.text,
                _ => t.dim,
            };
            let room = rect.right() - 18.0 - (rect.left() + 34.0);
            let galley = crate::scroll::fitted(&painter, &value, FontId::proportional(12.0), ink, room);
            painter.galley(pos2(rect.left() + 34.0, mid - galley.size().y * 0.5), galley, ink);
        }
        let held = self.inspector.held.and_then(|held| held.moving());
        for row in layout.instrument.iter().chain(&layout.fx) {
            let Some(slot) = track.props.fx.iter().find(|slot| slot.id == row.fx) else { continue };
            let ground = if held == Some(row.fx) { t.button_hover } else { ground(row.rect) };
            painter.rect_filled(row.rect, 4.0, ground);
            // The instrument has a part of its own, so it needs no tag.
            draw_fx_line(
                &painter,
                t,
                row,
                row.rect.left() + 6.0,
                slot,
                fx_tag(slot, None),
                self.inspector.hover.filter(|_| held.is_none()),
            );
        }
        draw_gap(&painter, t, &self.movable_lines(track.id, &layout.fx).0, self.inspector.held);
        if let Some(add) = layout.add {
            if over(add) {
                painter.rect_filled(add, 4.0, t.button);
            }
            draw_add_fx(&painter, t, add, add.left() + 6.0, tag_end(add));
        }
        for row in &layout.sends {
            let Some(send) = track.props.sends.iter().find(|s| s.id == row.send) else { continue };
            painter.rect_filled(row.rect, 4.0, ground(row.rect));
            self.draw_send_line(&painter, row, row.rect.left() + 6.0, track.id, send, self.inspector.hover);
        }
        if let Some(add) = layout.add_send {
            if over(add) {
                painter.rect_filled(add, 4.0, t.button);
            }
            let (body, mid) = (FontId::proportional(12.0), add.center().y);
            painter.text(pos2(add.left() + 10.0, mid), Align2::CENTER_CENTER, "+", body.clone(), t.dim);
            painter.text(pos2(add.left() + 20.0, mid), Align2::LEFT_CENTER, "Add send", body, t.dim);
            painter.text(pos2(tag_end(add), mid), Align2::RIGHT_CENTER, "palette", FontId::proportional(10.0), t.faint);
        }
        let bottom = layout.title.top() + layout.height;
        painter.hline(rect.x_range(), bottom, Stroke::new(1.0, t.line));
    }
}
