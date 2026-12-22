//! The Properties window (the design page's `info`): what the selected item is made of.
//! There is one, a small window of its own that follows the selection and stays open while
//! the main window is worked in. It holds nothing: every frame it says what the project
//! says. Read only so far. Under an audio item's own block stands its file's, whose last
//! line leads to the items that play the file (`media.select_items`).

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::overlays as places;
use crate::mediapanel::State;
use crate::mixer::db_text;
use crate::pointer::Part;
use crate::theme::Theme;
use eframe::egui::{self, Align2, FontId, Rect, pos2, vec2};
use moody_model::{Fade, Item, ItemRef, Source, SourceId};
use std::path::{Path, PathBuf};

pub(crate) const PROPERTIES: &str = "item.properties";
pub(crate) const SELECT_ITEMS: &str = "media.select_items";
pub(crate) const REVEAL: &str = "media.reveal";
pub(crate) const WIDTH: f32 = 300.0;
const ROW_H: f32 = 20.0;
const PAD: f32 = 12.0;
/// Where a line's value starts, past its label.
const VALUE_X: f32 = 74.0;

/// The window, while the app runs.
#[derive(Default)]
pub(crate) struct Properties {
    pub(crate) open: bool,
    /// Where its lines and its frame were drawn, while it is inside the main window.
    rect: Option<Rect>,
    frame: Option<Rect>,
    /// Where the line that leads to a file's items was drawn, and the file.
    link: Option<(Rect, SourceId)>,
    /// Where "Find…" of an offline file was drawn, and the file.
    find: Option<(Rect, SourceId)>,
    /// Where the button that shows a file in the Finder was drawn, and the file.
    reveal: Option<(Rect, SourceId)>,
    /// The size of the file last asked about, by its path: asked once, not every frame.
    size: Option<(PathBuf, Option<u64>)>,
}

