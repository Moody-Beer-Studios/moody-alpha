//! The lower zone's frame (DESIGN §3): what every panel in it shares. The zone shows one
//! panel at a time under the timeline, as tall as it was dragged; its top edge is the grip
//! that resizes it, and a double click there gives it back its height. A panel is only its
//! content: each frame it is given the zone's rect and painter, and takes the pointer, lays
//! out and draws inside them. How a list in it scrolls is `scroll.rs`.
//!
//! A new panel is a variant of `Lower` (its `name` and `ALL`), an arm in `lower_panel`, and
//! a command that toggles it.

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::panels::{CLOSE, GRIP, TO_WINDOW};
use crate::mixer::MIN_LOWER_H;
use crate::theme::Theme;
use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

/// What the lower zone shows: one panel at a time (DESIGN §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lower {
    /// The mixer (`mixer/`).
    Mixer,
    /// The Render panel (`render.rs`).
    Render,
    /// The Media panel (`mediapanel.rs`).
    Media,
    /// The MIDI editor: piano roll or drum grid (`editor/`).
    Editor,
    /// The Arrangement panel (`arrpanel.rs`).
    Arrangement,
    /// The undo history (`historywindow.rs`).
    History,
}

impl Lower {
    pub const ALL: [Lower; 6] = [Lower::Mixer, Lower::Render, Lower::Media, Lower::Editor, Lower::Arrangement, Lower::History];

    /// As the view file keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Lower::Mixer => "mixer",
            Lower::Render => "render",
            Lower::Media => "media",
            Lower::Editor => "editor",
            Lower::Arrangement => "arrangement",
            Lower::History => "history",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        // The click's bars were a panel of their own; they are a view of the Editor now.
        if name == "click" {
            return Some(Lower::Editor);
        }
        Self::ALL.into_iter().find(|lower| lower.name() == name)
    }

    /// The panels that can live in a window of their own (`panelwindow.rs`), and which: the
    /// mixer and the Editor, then the tasks.
    pub fn slot(self) -> Option<usize> {
        match self {
            Lower::Mixer => Some(0),
            Lower::Editor => Some(1),
            Lower::Render => Some(2),
            Lower::Media => Some(3),
            Lower::Arrangement => Some(4),
            Lower::History => Some(5),
        }
    }

    /// A task (the design page's `lower`): opened, used and closed, always in a window of its
    /// own, never in the lower zone. Nothing in it follows the playhead.
    pub fn task(self) -> bool {
        matches!(self, Lower::Render | Lower::Media | Lower::Arrangement | Lower::History)
    }

    /// Its window's title.
    pub fn title(self) -> &'static str {
        match self {
            Lower::Mixer => "Mixer",
            Lower::Editor => "Editor",
            Lower::Render => "Render",
            Lower::Media => "Media files",
            Lower::Arrangement => "Arrangement",
            Lower::History => "Undo history",
        }
    }

    /// The other of the two that share the dock.
    pub fn other(self) -> Option<Lower> {
        match self {
            Lower::Mixer => Some(Lower::Editor),
            Lower::Editor => Some(Lower::Mixer),
            _ => None,
        }
    }
}

/// The lower zone's height until it is dragged.
// As tall as it was before the mixer and the Editor got a first line, and that line.
pub(crate) const LOWER_H: f32 = 384.0;
/// What the timeline keeps of the window however tall the lower zone is dragged.
const KEEP_TIMELINE: f32 = 300.0;
/// The band at the zone's top edge that is dragged to resize it.
pub(crate) const GRIP_H: f32 = 5.0;
/// The margin of a panel's content inside the zone (not the mixer's, whose strips reach
/// its edges).
pub(crate) const PAD: f32 = 8.0;
/// How long between two presses still makes a double click.
pub(crate) const DOUBLE_CLICK: f64 = 0.5;
/// A row of a panel's settings: the width of its label.
pub(crate) const LABEL_W: f32 = 62.0;
/// A small button, in every panel and window: one height.
pub(crate) const BUTTON_H: f32 = 18.0;
/// The first line of a panel: what it shows and its buttons, and at its end the cross that
/// closes it.
pub(crate) const LINE_H: f32 = 20.0;

