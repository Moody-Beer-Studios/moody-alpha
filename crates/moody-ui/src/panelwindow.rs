//! The mixer and the Editor in windows of their own (the design page's `lower`). Either
//! can leave the lower zone for a window of the system's: the same panel, drawn by the
//! same code in another rect, with a pointer of its own.
//!
//! - Where a panel lives is `Outs::panels`: none while it is docked. A panel that is out
//!   is never the one the lower zone shows, and its key shows and hides its window.
//! - Each window has a `Hand`: while its frame runs it stands in for the main window's, so
//!   the panel's code takes the pointer as it does in the dock (`pointer.rs`).
//! - The keys typed in a panel's window are kept for the main window's next frame, which
//!   answers them as its own: Space and undo work whichever window is in front.
//! - A press in one window is told to the others, so that what ends on a press elsewhere
//!   (a field being typed in, a menu, the Editor's hold on the keys) ends.
//! - The three tasks, Render, Media files and the Arrangement, and the Comments window
//!   (`commentlist.rs`) are windows of their own too, run the same way. They are never
//!   docked: where the system gives no windows each is drawn inside the main one, over the
//!   timeline, with a title line and a cross (`tasks_inside`).

use crate::app::App;
use crate::mixer::MIN_LOWER_H;
use crate::panel::Lower;
use crate::pointer::Hand;
use eframe::egui::{self, Pos2, Vec2, vec2};
use moody_model::FxId;

pub(crate) const UNDOCK: &str = "view.undock_panel";
pub(crate) const DOCK: &str = "view.dock_panel";

/// The narrowest a panel's window gets.
const MIN_W: f32 = 480.0;

/// The windows that hold a panel: the mixer's, the Editor's, then the tasks'.
pub(crate) const SLOTS: usize = 6;
/// Those and the Comments window.
const WINDOWS: usize = SLOTS + 1;
/// The panels that can live in a window, in the order of their slots.
const PANELS: [Lower; SLOTS] = [Lower::Mixer, Lower::Editor, Lower::Render, Lower::Media, Lower::Arrangement, Lower::History];

/// The size a panel's window has the first time it opens.
fn first_size(lower: Lower) -> Vec2 {
    match lower {
        Lower::Mixer => vec2(1100.0, 600.0),
        Lower::Render => vec2(1300.0, 440.0),
        Lower::Media => vec2(820.0, 440.0),
        Lower::Arrangement => vec2(380.0, 520.0),
        Lower::History => vec2(360.0, 500.0),
        _ => vec2(1000.0, 520.0),
    }
}

/// The smallest a panel's window gets.
fn least_size(lower: Lower) -> Vec2 {
    match lower {
        Lower::Arrangement => vec2(320.0, 360.0),
        Lower::History => vec2(300.0, 300.0),
        Lower::Media => vec2(560.0, 300.0),
        Lower::Render => vec2(900.0, MIN_LOWER_H),
        _ => vec2(MIN_W, MIN_LOWER_H),
    }
}

/// A panel that lives in a window of its own: whether the window is shown, and where it
/// was and how big, for the next time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Out {
    pub open: bool,
    pub pos: Option<Pos2>,
    pub size: Vec2,
}

/// A window of the app's besides the main one: a panel's, or the Comments window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Second {
    Panel(Lower),
    Comments,
    /// A pedal board's window (`mixer/window.rs`), as a plug-in's editor has one.
    Board(FxId),
}

impl Second {
    /// Its hand and what it was told: the two panels', then the comments'.
    fn slot(self) -> usize {
        match self {
            Second::Panel(lower) => lower.slot().unwrap_or_default(),
            Second::Comments | Second::Board(_) => SLOTS,
        }
    }
}

/// The Comments window's size the first time it opens.
pub(crate) const COMMENTS_SIZE: Vec2 = vec2(340.0, 560.0);