/// A line of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    /// The name of a block.
    Heading(&'static str),
    Value(&'static str, String),
    /// A value that is pressed: the items that play the file.
    Link(&'static str, String, SourceId),
    /// The part of its file an item plays, as shares of the file's length.
    Part(f32, f32),
    /// "Find…", that looks for a missing file.
    Find(SourceId),
    /// The folder a file is in, with a button that shows the file in the Finder.
    Folder(String, SourceId),
    /// Said alone: that nothing is selected.
    Note(String),
}

/// Minutes, seconds and milliseconds.
fn clock(t: f64) -> String {
    let t = t.max(0.0);
    format!("{}:{:06.3}", (t / 60.0) as u64, t % 60.0)
}

fn fade(fade: &Fade) -> String {
    if fade.len > 0.0 { format!("{:.0} ms", fade.len * 1000.0) } else { "none".to_string() }
}

/// A file's size as the Finder says it.
fn size_text(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => format!("{:.2} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.1} MB", b / 1e6),
        b if b >= 1e3 => format!("{:.0} kB", b / 1e3),
        _ => format!("{bytes} bytes"),
    }
}

fn rate_text(rate: u32) -> String {
    format!("{} kHz", rate as f64 / 1000.0)
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl App {
    /// `item.properties`: ⌘I shows the window and closes it again; the item's menu shows it.
    pub(crate) fn properties_command(&mut self, open: bool) {
        self.properties.open = open || !self.properties.open;
    }

    /// Where the window was drawn, while it is drawn inside the main window (as it is
    /// where there cannot be a second one, and in the tests).
    pub fn properties_rect(&self) -> Option<Rect> {
        self.properties.rect.filter(|rect| self.properties.open && rect.is_positive())
    }

    pub fn properties_shown(&self) -> bool {
        self.properties.open
    }

    /// Where the line that leads to the file's items is, while the window is inside the main one.
    pub fn properties_link(&self) -> Option<Rect> {
        self.properties.link.filter(|_| self.properties.open).map(|(rect, _)| rect)
    }

    /// Where "Find…" of an offline file is, while the window is inside the main one.
    pub fn properties_find(&self) -> Option<Rect> {
        self.properties.find.filter(|_| self.properties.open).map(|(rect, _)| rect)
    }

    /// Where the button that shows the file in the Finder is, while the window is inside the main one.
    pub fn properties_reveal(&self) -> Option<Rect> {
        self.properties.reveal.filter(|_| self.properties.open).map(|(rect, _)| rect)
    }

    /// `media.reveal`: shows a file in the Finder. Without a file named it is the selected item's.
    pub(crate) fn reveal_file(&mut self, source: Option<SourceId>) {
        let project = self.session.project();
        let selected =
            self.session.view().selection.items.iter().filter_map(|id| project.item(*id)).find_map(|i| i.item.source());
        let Some(source) = source.or(selected).and_then(|id| project.source(id)) else {
            self.message = "select an item that plays a file, or name the file".into();
            return;
        };
        let (id, path) = (source.id, source.path.clone());
        if self.is_offline(id) {
            self.message = "the file is offline: Find… looks for it".into();
            return;
        }
        let file = self.store().map_or_else(|| PathBuf::from(&path), |store| store.resolve(&path));
        self.reveal(file);
    }

    /// The items that play a file, in the order of time.
    fn items_playing(&self, source: SourceId) -> Vec<(f64, moody_model::ItemId)> {
        let project = self.session.project();
        let items = project.all_tracks().into_iter().flat_map(|track| track.items());
        let mut found: Vec<_> = items.filter(|item| item.source() == Some(source)).map(|item| (item.start, item.id)).collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }

    /// `media.select_items`: selects the items that play a file and puts the playhead on the
    /// first. Without a file named it is the selected item's.
    pub(crate) fn select_items_of(&mut self, source: Option<SourceId>) {
        let project = self.session.project();
        let selected =
            self.session.view().selection.items.iter().filter_map(|id| project.item(*id)).find_map(|i| i.item.source());
        let Some(source) = source.or(selected) else {
            self.message = "select an item that plays a file, or name the file".into();
            return;
        };
        let found = self.items_playing(source);
        let Some((first, _)) = found.first().copied() else {
            self.message = "no item plays that file".into();
            return;
        };
        let view = self.session.view_mut();
        (view.selection.items, view.cursor) = (found.iter().map(|(_, id)| *id).collect(), first);
    }

    /// The block of an item's file: what it is, where it is and what plays it.
    fn file_block(&self, source: &Source, lines: &mut Vec<Line>) {
        let state = self.media_rows().into_iter().find(|row| row.source.id == source.id).map(|row| row.state);
        let file = self.store().map_or_else(|| PathBuf::from(&source.path), |store| store.resolve(&source.path));
        let name = file.file_name().map_or(source.path.clone(), |n| n.to_string_lossy().to_string());
        let offline = matches!(state, Some(State::Offline(_)));
        lines.push(Line::Heading("File"));
        lines.push(Line::Value("Name", name));
        let stands = match &state {
            Some(State::Offline(why)) => format!("offline: {why}"),
            Some(State::Outside) => "outside the project".to_string(),
            _ => "in the project".to_string(),
        };
        lines.push(Line::Value("Where", stands));
        if let Some(folder) = file.parent() {
            let folder = folder.to_string_lossy().to_string();
            let home = std::env::var("HOME").ok().filter(|home| !home.is_empty() && folder.starts_with(home.as_str()));
            let folder = home.map_or(folder.clone(), |home| format!("~{}", &folder[home.len()..]));
            lines.push(if offline { Line::Value("Was in", folder) } else { Line::Folder(folder, source.id) });
        }
        let kind = file.extension().map(|e| e.to_string_lossy().to_uppercase());
        let channels = match source.channels {
            1 => "mono".to_string(),
            2 => "stereo".to_string(),
            n => format!("{n} channels"),
        };
        let format = kind.into_iter().chain([rate_text(source.rate), channels]).collect::<Vec<_>>().join(" · ");
        lines.push(Line::Value("Format", format));
        // Its rate is not the device's: the engine converts it as it plays.
        if let Some(rate) = self.engine.rate().filter(|rate| *rate != source.rate && !offline) {
            lines.push(Line::Value("Played", format!("converted to {}", rate_text(rate))));
        }
        lines.push(Line::Value("Length", clock(source.frames as f64 / source.rate.max(1) as f64)));
        if let Some(size) = self.properties.size.as_ref().filter(|(asked, _)| *asked == file).and_then(|(_, size)| *size) {
            lines.push(Line::Value("Size", size_text(size)));
        }
        lines.push(Line::Link("Used by", count(self.items_playing(source.id).len(), "item"), source.id));
        if offline {
            lines.push(Line::Find(source.id));
        }
    }

    /// The File block of a file, as the foot of Media files has it.
    pub(crate) fn file_lines(&self, source: SourceId) -> Vec<Line> {
        let mut lines = Vec::new();
        if let Some(source) = self.session.project().source(source) {
            self.file_block(source, &mut lines);
        }
        lines
    }

    /// The file of the one item selected, when it plays one.
    fn properties_file(&self) -> Option<PathBuf> {
        let project = self.session.project();
        let mut items = self.session.view().selection.items.iter().filter_map(|id| project.item(*id));
        let (one, None) = (items.next()?, items.next()) else { return None };
        let source = project.source(one.item.source()?)?;
        Some(self.store().map_or_else(|| PathBuf::from(&source.path), |store| store.resolve(&source.path)))
    }

    /// A place and a length, in bars and in time.
    fn at_text(&self, t: f64) -> String {
        format!("{} · {}", self.ruler_position(t), clock(t))
    }

    fn length_text(&self, start: f64, end: f64) -> String {
        let (bars, beats) = self.range_len(start, end);
        let musical = match (bars, beats) {
            (0, beats) => count(beats as usize, "beat"),
            (bars, 0) => count(bars as usize, "bar"),
            (bars, beats) => format!("{} {}", count(bars as usize, "bar"), count(beats as usize, "beat")),
        };
        format!("{musical} · {}", clock(end - start))
    }

    /// The name an item goes by: its own, else its file's, as the timeline labels it.
    pub(crate) fn item_name(&self, item: &Item) -> String {
        let source = item.source().and_then(|id| self.session.project().source(id));
        let stem = || source.and_then(|s| Path::new(&s.path).file_stem().map(|n| n.to_string_lossy().to_string()));
        item.name.clone().or_else(stem).unwrap_or_else(|| if item.is_midi() { "MIDI" } else { "Click" }.to_string())
    }

    fn one_item(&self, found: ItemRef) -> Vec<Line> {
        let item = found.item;
        let mut lines = vec![
            Line::Heading(if item.is_midi() { "Item, MIDI" } else { "Item" }),
            Line::Value("Name", self.item_name(item)),
            Line::Value("Track", found.track.props.name.clone()),
            Line::Value("Start", self.at_text(item.start)),
            Line::Value("End", self.at_text(item.end())),
            Line::Value("Length", self.length_text(item.start, item.end())),
        ];
        if found.track.lanes.len() > 1 {
            lines.push(Line::Value("Take lane", found.lane.name.clone()));
        }
        if let Some(midi) = item.midi() {
            let notes = &midi.clip.notes;
            let pitches = notes.iter().map(|n| n.pitch);
            let range = match (pitches.clone().min(), pitches.max()) {
                (Some(low), Some(high)) if low != high => {
                    format!(", {} to {}", crate::editor::pitch_name(low), crate::editor::pitch_name(high))
                }
                (Some(only), _) => format!(", {}", crate::editor::pitch_name(only)),
                _ => String::new(),
            };
            lines.push(Line::Value("Notes", format!("{}{range}", notes.len())));
            let channels: std::collections::BTreeSet<u8> =
                notes.iter().map(|n| n.ch).chain(midi.clip.controls.iter().map(|c| c.ch)).collect();
            let channels: Vec<String> = channels.iter().map(|ch| (ch + 1).to_string()).collect();
            lines.push(Line::Value("Channels", if channels.is_empty() { "none".into() } else { channels.join(", ") }));
        }
        if let Some(source) = item.source().and_then(|id| self.session.project().source(id)) {
            let secs = source.frames as f64 / source.rate.max(1) as f64;
            // Where in the file it starts and ends: by its warp when it has one.
            let from = item.source_at(item.start).or(item.offset()).unwrap_or(0.0);
            let to = item.source_at(item.end() - 1e-9).unwrap_or(from + item.len);
            let (from, to) = (from.min(to), from.max(to));
            lines.push(Line::Value("Plays", format!("{} to {} of {}", clock(from), clock(to), clock(secs))));
            if secs > 0.0 {
                lines.push(Line::Part((from / secs).clamp(0.0, 1.0) as f32, (to / secs).clamp(0.0, 1.0) as f32));
            }
        }
        if !item.is_midi() {
            lines.push(Line::Value("Gain", format!("{} dB", db_text(item.gain_db))));
            lines.push(Line::Value("Fades", format!("in {} · out {}", fade(&item.fade_in), fade(&item.fade_out))));
            if item.transpose != 0.0 {
                lines.push(Line::Value("Pitch", format!("{:+.2} semitones, its length kept", item.transpose)));
            }
            if !item.stretch_mode.is_general() {
                lines.push(Line::Value("Stretched as", item.stretch_mode.name().into()));
            }
        }
        let done =
            [(item.mute, "muted"), (item.reversed, "reversed"), (item.rendered, "rendered"), (item.varispeed, "varispeed")];
        let done: Vec<&str> = done.into_iter().filter(|(is, _)| *is).map(|(_, what)| what).collect();
        if !done.is_empty() {
            lines.push(Line::Value("Done to it", done.join(", ")));
        }
        if let Some(source) = item.source().and_then(|id| self.session.project().source(id)) {
            self.file_block(source, &mut lines);
        }
        lines
    }

    /// What the window says now: about the one item selected, about several, or that
    /// there is none.
    pub(crate) fn properties_lines(&self) -> Vec<Line> {
        let project = self.session.project();
        let items: Vec<ItemRef> = self.session.view().selection.items.iter().filter_map(|id| project.item(*id)).collect();
        match items.as_slice() {
            [] => vec![Line::Note("No item is selected.".to_string())],
            [one] => self.one_item(ItemRef { track: one.track, lane: one.lane, item: one.item }),
            many => {
                let start = many.iter().map(|i| i.item.start).fold(f64::INFINITY, f64::min);
                let end = many.iter().map(|i| i.item.end()).fold(0.0, f64::max);
                let together: f64 = many.iter().map(|i| i.item.len).sum();
                let files: std::collections::BTreeSet<_> = many.iter().filter_map(|i| i.item.source()).collect();
                let offline = files.iter().filter(|id| self.is_offline(**id)).count();
                let files = match offline {
                    0 => count(files.len(), "file"),
                    n => format!("{}, {n} offline", count(files.len(), "file")),
                };
                vec![
                    Line::Heading("Items"),
                    Line::Value("Selected", count(many.len(), "item")),
                    Line::Value("From", self.at_text(start)),
                    Line::Value("To", self.at_text(end)),
                    Line::Value("Together", clock(together)),
                    Line::Value("They play", files),
                ]
            }
        }
    }

    /// A press on the window while it is inside the main one: it is the window's, and what
    /// lies under it does not get it. Asked before the parts under it ask.
    pub(crate) fn properties_pointer(&mut self) {
        let Some(frame) = self.properties.frame.filter(|_| self.properties.open) else { return };
        let pointer = self.pointer_in(Part::Properties, frame);
        if let Some(p) = pointer.press() {
            self.properties_press(p);
        }
    }

    fn properties_press(&mut self, p: egui::Pos2) {
        if let Some((_, source)) = self.properties.reveal.filter(|(rect, _)| rect.contains(p)) {
            self.did(places::PROPS_REVEAL, Kind::Click);
            return self.run_command(REVEAL, serde_json::json!({ "source": source.to_string() }));
        }
        if let Some((_, source)) = self.properties.find.filter(|(rect, _)| rect.contains(p)) {
            self.did(places::PROPS_FIND, Kind::Click);
            return self.run_command(crate::mediapanel::FIND_FILE, serde_json::json!({ "source": source.to_string() }));
        }
        match self.properties.link.filter(|(rect, _)| rect.contains(p)) {
            Some((_, source)) => {
                self.did(places::PROPS_USED, Kind::Click);
                self.select_items_of(Some(source));
            }
            None => self.press_on(places::PROPS_REST),
        }
    }

    /// Shows the window while it is open: a window of the system's where there can be one,
    /// else one inside the main window.
    pub(crate) fn properties_ui(&mut self, ctx: &egui::Context) {
        if !self.properties.open {
            (self.properties.rect, self.properties.frame, self.properties.link, self.properties.find) = (None, None, None, None);
            self.properties.reveal = None;
            return;
        }
        let file = self.properties_file();
        if self.properties.size.as_ref().map(|(asked, _)| asked) != file.as_ref() {
            self.properties.size = file.map(|file| {
                let size = std::fs::metadata(&file).ok().map(|m| m.len());
                (file, size)
            });
        }
        let lines = self.properties_lines();
        let height = lines_height(lines.len());
        let theme = self.theme.clone();
        let embedded = ctx.embed_viewports();
        type Pressed = Option<(Rect, SourceId)>;
        let draw = |ui: &mut egui::Ui| -> (Rect, Pressed, Pressed, Pressed) {
            let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, height), egui::Sense::hover());
            let painter = ui.painter();
            if !embedded {
                painter.rect_filled(ui.ctx().content_rect(), 0.0, theme.panel);
            }
            let hits = draw_lines(painter, &theme, rect, &lines);
            (rect, hits.link, hits.find, hits.reveal)
        };
        let mut close = false;
        if embedded {
            // Inside the main window it starts at the right of the lanes, clear of the headers.
            let lanes = self.layout().lanes;
            let mut open = true;
            let window = egui::Window::new("Properties")
                .default_pos(pos2(lanes.right() - WIDTH - 40.0, lanes.top() + 24.0))
                .resizable(false)
                .collapsible(false)
                .fade_in(false)
                .open(&mut open);
            let shown = window.show(ctx, draw);
            self.properties.frame = shown.as_ref().map(|shown| shown.response.rect);
            let drawn = shown.and_then(|shown| shown.inner);
            self.properties.rect = drawn.map(|(rect, ..)| rect);
            (self.properties.link, self.properties.find) = (drawn.and_then(|d| d.1), drawn.and_then(|d| d.2));
            self.properties.reveal = drawn.and_then(|d| d.3);
            close = !open;
        } else {
            let bar_h = if self.title_bar { crate::titlebar::HEIGHT } else { 0.0 };
            let builder = self
                .dressed(egui::ViewportBuilder::default())
                .with_title("Properties")
                .with_inner_size([WIDTH, height.max(120.0) + bar_h])
                .with_resizable(false);
            let id = egui::ViewportId::from_hash_of("properties");
            let (mut draw, mut link, mut find, mut reveal, mut press) = (Some(draw), None, None, None, None);
            let mut bar = None;
            ctx.show_viewport_immediate(id, builder, |ui, _| {
                // The main window's bar, where it has one: the system's lights over its left end.
                if bar_h > 0.0 && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), bar_h), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, theme.panel);
                    crate::titlebar::draw(ui.painter(), &theme, rect, "Properties");
                    bar = Some(rect);
                }
                if let Some(draw) = draw.take() {
                    (_, link, find, reveal) = draw(ui);
                }
                press = crate::pointer::press_in(ui);
                // Its own close button, and the key that opened it while it has the keys.
                close = ui.input(|i| i.viewport().close_requested() || (i.modifiers.command && i.key_pressed(egui::Key::I)));
            });
            // The main window's pointer does not reach a window of its own: its press is read there.
            (self.properties.rect, self.properties.frame, self.properties.link, self.properties.find) = (None, None, link, find);
            self.properties.reveal = reveal;
            let pressed = |p: &egui::Pos2| [link, find, reveal].iter().flatten().any(|(rect, _)| rect.contains(*p));
            if let Some(p) = press.filter(pressed) {
                self.properties_press(p);
            } else if press.is_some_and(|p| bar.is_some_and(|bar| bar.contains(p))) {
                // It moves the window, as the main one's bar does (`titlebar.rs`).
                self.press_on(crate::gestures::overlays::TITLE_BAR);
                self.does(Kind::Drag);
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::StartDrag);
            }
        }
        if close {
            self.properties.open = false;
        }
    }
}