/// Above and below a panel's first line, inside its bar: the bar is 30 high, as the mock's.
const BAR_PAD: f32 = 5.0;

/// A panel's first line, in the middle of its bar at the top of the zone, as wide as its
/// content. What is under it starts below `bar_bottom`, where it did when the line had no bar.
pub(crate) fn line(zone: Rect) -> Rect {
    let inner = inner(zone);
    Rect::from_min_size(pos2(inner.left(), zone.top() + 1.0 + BAR_PAD), vec2(inner.width(), LINE_H))
}

/// The foot of the bar a panel's first line `line` stands in: its rule.
pub(crate) fn bar_bottom(line: Rect) -> f32 {
    line.bottom() + BAR_PAD
}

/// The cross at the end of a panel's line.
pub(crate) fn close_rect(line: Rect) -> Rect {
    Rect::from_min_size(pos2(line.right() - BUTTON_H, line.top() + 1.0), vec2(BUTTON_H, BUTTON_H))
}

/// The button before the cross: into a window of its own, or back into the main one.
pub(crate) fn window_rect(line: Rect) -> Rect {
    close_rect(line).translate(vec2(-BUTTON_H - 2.0, 0.0))
}

/// The zone `lower_h` asks for in a window `window_h` high: never less than the shortest
/// strip needs, nor so tall that the timeline has less than it keeps.
pub(crate) fn height(lower_h: f32, window_h: f32) -> f32 {
    lower_h.clamp(MIN_LOWER_H, (window_h - KEEP_TIMELINE).max(MIN_LOWER_H))
}

/// The zone's height while its edge, pressed at `at` when it was `base` tall, is held at `y`.
pub(crate) fn dragged(base: f32, at: f32, y: f32, window_h: f32) -> f32 {
    let most = (window_h - KEEP_TIMELINE).max(MIN_LOWER_H);
    (base + at - y).clamp(MIN_LOWER_H, most)
}

/// The top edge of `zone`, which is dragged to resize it.
pub(crate) fn grip_rect(zone: Rect) -> Rect {
    Rect::from_min_max(zone.min, pos2(zone.right(), zone.top() + GRIP_H))
}

/// Where a panel's content goes: inside its margin, under the grip.
pub(crate) fn inner(zone: Rect) -> Rect {
    Rect::from_min_max(zone.min + vec2(PAD, GRIP_H + PAD - 2.0), zone.max - vec2(PAD, PAD))
}

/// Where the zone was drawn last frame and which panel it showed, where a panel in a window
/// of its own was drawn in that window, the main window's height, which bounds how tall
/// the zone can be dragged, and its top edge: one for every panel, so that Escape and
/// hiding the panel let go of it whichever panel holds it.
pub(crate) struct Zone {
    shown: Option<(Lower, Rect)>,
    pub(crate) out: [Option<Rect>; crate::panelwindow::SLOTS],
    pub window_h: f32,
    pub grip: Grip,
}

impl Default for Zone {
    fn default() -> Self {
        Zone { shown: None, out: [None; crate::panelwindow::SLOTS], window_h: 900.0, grip: Grip::default() }
    }
}

impl Zone {
    /// Where `lower` was drawn last frame, in the window it is in: nothing when it was not
    /// shown.
    pub fn of(&self, lower: Lower) -> Rect {
        if let Some(rect) = lower.slot().and_then(|slot| self.out[slot]) {
            return rect;
        }
        match self.shown {
            Some((shown, zone)) if shown == lower => zone,
            _ => Rect::NOTHING,
        }
    }

    /// At the start of a frame: only the panel shown has a place in the zone.
    pub fn clear(&mut self) {
        self.shown = None;
    }
}

/// The last press on something a second press soon after does more to: whether a press on
/// `what` is the second of a double click.
pub(crate) struct DoubleClick<T>(Option<(T, f64)>);

impl<T> Default for DoubleClick<T> {
    fn default() -> Self {
        DoubleClick(None)
    }
}

impl<T: PartialEq> DoubleClick<T> {
    /// Whether this press on `what` at `now` is the second of a double click; else it is
    /// the first.
    pub fn second(&mut self, what: T, now: f64) -> bool {
        match self.0.take() {
            Some((last, at)) if last == what && now - at < DOUBLE_CLICK => true,
            _ => {
                self.0 = Some((what, now));
                false
            }
        }
    }