/// The keys typed in a panel's window, for the main window's next frame.
pub(crate) struct Away {
    pub events: Vec<egui::Event>,
    pub modifiers: egui::Modifiers,
}

#[derive(Default)]
pub(crate) struct Outs {
    panels: [Option<Out>; SLOTS],
    /// The Comments window, once it was opened.
    pub(crate) comments: Option<Out>,
    /// It is to come to the front.
    pub(crate) raise_comments: bool,
    /// The panel whose window is to come to the front.
    pub(crate) raise: Option<Lower>,
    hands: [Hand; WINDOWS],
    /// Where and how big each window was asked to be when it was opened: the system moves
    /// it from there, and is not asked again while it is shown.
    built: [Option<(Option<Pos2>, Vec2)>; WINDOWS],
    pub(crate) keys: Option<Away>,
    /// The window a menu was opened in, which draws it: none is the main window.
    pub(crate) menu_in: Option<Second>,
    /// The presses so far, the window of the last (none is the main one), and how many
    /// each window has been told of: the main one, then the panels', the comments'.
    presses: u64,
    press_in: Option<Second>,
    told: [u64; WINDOWS + 1],
    /// Whether the system gives windows; a panel's window has the keys; the palette or the
    /// settings were open last frame.
    pub(crate) windows: bool,
    pub(crate) focused: bool,
    was_over: bool,
    /// The pedal boards' windows: each one's hand, the presses it was told of, and where
    /// and how big it was asked to be.
    boards: Vec<BoardOut>,
    /// The board whose window is to come to the front.
    pub(crate) raise_board: Option<FxId>,
    /// The window the palette was opened from and is drawn in, where it is not the main
    /// one: a pedal board's, so that choosing an fx there keeps that window in front.
    pub(crate) palette_in: Option<Second>,
}

struct BoardOut {
    fx: FxId,
    hand: Hand,
    told: u64,
    built: bool,
}

impl Outs {
    pub(crate) fn of(&self, lower: Lower) -> Option<&Out> {
        self.panels[lower.slot()?].as_ref()
    }

    pub(crate) fn of_mut(&mut self, lower: Lower) -> Option<&mut Out> {
        self.panels[lower.slot()?].as_mut()
    }

    /// The task `lower` has a window, shown or not, from the first time it is asked for.
    pub(crate) fn task(&mut self, lower: Lower) {
        if let Some(slot) = lower.slot().filter(|_| lower.task()) {
            self.panels[slot].get_or_insert(Out { open: false, pos: None, size: first_size(lower) });
        }
    }

    /// Gestures that are not in the table fail in the panels' windows too: the tests'.
    pub(crate) fn strict(&mut self) {
        self.hands.iter_mut().for_each(|hand| hand.strict = true);
        self.boards.iter_mut().for_each(|b| b.hand.strict = true);
    }

    /// As the view file keeps them: the panel's name, whether its window is shown, where
    /// it is and how big.
    pub(crate) fn kept(&self) -> Vec<crate::viewfile::PanelWindow> {
        let panels = PANELS.into_iter();
        let panels = panels.filter_map(|lower| self.of(lower).map(|out| (lower.name().to_string(), *out).into()));
        panels.chain(self.comments.map(|out| (COMMENTS.to_string(), out).into())).collect()
    }

    pub(crate) fn restore(&mut self, kept: &[crate::viewfile::PanelWindow]) {
        (self.panels, self.comments) = ([None; SLOTS], None);
        for window in kept {
            if window.panel == COMMENTS {
                self.comments = Some(window.out());
            } else if let Some(slot) = Lower::named(&window.panel).and_then(Lower::slot) {
                self.panels[slot] = Some(window.out());
            }
        }
    }

    /// Whether the Comments window is shown: a window of its own, or inside the main one.
    pub(crate) fn comments_open(&self) -> bool {
        self.comments.is_some_and(|out| out.open)
    }
}

/// The Comments window as the view file names it.
const COMMENTS: &str = "comments";

