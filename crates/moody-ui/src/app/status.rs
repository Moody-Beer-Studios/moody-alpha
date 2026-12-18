//! The status line and the readouts it shows.

use super::*;
use crate::menu::MenuItem;

/// The least stretch, in seconds, over which what each track costs is said.
const COSTS_OVER: f64 = 0.5;

/// What each track costs, as the load's menu says it (`App::cost_lines`): shares of real
/// time, and what is being gathered for the next reading.
#[derive(Default)]
pub(crate) struct TrackCosts {
    pub tracks: Vec<(TrackId, f32)>,
    pub master: f32,
    gathering: Option<(std::time::Instant, moody_engine::Costs)>,
}

/// How many messages the status line keeps, and undo steps its history lists.
const HISTORY: usize = 20;
/// The run of `edit.undo_steps`: a line of the undo history.
const UNDO_STEPS: &str = "edit.undo_steps";
/// The longest line of the status line's menus: a message longer is cut with an ellipsis.
const LINE_CHARS: usize = 90;

fn cut(text: &str) -> String {
    match text.char_indices().nth(LINE_CHARS) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

/// A line of a menu that only says: choosing it closes the menu and runs nothing.
fn note(text: &str) -> (MenuItem, Value) {
    (MenuItem::Action { id: crate::context::NOTE, title: cut(text), shortcut: None, enabled: true }, Value::Null)
}

impl App {
    /// `t` as the top bar shows the playhead: bar.beat, then minutes:seconds.
    pub(super) fn position_text(&self, t: f64) -> String {
        let tempo = self.tempo();
        let (bar, within) = tempo.bar_at(tempo.beat_at(t));
        let signature = tempo.signature_at_bar(bar);
        format!(
            "{}.{}   {}:{:06.3}",
            bar + 1,
            (within * signature.beat_unit as f64 / 4.0) as u64 + 1,
            (t / 60.0) as u64,
            t % 60.0
        )
    }

    /// `t` as the ruler labels the edges of the range: bar.beat.
    pub(crate) fn ruler_position(&self, t: f64) -> String {
        let tempo = self.tempo();
        let (bar, within) = tempo.bar_at(tempo.beat_at(t));
        let signature = tempo.signature_at_bar(bar);
        format!("{}.{}", bar + 1, (within * signature.beat_unit as f64 / 4.0 + 1e-9) as u64 + 1)
    }

    /// How long the range from `start` to `end` is, in whole bars and beats (from 0).
    pub(crate) fn range_len(&self, start: f64, end: f64) -> (u64, u64) {
        let tempo = self.tempo();
        let signature = tempo.signature_at_bar(tempo.bar_at(tempo.beat_at(start)).0);
        let beats = tempo.beat_at(end) - tempo.beat_at(start);
        let bars = (beats / signature.bar_beats() + 1e-9).floor();
        let within = ((beats - bars * signature.bar_beats()).max(0.0) * signature.beat_unit as f64 / 4.0 + 1e-9) as u64;
        (bars as u64, within)
    }

    /// The status line (the design page, section `status`): the panels' buttons, the message
    /// with the room that is left, then pieces from the right edge. Those that come and go
    /// stand beside the message and take their room from it, so the standing ones never
    /// shift; when there is too little room for the message they give way, the last first.
    pub(super) fn status_line(&mut self, ui: &mut egui::Ui) {
        use crate::kit::status::{self as status, Part as Bit};
        let pointer = self.pointer_in(Part::Status, self.status);
        let line = ui.max_rect();
        self.settle_silent_hidden();
        // What the last action said joins the history the message's click lists.
        if !self.message.is_empty() && self.messages.last() != Some(&self.message) {
            // What the user was told is the thread a report is read along.
            log::info!("said: {}", self.message);
            self.messages.push(self.message.clone());
            if self.messages.len() > HISTORY {
                self.messages.remove(0);
            }
        }
        let (painter, t) = (ui.painter().clone(), self.theme.clone());
        let y = line.center().y;
        let mut toggle = None;

        // The two panels of the lower zone: that they are there, and which is shown.
        let mut x = line.left() + status::EDGE;
        let panels = [(Lower::Mixer, "Mixer", "view.toggle_mixer"), (Lower::Editor, "Editor", "view.toggle_editor")];
        for (n, (lower, name, command)) in panels.into_iter().enumerate() {
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, y - crate::panel::BUTTON_H / 2.0),
                egui::vec2(46.0, crate::panel::BUTTON_H),
            );
            x = rect.right() + 1.0;
            let shown = self.panel_shown(lower);
            crate::kit::button::text(&painter, &t, rect, name, crate::kit::State::hovered(rect, pointer.over), shown);
            // A dot: the panel lives in a window of its own.
            if self.out.of(lower).is_some() {
                let ink = if shown { t.accent } else { t.dim };
                painter.circle_filled(egui::pos2(rect.right() - 4.5, rect.top() + 4.5), 1.6, ink);
            }
            self.status_panels[n] = Some(rect);
            let key = self.key_label(command);
            let tip = format!("Show or hide the {}", name.to_lowercase());
            crate::kit::tooltip(ui, &t, &pointer, rect, (&tip, key.as_deref(), command));
            if pointer.press().is_some_and(|p| rect.contains(p)) {
                self.did(places::STATUS_PANEL, Kind::Click);
                toggle = Some(command);
            }
        }
        // The layout in use, and whether the window has changed from it; a click lists them.
        let (name, changed) = self.layout_chip();
        let mut parts = vec![Bit::Icon(Icon::Layout), Bit::Words { text: name, max: status::NAME_W, ink: None }];
        if changed {
            parts.push(Bit::Words { text: "· changed".into(), max: f32::INFINITY, ink: Some(t.dim) });
        }
        let w = status::width(&painter, &parts);
        let chip = egui::Rect::from_min_size(egui::pos2(x + 4.0, y - status::PIECE_H / 2.0), egui::vec2(w, status::PIECE_H));
        status::piece(&painter, &t, chip, &parts, crate::kit::State::at(chip, pointer.over, pointer.down), false);
        let tip = "Layout — what is open, where, and which headers";
        crate::kit::tooltip(
            ui,
            &t,
            &pointer,
            chip,
            (tip, self.key_label(crate::layouts::CHOOSE).as_deref(), crate::layouts::CHOOSE),
        );
        if pointer.over.is_some_and(|p| chip.contains(p)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let layouts = pointer.press().filter(|p| chip.contains(*p));
        if layouts.is_some() {
            self.did(places::STATUS_LAYOUT, Kind::Click);
        }
        x = chip.right();
        x += 4.0;
        painter.line_segment(
            [egui::pos2(x + 0.5, y - status::PIECE_H / 2.0), egui::pos2(x + 0.5, y + status::PIECE_H / 2.0)],
            egui::Stroke::new(1.0, t.line),
        );
        let message_left = x + 2.0;

        // The message: what stands in the way of hearing and recording, in the record colour,
        // first; then what was just done; then what is wrong with the files.
        let mut said: Vec<(String, egui::Color32)> = Vec::new();
        let plugins = self.plugins.loading();
        if self.output_missing() {
            said.push((WAITING.to_string(), t.armed));
        }
        if self.audio && self.engine.input_missing() {
            said.push(("no audio input — waiting for it".to_string(), t.armed));
        }
        if self.audio {
            said.extend(self.audio_notices().into_iter().map(|notice| (notice, t.armed)));
        }
        // What is heard is not the mix yet: said where it cannot be missed.
        if let Some((n, of)) = plugins.filter(|_| self.playing || self.recording.is_some()) {
            said.push((
                match of + 1 - n {
                    1 => "1 plug-in still loading — its slot plays dry".to_string(),
                    left => format!("{left} plug-ins still loading — their slots play dry"),
                },
                t.armed,
            ));
        }
        // Until they are back, an edit reaches one track of a group (D-7).
        if self.session.view().groups_suspended {
            let key = self.key_label("group.toggle_suspended").map(|k| format!(" ({k})")).unwrap_or_default();
            said.push((format!("edit groups suspended{key}"), t.accent));
        }
        if !self.message.is_empty() {
            said.push((self.message.clone(), t.text));
        }
        // While the trackpad plays drums, clicks and scrolls on it are not the pointer's.
        if let Some(says) = self.trackpad_status() {
            said.push((says, t.accent));
        }
        let problems = self.config_problems();
        if let Some(first) = problems.first() {
            let more = match problems.len() - 1 {
                0 => String::new(),
                n => format!(" (and {n} more)"),
            };
            said.push((format!("{first}{more}"), t.muted));
        }
        if let Some(why) = self.read_only() {
            said.push((why.to_string(), t.text));
        }

        // The pieces, left to right: those that come and go, then the standing ones.
        #[derive(Clone, Copy, PartialEq)]
        enum Act {
            None,
            Audio(usize),
            Costs,
            Capture,
            Dropouts,
            Comments,
            Task(Lower),
            Found,
            Undo,
            Loading,
            Update,
        }
        struct Piece {
            id: &'static str,
            parts: Vec<Bit>,
            act: Act,
            tip: (String, Option<String>, &'static str),
        }
        let mut pieces = Vec::new();
        // A new version: lit while it waits to be installed, dim when this copy can't install it.
        if let Some((version, can)) = self.update_waiting() {
            let (icon, said) = if can { (Bit::Lit(Icon::Update), "is ready") } else { (Bit::Icon(Icon::Update), "is out") };
            pieces.push(Piece {
                id: "update",
                parts: vec![icon],
                act: Act::Update,
                tip: (format!("Moody {version} {said}"), None, ""),
            });
        }
        let load = self.engine.load();
        let dropouts = load.xruns.saturating_sub(self.xruns_seen);
        if dropouts > 0 {
            let text = format!("{dropouts} dropout{}", if dropouts == 1 { "" } else { "s" });
            pieces.push(Piece {
                id: "dropouts",
                parts: vec![Bit::Words { text, max: f32::INFINITY, ink: Some(t.armed) }],
                act: Act::Dropouts,
                tip: ("Dropouts — a click sets the count back".into(), None, ""),
            });
        }
        let new = self.new_comments();
        if new > 0 {
            pieces.push(Piece {
                id: "comments",
                parts: vec![Bit::Icon(Icon::Comment), Bit::words(format!("{new} new"))],
                act: Act::Comments,
                tip: (
                    "Comments written by others since you last looked".into(),
                    self.key_label(crate::commentlist::WINDOW),
                    crate::commentlist::WINDOW,
                ),
            });
        }
        // What a task's window has to say while it is closed; a click opens it.
        if let Some((n, of)) = self.render_progress().filter(|_| !self.panel_shown(Lower::Render)) {
            pieces.push(Piece {
                id: "render",
                parts: vec![Bit::Icon(Icon::Render), Bit::words(format!("Rendering {n} of {of}"))],
                act: Act::Task(Lower::Render),
                tip: ("Render — a click opens its window".into(), self.key_label("render.panel"), "render.panel"),
            });
        }
        let offline = self.offline().len();
        if offline > 0 && !self.panel_shown(Lower::Media) {
            pieces.push(Piece {
                id: "offline",
                parts: vec![Bit::Words { text: format!("{offline} offline"), max: f32::INFINITY, ink: Some(t.armed) }],
                act: Act::Task(Lower::Media),
                tip: ("Audio files offline — a click opens Media files, which relinks them".into(), None, "media.panel"),
            });
        }
        if let Some((n, of)) = self.found_on_open().filter(|_| !self.panel_shown(Lower::Media)) {
            pieces.push(Piece {
                id: "found",
                parts: vec![Bit::words(format!("Found {n} of {of}: Relink"))],
                act: Act::Found,
                tip: (
                    "Missing files found near the project — a click relinks them, in one undo step".into(),
                    None,
                    "media.relink_found",
                ),
            });
        }
        if let Some((n, of)) = plugins {
            pieces.push(Piece {
                id: "plugins",
                parts: vec![Bit::Icon(Icon::Fx), Bit::Figures { text: format!("{n} of {of}"), room: format!("{of} of {of}") }],
                act: Act::Loading,
                tip: ("Plug-ins loading — a click lists them".into(), None, ""),
            });
        }
        if self.loader.waiting > 0 {
            let n = self.loader.waiting;
            pieces.push(Piece {
                id: "files",
                parts: vec![
                    Bit::Icon(Icon::Wave),
                    Bit::words(format!("loading {n} audio file{}", if n == 1 { "" } else { "s" })),
                ],
                act: Act::None,
                tip: ("Audio files loading".into(), None, ""),
            });
        }
        let input = self.engine.input();
        if input.is_some() {
            // How much a capture would bring back, while it would bring back any.
            let held = self.engine.capture_held().max(self.engine.midi_capture_held()).round() as u64;
            if held > 0 {
                pieces.push(Piece {
                    id: "capture",
                    parts: vec![
                        Bit::Icon(Icon::Capture),
                        Bit::Figures { text: format!("{}:{:02}", held / 60, held % 60), room: "00:00".into() },
                    ],
                    act: Act::Capture,
                    tip: ("Capture — keep as a take".into(), self.key_label("transport.capture"), "transport.capture"),
                });
            }
        }
        if let Some(title) = self.session.undo_title() {
            pieces.push(Piece {
                id: "undo",
                parts: vec![Bit::Icon(Icon::Undo), Bit::Name { text: title.to_string(), room: status::NAME_W }],
                act: Act::Undo,
                tip: (format!("Last undo step: {title} — a click lists the history"), self.key_label("edit.undo"), "edit.undo"),
            });
        }
        if let Some((name, rate, _)) = input {
            let mut parts = vec![Bit::Icon(Icon::Mic), Bit::Words { text: name.to_string(), max: status::DEVICE_W, ink: None }];
            // Its rate only when it is not the output's: then it is converted.
            if Some(rate) != self.engine.rate() {
                parts.push(Bit::Figures { text: format!("{} kHz", rate_text(rate)), room: format!("{} kHz", rate_text(rate)) });
            }
            parts.push(Bit::Bar { size: status::LEVEL, full: crate::kit::meter::part(self.input_db()) });
            // The latency while it is not measured: that is a thing to do.
            let latency = match (self.round_trip_now().0, self.key_label("audio.measure_latency")) {
                (Some(_), _) => String::new(),
                (None, Some(key)) => format!(" · latency not measured ({key})"),
                (None, None) => " · latency not measured".into(),
            };
            pieces.push(Piece {
                id: "input",
                parts,
                act: Act::Audio(1),
                tip: (format!("Input: {name}, {:.0} dB{latency}", self.input_db().max(-100.0)), None, ""),
            });
        }
        match (self.engine.device(), self.engine.rate()) {
            (Some(name), Some(rate)) => pieces.push(Piece {
                id: "output",
                parts: vec![
                    Bit::Icon(Icon::Speaker),
                    Bit::Words { text: name.to_string(), max: status::DEVICE_W, ink: None },
                    Bit::Figures { text: format!("{} kHz", rate_text(rate)), room: format!("{} kHz", rate_text(rate)) },
                ],
                act: Act::Audio(0),
                tip: (format!("Output: {name}"), None, ""),
            }),
            // Said in the message, where it cannot be missed.
            _ if self.output_missing() => {}
            _ => pieces.push(Piece {
                id: "output",
                parts: vec![Bit::Icon(Icon::Speaker), Bit::words("no audio output")],
                act: Act::Audio(0),
                tip: ("Output".into(), None, ""),
            }),
        }
        if self.engine.rate().is_some() {
            pieces.push(Piece {
                id: "load",
                parts: vec![
                    Bit::Bar { size: status::LOAD, full: load.average as f32 },
                    Bit::Figures { text: load_text(load.average), room: "100%".into() },
                ],
                act: Act::Costs,
                tip: ("DSP load — a click lists what each track costs".into(), None, ""),
            });
        }

        // The message keeps the room of its first words at least; pieces give way for it.
        let right = line.right() - status::EDGE;
        let least = status::message_width(&painter, &said).min(MESSAGE_LEAST);
        let mut widths: Vec<f32> = pieces.iter().map(|piece| status::width(&painter, &piece.parts)).collect();
        while !widths.is_empty() && right - widths.iter().sum::<f32>() - message_left < least {
            widths.pop();
        }
        pieces.truncate(widths.len());

        self.status_audio = [None; 3];
        self.status_capture = None;
        self.status_pieces.clear();
        self.status_pieces.push(("layout", chip));
        self.status_dropouts = None;
        let (mut act, mut named) = (Act::None, false);
        let mut x = right - widths.iter().sum::<f32>();
        let message = egui::Rect::from_x_y_ranges(message_left..=x, line.y_range());
        for (n, (piece, w)) in pieces.iter().zip(widths).enumerate() {
            let rect = egui::Rect::from_min_size(egui::pos2(x, y - status::PIECE_H / 2.0), egui::vec2(w, status::PIECE_H));
            x += w;
            let state = match piece.act {
                Act::None => crate::kit::State::Rest,
                _ => crate::kit::State::at(rect, pointer.over, pointer.down),
            };
            status::piece(&painter, &t, rect, &piece.parts, state, n > 0);
            self.status_pieces.push((piece.id, rect));
            let (name, key, action) = &piece.tip;
            crate::kit::tooltip(ui, &t, &pointer, rect, (name, key.as_deref(), action));
            let place = match piece.act {
                Act::None => places::STATUS_PIECE,
                Act::Audio(which) => {
                    self.status_audio[which] = Some(rect);
                    places::STATUS_AUDIO
                }
                Act::Costs => {
                    self.status_audio[2] = Some(rect);
                    places::STATUS_LOAD
                }
                Act::Capture => {
                    self.status_capture = Some(rect);
                    places::STATUS_CAPTURE
                }
                Act::Dropouts => {
                    self.status_dropouts = Some(rect);
                    places::STATUS_DROPOUTS
                }
                Act::Comments => places::STATUS_COMMENTS,
                Act::Task(_) => places::STATUS_TASK,
                Act::Found => places::STATUS_FOUND,
                Act::Undo => places::STATUS_UNDO,
                Act::Loading => places::STATUS_LOADING,
                Act::Update => places::STATUS_UPDATE,
            };
            if piece.act != Act::None && pointer.over.is_some_and(|p| rect.contains(p)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if pointer.press().is_some_and(|p| rect.contains(p)) {
                if piece.act == Act::None {
                    self.press_on(place);
                    named = true;
                } else {
                    self.did(place, Kind::Click);
                    act = piece.act;
                }
            }
        }

        let icon = self.status_pieces.iter().find(|(id, _)| *id == "update").map(|(_, r)| *r);
        self.update_icon_at(icon);

        // The message, whole in a tip when it was cut.
        if status::message(&painter, &t, message, &said) && pointer.over.is_some_and(|p| message.contains(p)) {
            let whole = said.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join("  ·  ");
            crate::kit::tooltip::show(ui, &pointer, message, ui.scope_id().with("status message"), |ui| {
                ui.set_max_width(status::TIP_W);
                ui.add(egui::Label::new(egui::RichText::new(whole).color(t.text).size(status::FONT)).wrap());
            });
        }

        let history = pointer.press().filter(|p| message.contains(*p) && act == Act::None && !named);
        if let Some(command) = toggle {
            self.run_command(command, Value::Null);
        } else if layouts.is_some() {
            self.open_context_on(chip.left_top(), crate::context::Target::Layouts);
        } else if let Some(p) = history {
            self.did(places::STATUS_MESSAGE, Kind::Click);
            self.open_context_on(egui::pos2(p.x, message.top()), crate::context::Target::Messages);
        } else {
            match act {
                Act::Audio(_) => self.open_settings_at(crate::settingswindow::Place::Audio),
                Act::Capture => self.run_command("transport.capture", Value::Null),
                Act::Dropouts => self.xruns_seen = load.xruns,
                Act::Comments => self.open_comment_window(),
                Act::Task(lower) => self.open_task(lower),
                Act::Found => self.run_command("media.relink_found", Value::Null),
                Act::Undo => self.open_status_menu("undo", crate::context::Target::UndoHistory),
                Act::Loading => self.open_status_menu("plugins", crate::context::Target::Loading),
                Act::Costs => self.open_status_menu("load", crate::context::Target::Costs),
                Act::Update => {
                    let icon = self.status_pieces.iter().find(|(id, _)| *id == "update").map(|(_, r)| *r);
                    if let Some(icon) = icon {
                        self.toggle_update_card(icon);
                    }
                }
                Act::None => {
                    if pointer.press().is_some() && !named {
                        self.press_on(places::STATUS_REST);
                    }
                }
            }
        }
    }

    /// Opens `target`'s menu over the status line's piece `id`.
    fn open_status_menu(&mut self, id: &str, target: crate::context::Target) {
        let at = self.status_pieces.iter().find(|(piece, _)| *piece == id).map_or(self.status.left_top(), |(_, r)| r.left_top());
        self.open_context_on(at, target);
    }

    /// The status line's menu of the last messages, the newest first: lines that only say.
    /// While tracks' MIDI is silent it starts with a way to give each an instrument, and to
    /// hide that word: the message is where it is said.
    pub(crate) fn message_history_lines(&self) -> Vec<(MenuItem, Value)> {
        let mut lines = self.silent_midi_lines();
        lines.extend(self.messages.iter().rev().map(|text| note(text)));
        if self.messages.is_empty() {
            lines.push(note("No messages yet"));
        }
        lines
    }

    /// The status line's undo history: a line per step undo can take back, the next first;
    /// each takes back that step and every one after it. The last opens the History window.
    pub(crate) fn undo_lines(&self) -> Vec<(MenuItem, Value)> {
        let key = self.key_label("edit.undo");
        let titles = self.session.undo_titles();
        let line = |(n, title): (usize, &&str)| {
            let title = cut(&format!("Undo {title}"));
            let shortcut = if n == 0 { key.clone() } else { None };
            (MenuItem::Action { id: UNDO_STEPS, title, shortcut, enabled: true }, json!({ "steps": n + 1 }))
        };
        let mut lines: Vec<(MenuItem, Value)> = titles.iter().enumerate().take(HISTORY).map(line).collect();
        let title = "Show the whole history".to_string();
        let shortcut = self.key_label(crate::historywindow::TOGGLE);
        lines.push((MenuItem::Separator, Value::Null));
        lines.push((MenuItem::Action { id: crate::historywindow::TOGGLE, title, shortcut, enabled: true }, Value::Null));
        lines
    }

    /// The status line's list of the plug-ins loading: lines that only say.
    pub(crate) fn loading_lines(&self) -> Vec<(MenuItem, Value)> {
        let line = |(_, name, ready): (moody_model::FxId, String, bool)| {
            note(&format!("{name} — {}", if ready { "loaded" } else { "loading" }))
        };
        self.plugins.loading_list().into_iter().map(line).collect()
    }

    /// The status line's list of what each track costs, the costliest first, each with its
    /// share of real time where a menu line has its key; then the master, and a way on to
    /// Settings › Audio. Read again every frame it is open, as the load is.
    pub(crate) fn cost_lines(&self) -> Vec<(MenuItem, Value)> {
        let share = |s: f32| match s * 100.0 {
            0.0 => "0%".to_string(),
            p if p < 0.1 => "<0.1%".to_string(),
            p if p < 10.0 => format!("{p:.1}%"),
            p => format!("{p:.0}%"),
        };
        let said = |title: String, s: f32| {
            (
                MenuItem::Action { id: crate::context::NOTE, title: cut(&title), shortcut: Some(share(s)), enabled: true },
                Value::Null,
            )
        };
        let project = self.session.project();
        let mut tracks: Vec<_> = self.costs.tracks.iter().filter_map(|(id, s)| Some((project.track(*id)?, *s))).collect();
        // The costliest first; tracks that cost alike stay in the order of the tree.
        tracks.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut lines: Vec<_> = tracks.into_iter().map(|(track, s)| said(track.props.name.clone(), s)).collect();
        if lines.is_empty() {
            lines.push(note("Nothing has played yet"));
        }
        lines.push(said("Master".into(), self.costs.master));
        lines.push((MenuItem::Separator, Value::Null));
        let title = "Audio settings…".to_string();
        lines.push((MenuItem::Action { id: "audio.panel", title, shortcut: None, enabled: true }, Value::Null));
        lines
    }

    /// Takes what the audio thread spent on each track since the last frame, and says it
    /// as a share of real time over the last half second or more: of the sound mixed, or
    /// of the time gone by while little was (so that a stop brings every share down).
    pub(super) fn update_costs(&mut self) {
        let taken = self.engine.take_costs();
        let costs = &mut self.costs;
        let gathering = costs.gathering.get_or_insert_with(|| (std::time::Instant::now(), moody_engine::Costs::default()));
        let sum = &mut gathering.1;
        for (id, secs) in taken.tracks {
            match sum.tracks.iter_mut().find(|(t, _)| *t == id) {
                Some((_, s)) => *s += secs,
                None => sum.tracks.push((id, secs)),
            }
        }
        sum.master += taken.master;
        sum.mixed += taken.mixed;
        let over = sum.mixed.max(gathering.0.elapsed().as_secs_f64());
        if over < COSTS_OVER {
            return;
        }
        let Some((_, sum)) = costs.gathering.take() else { return };
        costs.tracks = sum.tracks.into_iter().map(|(id, secs)| (id, (secs / over) as f32)).collect();
        costs.master = (sum.master / over) as f32;
    }

    /// The input's level as the status line and the settings window say it, in dB.
    pub(crate) fn input_db(&self) -> f32 {
        20.0 * self.input_peak.max(1e-5).log10()
    }

    /// What a frame costs and how long the start took, in ms: said in the settings window.
    pub(crate) fn diagnostics(&self) -> (f32, f32) {
        (self.cpu_ms, self.startup_ms.unwrap_or(0.0))
    }
}