    /// A press that turned into something else is not the first of a double click.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// The zone's top edge as a panel holds it: where it was pressed and how tall the zone was
/// then, while it is dragged.
#[derive(Default)]
pub(crate) struct Grip {
    held: Option<(f32, f32)>,
    clicked: DoubleClick<()>,
}

impl Grip {
    /// A press at `p`: on the edge (`grip`), it is dragged from here, or a double click
    /// gives the zone its height until dragged. Whether it was on the edge.
    pub fn press(&mut self, grip: Rect, p: Pos2, now: f64, lower_h: &mut f32, window_h: f32) -> bool {
        if !grip.contains(p) {
            // A press elsewhere in between is not a double click on the edge.
            self.clicked.forget();
            return false;
        }
        if self.clicked.second((), now) {
            *lower_h = LOWER_H;
        } else {
            self.held = Some((p.y, height(*lower_h, window_h)));
        }
        true
    }

    /// The zone's height while the edge is held with the pointer at `hover`.
    pub fn drag(&self, down: bool, hover: Option<Pos2>, window_h: f32) -> Option<f32> {
        match (down, hover, self.held) {
            (true, Some(p), Some((at, base))) => Some(dragged(base, at, p.y, window_h)),
            _ => None,
        }
    }

    pub fn release(&mut self) {
        self.held = None;
    }

    /// Escape: the height the zone had before the drag, when it is being dragged.
    pub fn escape(&mut self) -> Option<f32> {
        self.held.take().map(|(_, base)| base)
    }

    pub fn held(&self) -> bool {
        self.held.is_some()
    }
}

impl App {
    /// The lower zone's height as it is drawn in a window `window_h` high.
    pub(crate) fn lower_height(&self, window_h: f32) -> f32 {
        height(self.lower_h, window_h)
    }

    /// Shows `lower` in the lower zone, or closes the zone when it shows it already. A
    /// panel that lives in a window of its own is shown and hidden there.
    pub(crate) fn toggle_lower(&mut self, lower: Lower) {
        if lower.task() {
            self.out.task(lower);
        }
        match self.out.of_mut(lower) {
            Some(out) => out.open = !out.open,
            None => self.lower = if self.lower == Some(lower) { None } else { Some(lower) },
        }
        if self.out.of(lower).is_some_and(|out| out.open) {
            self.out.raise = Some(lower);
        }
        self.finish_level_edit(true);
        self.finish_render_edit(true);
        // A filter out of sight takes no more typing, and an edge out of sight is let go:
        // the next press on it starts afresh.
        self.mixer.filtering = false;
        self.mixer.press = crate::mixer::MixPress::None;
        self.zone.grip = Grip::default();
    }

    /// A press at `p` on the zone's edge `grip`: dragged from here, or a double click gives
    /// the zone its height back. Whether it was on the edge.
    pub(crate) fn press_zone_grip(&mut self, grip: Rect, p: Pos2, now: f64) -> bool {
        // A panel in a window of its own has no edge: it is as tall as its window.
        if !grip.is_positive() {
            return false;
        }
        let on_edge = self.zone.grip.press(grip, p, now, &mut self.lower_h, self.zone.window_h);
        if on_edge {
            self.press_on(GRIP);
            // Not held: it was the second press of a double click.
            if !self.zone.grip.held() {
                self.does(Kind::Double);
            }
        }
        on_edge
    }

    /// A press at `p` on the two buttons at the end of the line of `lower`, given the
    /// cross's rect: the cross hides the panel, as its key does, and the button before it
    /// puts the panel in a window of its own or back. Whether it was on one of them.
    pub(crate) fn press_panel_close(&mut self, lower: Lower, close: Rect, p: Pos2) -> bool {
        let (window, close) = line_ends(close, self.cross_shown(lower));
        if close.contains(p) {
            self.did(CLOSE, Kind::Click);
            if self.panel_shown(lower) {
                self.toggle_lower(lower);
            }
        } else if window.contains(p) {
            self.did(TO_WINDOW, Kind::Click);
            if self.out.of(lower).is_some() { self.dock_panel(lower) } else { self.undock_panel(lower) }
        }
        close.contains(p) || window.contains(p)
    }