fn title(lower: Lower) -> &'static str {
    lower.title()
}

fn named(args: &serde_json::Value) -> Result<Lower, String> {
    let name = args["panel"].as_str().unwrap_or_default();
    Lower::named(name)
        .filter(|lower| lower.slot().is_some() && !lower.task())
        .ok_or(format!("the panels are \"mixer\" and \"editor\", not \"{name}\""))
}

impl App {
    /// `view.undock_panel`: the panel leaves the lower zone for a window of its own, which
    /// is shown, and the zone shows the other of the two when it showed this one.
    pub(crate) fn undock_panel(&mut self, lower: Lower) {
        let Some(slot) = lower.slot() else { return };
        if !self.out.windows {
            self.message = format!("No second window here: the {} stays in the main one", title(lower).to_lowercase());
            return;
        }
        if let Some(out) = &mut self.out.panels[slot] {
            out.open = true;
            return;
        }
        self.out.panels[slot] = Some(Out { open: true, pos: None, size: first_size(lower) });
        if self.lower == Some(lower) {
            self.lower = lower.other().filter(|other| self.out.of(*other).is_none());
        }
        self.left_the_dock(lower);
        self.message = format!("The {} is in a window of its own", title(lower).to_lowercase());
    }

    /// `view.dock_panel`: the panel is shown in the lower zone again, in place of what was
    /// there, and its window is gone.
    pub(crate) fn dock_panel(&mut self, lower: Lower) {
        let Some(slot) = lower.slot().filter(|_| !lower.task()) else { return };
        if self.out.panels[slot].take().is_none() {
            return;
        }
        (self.zone.out[slot], self.out.built[slot]) = (None, None);
        self.lower = Some(lower);
        self.left_the_dock(lower);
    }

    /// What a panel held where it was drawn does not come along to where it is drawn next.
    fn left_the_dock(&mut self, lower: Lower) {
        self.finish_level_edit(true);
        self.mixer.filtering = false;
        self.zone.grip = crate::panel::Grip::default();
        match lower {
            Lower::Mixer => self.mixer.press = crate::mixer::MixPress::None,
            Lower::Editor => self.editor_lets_go(),
            _ => {}
        }
        if let Some(slot) = lower.slot() {
            self.out.hands[slot] = Hand::default();
            self.out.hands[slot].strict = self.hand.strict;
        }
    }

    /// A layout puts the Mixer or the Editor in a window of its own, shown where `place`
    /// says, or takes its window away (`None`): then it is the lower zone's again. Where
    /// the system gives no second windows it stays in the main one.
    pub(crate) fn put_panel(&mut self, lower: Lower, place: Option<(Option<Pos2>, Vec2)>) {
        let Some(slot) = lower.slot().filter(|_| !lower.task()) else { return };
        let was = self.out.panels[slot];
        let now = place.filter(|_| self.out.windows).map(|(pos, size)| Out { open: true, pos, size });
        if was == now {
            return;
        }
        self.out.panels[slot] = now;
        // Asked again where and how big, rather than left where the system has it.
        (self.zone.out[slot], self.out.built[slot]) = (None, None);
        if now.is_some() && self.lower == Some(lower) {
            self.lower = None;
        }
        if was.is_none() != now.is_none() {
            self.left_the_dock(lower);
        }
    }

    pub(crate) fn panel_command(&mut self, id: &str, args: &serde_json::Value) {
        match (named(args), id) {
            (Ok(lower), UNDOCK) => self.undock_panel(lower),
            (Ok(lower), _) => self.dock_panel(lower),
            (Err(why), _) => self.message = why,
        }
    }