/// Where a block's lines can be pressed, as they were drawn: the line that leads to a
/// file's items, "Find…" of a missing one, and the button that shows it in the Finder.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hits {
    pub(crate) link: Option<(Rect, SourceId)>,
    pub(crate) find: Option<(Rect, SourceId)>,
    pub(crate) reveal: Option<(Rect, SourceId)>,
}

/// Draws `lines` in `rect`, from `PAD` under its top: the Properties window, and the File
/// block at the foot of Media files.
pub(crate) fn draw_lines(painter: &egui::Painter, theme: &Theme, rect: Rect, lines: &[Line]) -> Hits {
    let (body, small) = (FontId::proportional(11.5), FontId::proportional(10.0));
    let (mut link, mut find, mut reveal) = (None, None, None);
    let mut y = rect.top() + PAD;
    for line in lines {
        let mid = y + ROW_H * 0.5;
        let left = rect.left() + PAD;
        let room = rect.right() - PAD - (left + VALUE_X);
        match line {
            Line::Heading(name) => {
                // A block after the first stands apart from the one above it.
                if y > rect.top() + PAD {
                    painter.hline(left..=rect.right() - PAD, y + 1.0, egui::Stroke::new(1.0, theme.line));
                }
                painter.text(pos2(left, mid + 1.0), Align2::LEFT_CENTER, name.to_uppercase(), small.clone(), theme.dim);
            }
            Line::Value(..) | Line::Folder(..) => {
                let (label, value) = match line {
                    Line::Value(label, value) => (*label, value),
                    Line::Folder(value, _) => ("Folder", value),
                    _ => unreachable!(),
                };
                // The folder ends in its button, which the value keeps clear of.
                let room = match line {
                    Line::Folder(_, source) => {
                        let button = Rect::from_center_size(pos2(rect.right() - PAD - 9.0, mid), vec2(18.0, 18.0));
                        let look = theme.icon_button(crate::kit::State::Rest, None);
                        crate::kit::button::icon(painter, button, crate::kit::Icon::Open, look);
                        reveal = Some((button, *source));
                        room - 24.0
                    }
                    _ => room,
                };
                painter.text(pos2(left, mid), Align2::LEFT_CENTER, label, body.clone(), theme.dim);
                // One too long ends in an ellipsis; a folder keeps its end, where it differs.
                let mut job = egui::text::LayoutJob::simple_singleline(value.clone(), body.clone(), theme.text);
                job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                let mut galley = painter.layout_job(job);
                if galley.elided && value.contains('/') {
                    let mut from: Vec<char> = value.chars().collect();
                    while from.len() > 1 && galley.elided {
                        from.remove(0);
                        let text = format!("…{}", from.iter().collect::<String>());
                        let mut job = egui::text::LayoutJob::simple_singleline(text, body.clone(), theme.text);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        galley = painter.layout_job(job);
                    }
                }
                painter.galley(pos2(left + VALUE_X, mid - galley.size().y * 0.5), galley, theme.text);
            }
            Line::Link(label, value, source) => {
                painter.text(pos2(left, mid), Align2::LEFT_CENTER, *label, body.clone(), theme.dim);
                let at = pos2(left + VALUE_X, mid);
                let drawn = painter.text(at, Align2::LEFT_CENTER, value, body.clone(), theme.accent);
                painter.hline(drawn.x_range(), drawn.bottom() - 1.0, egui::Stroke::new(1.0, theme.accent));
                link = Some((drawn.expand2(vec2(4.0, 3.0)), *source));
            }
            Line::Part(from, to) => {
                let whole = Rect::from_min_max(pos2(left + VALUE_X, mid - 3.0), pos2(rect.right() - PAD, mid + 3.0));
                painter.rect_filled(whole, 2.0, theme.line);
                let x = |share: f32| whole.left() + whole.width() * share;
                let part = Rect::from_min_max(pos2(x(*from), whole.top()), pos2(x(*to).max(x(*from) + 2.0), whole.bottom()));
                painter.rect_filled(part, 2.0, theme.accent);
            }
            Line::Find(source) => {
                let at = pos2(left + VALUE_X, mid);
                let drawn = painter.text(at, Align2::LEFT_CENTER, "Find…", body.clone(), theme.accent);
                painter.hline(drawn.x_range(), drawn.bottom() - 1.0, egui::Stroke::new(1.0, theme.line));
                let after = pos2(drawn.right() + 8.0, mid);
                painter.text(after, Align2::LEFT_CENTER, "near the project first", small.clone(), theme.dim);
                find = Some((drawn.expand2(vec2(4.0, 3.0)), *source));
            }
            Line::Note(words) => {
                painter.text(pos2(left, mid), Align2::LEFT_CENTER, words, body.clone(), theme.dim);
            }
        }
        y += ROW_H;
    }
    Hits { link, find, reveal }
}

/// How tall `draw_lines` draws `n` lines.
pub(crate) fn lines_height(n: usize) -> f32 {
    2.0 * PAD + n as f32 * ROW_H
}