    /// The tooltips of the cross and the window button at the end of `lower`'s line.
    pub(crate) fn line_end_tips(&self, pointer: &crate::pointer::Pointer, lower: Lower, close: Rect) {
        let (name, toggle) = match lower {
            Lower::Editor => ("Close the editor", "view.toggle_editor"),
            _ => ("Close the mixer", "view.toggle_mixer"),
        };
        let (window, close) = line_ends(close, self.cross_shown(lower));
        self.tip(pointer, close, name, toggle);
        let out = self.out.of(lower).is_some();
        self.tip_of(pointer, window, if out { crate::panelwindow::DOCK } else { crate::panelwindow::UNDOCK });
    }

    /// Whether `lower`'s line ends with its cross: not in a window of its own that wears the
    /// main window's frame, whose close light on the left already hides it (macOS).
    pub(crate) fn cross_shown(&self, lower: Lower) -> bool {
        !(self.title_bar && self.out.of(lower).is_some())
    }

    /// The top edge of `zone`, by which `lower` is resized: none in a window of its own.
    pub(crate) fn grip_of(&self, lower: Lower, zone: Rect) -> Rect {
        if self.out.of(lower).is_some() { Rect::NOTHING } else { grip_rect(zone) }
    }

    /// Shows the task `lower`'s window and brings it to the front: what a job started from
    /// elsewhere, or the status line's piece, does.
    pub(crate) fn open_task(&mut self, lower: Lower) {
        if !self.panel_shown(lower) {
            self.toggle_lower(lower);
        }
        self.out.raise = Some(lower);
    }

    /// Whether `lower` is shown: in the lower zone, or in its window.
    pub(crate) fn panel_shown(&self, lower: Lower) -> bool {
        self.lower == Some(lower) || self.out.of(lower).is_some_and(|out| out.open)
    }

    /// The edge as `pointer` holds it: the zone as tall as it is dragged, until let go.
    pub(crate) fn follow_zone_grip(&mut self, pointer: crate::pointer::Pointer) {
        if let Some(h) = self.zone.grip.drag(pointer.down, pointer.hover, self.zone.window_h) {
            if h != height(self.lower_h, self.zone.window_h) {
                self.did(GRIP, Kind::Drag);
            }
            self.lower_h = h;
        }
        if pointer.released {
            self.zone.grip.release();
        }
    }

    /// Escape: the zone's edge, while it is dragged, goes back to where it was. Whether it did.
    pub(crate) fn zone_grip_escape(&mut self) -> bool {
        let Some(base) = self.zone.grip.escape() else { return false };
        self.lower_h = base;
        true
    }

    /// Where the lower zone was drawn last frame, whichever panel it shows.
    pub fn lower_zone(&self) -> Option<Rect> {
        self.shown_zone(self.lower?)
    }

    /// Where `lower` was drawn last frame, while the zone shows it.
    pub(crate) fn shown_zone(&self, lower: Lower) -> Option<Rect> {
        let zone = self.zone.of(lower);
        (self.panel_shown(lower) && zone.is_positive()).then_some(zone)
    }

    /// The lower zone, showing `lower` in all the room it is given: the panel takes the
    /// pointer, then draws.
    pub(crate) fn lower_panel(&mut self, ui: &mut egui::Ui, lower: Lower) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());
        let zone = resp.rect;
        match lower.slot().filter(|_| self.out.of(lower).is_some()) {
            Some(slot) => self.zone.out[slot] = Some(zone),
            None => {
                self.zone.shown = Some((lower, zone));
                self.zone.window_h = ui.ctx().content_rect().height();
            }
        }
        match lower {
            Lower::Mixer => self.mixer(ui, &painter, zone),
            Lower::Render => self.render_panel(ui, &painter, zone),
            Lower::Media => self.media_panel(ui, &painter, zone),
            Lower::Editor => self.editor_panel(ui, &painter, zone),
            Lower::Arrangement => self.arrangement_panel(ui, &painter, zone),
            Lower::History => self.history_panel(ui, &painter, zone),
        }
        self.show_tip(ui);
    }
}