    /// At the start of the main window's frame: a press in a panel's window since the last
    /// one counts as a press elsewhere, and a menu or the palette opened from a panel's
    /// window brings the main window forward when it is drawn here.
    pub(crate) fn panel_windows_begin(&mut self, ctx: &egui::Context) {
        self.out.windows = !ctx.embed_viewports();
        if !self.out.windows {
            // Kept from where there were windows: back into the main one.
            // A task stays out: it is drawn inside the main window (`tasks_inside`).
            for lower in [Lower::Mixer, Lower::Editor] {
                if let Some(out) = self.out.of(lower).copied() {
                    self.out.panels[lower.slot().unwrap_or_default()] = None;
                    if out.open && self.lower.is_none() {
                        self.lower = Some(lower);
                    }
                }
            }
        }
        if self.context.is_none() {
            self.out.menu_in = None;
        }
        self.told_of_presses(None);
    }

    /// The palette, the settings and the About window open over the main window: it comes
    /// forward for them.
    pub(crate) fn panel_windows_after_keys(&mut self, ctx: &egui::Context) {
        if self.palette.is_none() {
            self.out.palette_in = None;
        }
        let over =
            (self.palette.is_some() && self.out.palette_in.is_none()) || self.settings_window.is_some() || self.about.is_some();
        if over && !self.out.was_over && self.out.focused {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        self.out.was_over = over;
    }

    /// Whether the last press was in a board's window of its own.
    pub(crate) fn pressed_in_board_window(&self) -> bool {
        matches!(self.out.press_in, Some(Second::Board(_)))
    }

    /// The hand just read is that of `window` (none: the main one): its own press is told
    /// to the others, and one of another window since it last looked is a press elsewhere.
    fn told_of_presses(&mut self, window: Option<Second>) {
        let me = window.map_or(0, |window| window.slot() + 1);
        let told = match window {
            Some(Second::Board(fx)) => self.out.boards.iter().find(|b| b.fx == fx).map_or(0, |b| b.told),
            _ => self.out.told[me],
        };
        if self.hand.went_down() {
            self.out.presses += 1;
            self.out.press_in = window;
        } else if told < self.out.presses && self.out.press_in != window {
            self.hand.pressed_elsewhere();
            // A menu is drawn in one window: a press in another closes it.
            if self.out.menu_in == window {
                self.context = None;
            }
        }
        match window {
            Some(Second::Board(fx)) => {
                if let Some(b) = self.out.boards.iter_mut().find(|b| b.fx == fx) {
                    b.told = self.out.presses;
                }
            }
            _ => self.out.told[me] = self.out.presses,
        }
    }

    /// The windows of the panels that live in one and are shown, after the main window's
    /// parts: each runs the panel's frame with its own pointer.
    pub(crate) fn panel_windows_ui(&mut self, ctx: &egui::Context) {
        self.out.focused = false;
        for lower in PANELS {
            let Some(slot) = lower.slot() else { continue };
            let Some(out) = self.out.panels[slot].filter(|out| out.open && self.out.windows) else {
                // A task drawn inside the main window keeps the place it was given there.
                if !(lower.task() && !self.out.windows && self.out.panels[slot].is_some_and(|out| out.open)) {
                    self.zone.out[slot] = None;
                }
                self.out.built[slot] = None;
                continue;
            };
            let (pos, size) = *self.out.built[slot].get_or_insert((out.pos, out.size));
            let mut builder = self
                .dressed(egui::ViewportBuilder::default())
                .with_title(title(lower))
                .with_inner_size(size)
                .with_min_inner_size(least_size(lower));
            if let Some(pos) = pos {
                builder = builder.with_position(pos);
            }
            let id = egui::ViewportId::from_hash_of(("panel", lower.name()));
            if self.out.raise == Some(lower) {
                self.out.raise = None;
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
            }
            ctx.show_viewport_immediate(id, builder, |ui, _| self.second_window(ui, Second::Panel(lower)));
        }
        let slot = Second::Comments.slot();
        match self.out.comments.filter(|out| out.open && self.out.windows) {
            None => self.out.built[slot] = None,
            Some(out) => {
                let (pos, size) = *self.out.built[slot].get_or_insert((out.pos, out.size));
                let mut builder = self
                    .dressed(egui::ViewportBuilder::default())
                    .with_title("Comments")
                    .with_inner_size(size)
                    .with_min_inner_size([crate::commentlist::MIN_W, crate::commentlist::MIN_H]);
                if let Some(pos) = pos {
                    builder = builder.with_position(pos);
                }
                let id = egui::ViewportId::from_hash_of("comments");
                if std::mem::take(&mut self.out.raise_comments) {
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
                }
                ctx.show_viewport_immediate(id, builder, |ui, _| self.second_window(ui, Second::Comments));
            }
        }
        self.board_windows_ui(ctx);
    }

    /// The pedal boards' windows of their own, each named after its board and track.
    fn board_windows_ui(&mut self, ctx: &egui::Context) {
        let shown = self.mixer.own_windows();
        self.out.boards.retain(|b| shown.contains(&b.fx));
        for fx in shown {
            if !self.out.boards.iter().any(|b| b.fx == fx) {
                let mut hand = Hand::default();
                hand.strict = self.hand.strict;
                self.out.boards.push(BoardOut { fx, hand, told: self.out.presses, built: false });
            }
            let Some(at) = self.out.boards.iter().position(|b| b.fx == fx) else { continue };
            let bar_h = if self.title_bar { crate::titlebar::HEIGHT } else { 0.0 };
            let mut builder = self
                .dressed(egui::ViewportBuilder::default())
                .with_title(self.board_window_title(fx))
                .with_min_inner_size([crate::mixer::board::BOARD_LEAST_W, 360.0]);
            if !self.out.boards[at].built {
                self.out.boards[at].built = true;
                builder = builder.with_inner_size([crate::mixer::board::BOARD_W, crate::mixer::board::BOARD_MOST_H + bar_h]);
            }
            let id = egui::ViewportId::from_hash_of(("board", fx));
            if self.out.raise_board == Some(fx) {
                self.out.raise_board = None;
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
            }
            ctx.show_viewport_immediate(id, builder, |ui, _| self.second_window(ui, Second::Board(fx)));
        }
    }

    /// A board's window's title: the board's name and its track's, which tells two apart.
    pub(crate) fn board_window_title(&self, fx: FxId) -> String {
        let name = crate::mixer::fx_title(self, fx).unwrap_or_else(|| "Pedal board".into());
        let owner = self.find_fx(fx).map_or(String::new(), |(chain, _)| self.fx_place_name(chain, fx));
        if owner.is_empty() { name } else { format!("{name} — {owner}") }
    }

    /// The hand of `window` stands in for the main one's, or goes back.
    fn swap_hand(&mut self, window: Second) {
        match window {
            Second::Board(fx) => {
                if let Some(b) = self.out.boards.iter_mut().find(|b| b.fx == fx) {
                    std::mem::swap(&mut self.hand, &mut b.hand);
                }
            }
            _ => std::mem::swap(&mut self.hand, &mut self.out.hands[window.slot()]),
        }
    }

    /// The frame of a window of its own: a panel's, or the Comments window.
    fn second_window(&mut self, ui: &mut egui::Ui, window: Second) {
        let slot = window.slot();
        let ctx = ui.ctx().clone();
        self.swap_hand(window);
        self.hand.read(&ctx);
        self.told_of_presses(Some(window));
        let typed = |event: &&egui::Event| {
            use egui::Event::*;
            matches!(event, Key { .. } | Text(_) | Paste(_) | Copy | Cut | PasteImage(_))
        };
        let (events, modifiers, focused, close, place) = ctx.input(|i| {
            let events: Vec<egui::Event> = i.events.iter().filter(typed).cloned().collect();
            let viewport = i.viewport();
            let place = (viewport.outer_rect.map(|r| r.min), viewport.inner_rect.map(|r| r.size()));
            (events, i.modifiers, i.focused, viewport.close_requested(), place)
        });
        if focused {
            self.out.focused = true;
            if !events.is_empty() {
                // The main window answers them, in its next frame.
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            match &mut self.out.keys {
                Some(away) => away.events.extend(events),
                None => self.out.keys = Some(Away { events, modifiers }),
            }
        }
        let had_menu = self.context.is_some();
        // A board's window draws its own bar, with its switch and track, as a plug-in's has.
        if self.title_bar_shown(&ctx) && !matches!(window, Second::Board(_)) {
            let title = match window {
                Second::Panel(lower) => title(lower).to_string(),
                Second::Comments => "Comments".to_string(),
                Second::Board(fx) => self.board_window_title(fx),
            };
            self.second_title_bar(ui, &title);
        }
        match window {
            Second::Panel(lower) => self.lower_panel(ui, lower),
            Second::Comments => self.comment_window(ui),
            Second::Board(fx) => self.board_window(ui, fx),
        }
        if self.context.is_some() && !had_menu {
            self.out.menu_in = Some(window);
        }
        if self.out.menu_in == Some(window) {
            self.context_ui(&ctx);
        }
        if self.palette.is_some() && self.out.palette_in == Some(window) {
            self.palette_ui(&ctx);
        }
        self.press_is_placed();
        self.swap_hand(window);
        let out = match window {
            Second::Panel(_) => &mut self.out.panels[slot],
            Second::Comments => &mut self.out.comments,
            Second::Board(fx) => {
                // Its own close button closes the board's window.
                if close {
                    self.mixer.close_fx_window(fx);
                }
                return;
            }
        };
        if let Some(out) = out {
            out.pos = place.0.or(out.pos);
            out.size = place.1.unwrap_or(out.size);
            // The window's own close button hides the panel: it stays a window.
            if close {
                out.open = false;
            }
        }
    }
}

/// The title line of a task's window drawn inside the main one.
const TITLE_H: f32 = 24.0;
/// Below the top bar, and from the window's edges, where a task's window inside the main
/// one stands; each further one a step down and to the right of the one before.
const INSIDE_TOP: f32 = 84.0;
const INSIDE_EDGE: f32 = 16.0;
const INSIDE_STEP: f32 = 24.0;

impl App {
    /// The part a panel takes the pointer as: a task's window drawn inside the main one is
    /// a part of its own, over the rest; anywhere else the panel is the lower zone's, or
    /// has a window and its pointer to itself.
    pub(crate) fn part_of(&self, lower: Lower) -> crate::pointer::Part {
        match lower.slot().filter(|_| lower.task() && !self.out.windows) {
            Some(slot) => crate::pointer::Part::Task(slot),
            None => crate::pointer::Part::Lower,
        }
    }

    /// Where the task `lower`'s window stands inside the main window `content`, as the
    /// `nth` of those shown: as big as it was asked to be, as far as the window has room.
    fn inside_rect(&self, lower: Lower, nth: usize, content: egui::Rect) -> Option<egui::Rect> {
        let out = self.out.of(lower).filter(|out| out.open)?;
        let step = INSIDE_STEP * nth as f32;
        let room = egui::Rect::from_min_max(
            egui::pos2(content.left() + INSIDE_EDGE, content.top() + INSIDE_TOP),
            egui::pos2(content.right() - INSIDE_EDGE, content.bottom() - INSIDE_EDGE - crate::kit::status::HEIGHT),
        );
        let size = vec2(out.size.x.min(room.width() - step), (out.size.y + TITLE_H).min(room.height() - step));
        let left = (room.center().x - size.x / 2.0 + step).min(room.right() - size.x).max(room.left());
        Some(egui::Rect::from_min_size(egui::pos2(left, room.top() + step), size))
    }

    /// Where the system gives no windows, the tasks' windows that are shown are drawn inside
    /// the main one, over the timeline: a title line with a cross, and the panel under it.
    /// Before the main window's parts, so that a press on one is its own.
    pub(crate) fn tasks_inside(&mut self, ctx: &egui::Context) {
        if self.out.windows {
            return;
        }
        let content = ctx.content_rect();
        let shown: Vec<Lower> = PANELS.into_iter().filter(|lower| lower.task() && self.panel_shown(*lower)).collect();
        // The last one shown is on top: it takes the pointer first, and is drawn last.
        let placed: Vec<(Lower, egui::Rect)> =
            shown.iter().enumerate().filter_map(|(n, lower)| Some((*lower, self.inside_rect(*lower, n, content)?))).collect();
        let mut close = None;
        for (lower, rect) in placed.iter().rev() {
            let zone = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + TITLE_H), rect.max);
            let title = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), zone.top()));
            let cross = egui::Rect::from_center_size(
                egui::pos2(title.right() - crate::panel::BUTTON_H / 2.0 - 4.0, title.center().y),
                vec2(crate::panel::BUTTON_H, crate::panel::BUTTON_H),
            );
            let id = egui::Id::unique(("task inside", lower.name()));
            let theme = self.theme.clone();
            // A layer of its own over the main window's parts, with no window of egui's: it
            // neither fades in nor waits a frame to know its size.
            let layer = egui::LayerId::new(egui::Order::Foreground, id);
            let mut ui = egui::Ui::new(ctx.clone(), id, egui::UiBuilder::new().layer_id(layer).max_rect(*rect));
            let painter = ui.painter().clone();
            crate::kit::menu::frame(&painter, &theme, *rect);
            painter.text(
                title.center(),
                egui::Align2::CENTER_CENTER,
                lower.title(),
                egui::FontId::proportional(12.0),
                theme.text,
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(zone));
            child.set_clip_rect(zone);
            self.lower_panel(&mut child, *lower);
            // The title line: after the panel, which takes no press there.
            let pointer = self.pointer_in(self.part_of(*lower), *rect);
            crate::kit::button::close(&painter, &theme, cross, crate::kit::State::hovered(cross, pointer.over));
            if let Some(p) = pointer.press() {
                if cross.contains(p) {
                    self.did(crate::gestures::panels::TASK_CLOSE, crate::gestures::Kind::Click);
                    close = Some(*lower);
                } else {
                    self.press_on(crate::gestures::panels::TASK_TITLE);
                }
            }
        }
        if let Some(lower) = close {
            self.toggle_lower(lower);
        }
    }

    /// Where the task `lower`'s window was drawn inside the main one last frame, title line
    /// and all: none while it is not, or is a window of the system's.
    pub(crate) fn task_inside(&self, lower: Lower) -> Option<egui::Rect> {
        if self.out.windows || !self.panel_shown(lower) {
            return None;
        }
        let zone = self.zone.of(lower);
        zone.is_positive().then(|| egui::Rect::from_min_max(egui::pos2(zone.left(), zone.top() - TITLE_H), zone.max))
    }
}

impl App {
    /// The titles of the tasks' windows shown, `Render`, `Media files` or `Arrangement`, and
    /// where each was drawn inside the main window, when it was: for the tests.
    pub fn task_windows(&self) -> Vec<(&'static str, Option<egui::Rect>)> {
        PANELS
            .into_iter()
            .filter(|lower| lower.task() && self.panel_shown(*lower))
            .map(|lower| (lower.title(), self.task_inside(lower)))
            .collect()
    }
}

impl App {
    /// The task's window titled `title` is given `size`, or its least when none, as the user
    /// would drag it; the size it had. For the tests, where it is drawn inside the main one.
    pub fn size_task_window(&mut self, title: &str, size: Option<Vec2>) -> Option<Vec2> {
        let lower = PANELS.into_iter().find(|lower| lower.task() && lower.title() == title)?;
        let out = self.out.of_mut(lower)?;
        Some(std::mem::replace(&mut out.size, size.unwrap_or(least_size(lower))))
    }
}