/// The zone's ground, and its top edge, lit while it is dragged.
pub(crate) fn draw_ground(painter: &Painter, t: &Theme, zone: Rect, lit: bool) {
    painter.rect_filled(zone, 0.0, t.bg);
    painter.line_segment(
        [pos2(zone.left(), zone.top() + 0.5), pos2(zone.right(), zone.top() + 0.5)],
        Stroke::new(1.0, if lit { t.accent } else { t.line }),
    );
}

/// The ground of a panel's first line, `line`: a bar the zone's width in the panel's colour,
/// ruled off from what is under it (the mock's `.mxbar` and `.lhead`). Drawn after
/// `draw_ground`, before the line's buttons.
pub(crate) fn draw_line_ground(painter: &Painter, t: &Theme, zone: Rect, line: Rect) {
    // Under the zone's top edge, which the grip lights.
    let bar = Rect::from_min_max(pos2(zone.left(), zone.top() + 1.0), pos2(zone.right(), bar_bottom(line)));
    painter.rect_filled(bar, 0.0, t.panel);
    painter.line_segment([pos2(bar.left(), bar.bottom() - 0.5), pos2(bar.right(), bar.bottom() - 0.5)], Stroke::new(1.0, t.line));
}

/// The buttons area of a settings row at `y` in `panel`, right of its label.
pub(crate) fn setting_row(panel: Rect, y: f32) -> Rect {
    Rect::from_min_max(pos2(panel.left() + LABEL_W, y), pos2(panel.right() - 6.0, y + BUTTON_H))
}

/// `count` buttons side by side in a settings row, sharing its width but no wider than `most`.
pub(crate) fn setting_buttons(row: Rect, count: usize, most: f32) -> impl Iterator<Item = Rect> {
    let w = ((row.width() - 3.0 * (count as f32 - 1.0)) / count as f32).min(most);
    (0..count).map(move |n| Rect::from_min_size(pos2(row.left() + n as f32 * (w + 3.0), row.top()), vec2(w, BUTTON_H)))
}

/// A settings row's label, at the left of `panel`.
pub(crate) fn setting_label(painter: &Painter, t: &Theme, panel: Rect, y: f32, text: &str) {
    painter.text(pos2(panel.left() + 8.0, y), Align2::LEFT_CENTER, text, FontId::proportional(10.0), t.dim);
}

/// A job's line: its label, then how it stands, small, cut to `width`.
pub(crate) fn job_line(painter: &Painter, t: &Theme, label: &str, state: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut line = egui::text::LayoutJob::default();
    line.append(label, 0.0, egui::TextFormat::simple(FontId::proportional(11.0), t.text));
    line.append(&format!("  {state}"), 0.0, egui::TextFormat::simple(FontId::proportional(10.0), t.dim));
    line.wrap = egui::text::TextWrapping::truncate_at_width(width);
    painter.layout_job(line)
}

/// A job's bar, filled as far as it has come.
pub(crate) fn draw_progress(painter: &Painter, t: &Theme, bar: Rect, fraction: f32) {
    painter.rect_filled(bar, 2.0, t.groove);
    painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * fraction, bar.height())), 2.0, t.meter);
}

/// The two buttons at the end of a panel's line, each lifted under the pointer: the one
/// into a window of its own (back into the main one, when `out`), and the cross, where
/// `cross` (`App::cross_shown`).
pub(crate) fn draw_line_ends(painter: &Painter, t: &Theme, close: Rect, hover: Option<Pos2>, out: bool, cross: bool) {
    let (window, close) = line_ends(close, cross);
    crate::kit::button::window(painter, t, window, out, crate::kit::State::hovered(window, hover));
    if cross {
        crate::kit::button::close(painter, t, close, crate::kit::State::hovered(close, hover));
    }
}

/// The window button and the cross at the end of a line whose cross would be at `close`:
/// without the cross the window button takes its place at the end, and the cross is nowhere.
fn line_ends(close: Rect, cross: bool) -> (Rect, Rect) {
    match cross {
        true => (close.translate(vec2(-BUTTON_H - 2.0, 0.0)), close),
        false => (close, Rect::NOTHING),
    }
}
