//! The Comments window (O-1; the design page's section `comments`, *The list*, step 5): every
//! conversation of the project in a column, in a window of its own (`comment.window`, `⌘5`),
//! where the system gives one, else inside the main window at the right of the lanes.
//!
//! - Three filters, *Open*, *Resolved* and *All*, with their counts. The filter also decides
//!   which pins the timeline draws: the resolved ones too, pale, unless it is *Open*.
//! - A row says what the conversation is on and where, its first message, how many replies
//!   and who wrote last, and *new* while somebody else wrote since it was last opened.
//! - The rows lie in the order of the song: the song's own, the tracks', then by time; what
//!   is on something deleted comes last.
//! - A click on a row goes there: the playhead to it, the thing selected, the view to it, and
//!   the conversation opens at its pin.
//! - At the foot: *Add comment*, *On the song*, and *Pins*, which is *Show or hide comments*
//!   (`view.toggle_comments`): every pin and the Comments lane go, and come back.
//!
//! What was read is kept with the view (`.moody/view.json`): for each conversation the
//! newest line about it when it was last open. The status line's piece counts the open ones
//! somebody else wrote in since (`App::new_comments`).

use crate::app::App;
use crate::comments::ago;
use crate::gestures::{Kind, overlays as places};
use crate::kit::{self, State};
use crate::lanes::GlobalLane;
use crate::panelwindow::{COMMENTS_SIZE, Out};
use crate::pointer::Part;
use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_model::{Conversation, ConversationId, EventId, Target};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const WINDOW: &str = "comment.window";
pub(crate) const TOGGLE: &str = "view.toggle_comments";
/// The narrowest and the shortest the window gets.
pub(crate) const MIN_W: f32 = 280.0;
pub(crate) const MIN_H: f32 = 260.0;
const PAD: f32 = 8.0;
/// A row: its first line, a line of the message (two at most), and its foot.
const ROW_TOP: f32 = 6.0;
const MESSAGE_Y: f32 = 21.0;
const MESSAGE_LINE: f32 = 15.0;
const ROW_FOOT: f32 = 22.0;
const ROW_GAP: f32 = 4.0;

/// How tall a row is whose message takes `lines` lines.
fn row_h(lines: usize) -> f32 {
    MESSAGE_Y + lines.clamp(1, 2) as f32 * MESSAGE_LINE + ROW_FOOT
}
const FILTER_W: [f32; 3] = [68.0, 88.0, 56.0];
const ADD_W: f32 = 92.0;
const SONG_W: f32 = 84.0;
const PINS_W: f32 = 46.0;

/// Which conversations the list shows, and the timeline pins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Open,
    Resolved,
    All,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::Open, Filter::Resolved, Filter::All];

    /// As the view file keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Filter::Open => "open",
            Filter::Resolved => "resolved",
            Filter::All => "all",
        }
    }

    pub fn named(name: &str) -> Option<Filter> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    fn title(self) -> &'static str {
        match self {
            Filter::Open => "Open",
            Filter::Resolved => "Resolved",
            Filter::All => "All",
        }
    }

    fn lists(self, c: &Conversation) -> bool {
        match self {
            Filter::Open => c.is_open(),
            Filter::Resolved => !c.is_open(),
            Filter::All => true,
        }
    }

    /// Whether the timeline draws its pin: the open ones always, the resolved ones unless
    /// the list shows only the open ones.
    pub(crate) fn pins(self, c: &Conversation) -> bool {
        c.is_open() || self != Filter::Open
    }
}

/// What the window keeps of the list.
#[derive(Default)]
pub(crate) struct CommentList {
    pub(crate) filter: Filter,
    /// Every pin and the Comments lane are hidden (`view.toggle_comments`).
    pub(crate) hidden: bool,
    /// Whether the Comments lane was shown when they were hidden: it comes back with them.
    lane_was: bool,
    /// For each conversation the newest line about it when it was last open.
    pub(crate) read: BTreeMap<ConversationId, EventId>,
    scroll: f32,
    /// Where it was drawn last, in the window it is drawn in.
    rect: Option<Rect>,
    hover: Option<Pos2>,
    /// How many lines each row's message took when last drawn: two until it is.
    lines: BTreeMap<ConversationId, usize>,
}

impl CommentList {
    /// What a project closing leaves: nothing hidden, nothing read, the filter as it starts.
    pub(crate) fn forget(&mut self) {
        *self = CommentList::default();
    }
}

/// Where the parts of the list are.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentListLayout {
    pub rect: Rect,
    pub filters: Vec<(Filter, Rect)>,
    pub list: Rect,
    /// The rows in sight, top to bottom.
    pub rows: Vec<(ConversationId, Rect)>,
    pub add: Rect,
    pub song: Rect,
    pub pins: Rect,
    /// How tall all rows are together.
    total: f32,
}

impl App {
    /// `comment.window` (`⌘5`): shows the Comments window, or hides it.
    pub(crate) fn toggle_comment_window(&mut self) {
        let out = self.out.comments.get_or_insert(Out { open: false, pos: None, size: COMMENTS_SIZE });
        out.open = !out.open;
        self.out.raise_comments = out.open;
    }

    /// Shows the Comments window and brings it to the front: the status line's piece.
    pub(crate) fn open_comment_window(&mut self) {
        let out = self.out.comments.get_or_insert(Out { open: false, pos: None, size: COMMENTS_SIZE });
        out.open = true;
        self.out.raise_comments = true;
    }

    /// `view.toggle_comments`: takes every pin and the Comments lane away, or brings them
    /// back. What is open closes.
    pub(crate) fn toggle_comments_shown(&mut self) {
        if self.comment_list.hidden {
            self.show_comments();
            self.message = "Showed the comments".into();
        } else {
            self.close_conversation();
            self.comment_list.hidden = true;
            self.comment_list.lane_was = self.shown_lanes.has(GlobalLane::Comments);
            if self.comment_list.lane_was {
                self.shown_lanes.toggle(GlobalLane::Comments);
                self.lanes_before = None;
            }
            self.message = "Hid the comments: their pins and their lane".into();
        }
    }

    /// The comments are shown again, with the lane if it was: a comment opened or added
    /// while they were hidden brings them back.
    pub(crate) fn show_comments(&mut self) {
        if std::mem::take(&mut self.comment_list.hidden) && self.comment_list.lane_was {
            self.show_lane(GlobalLane::Comments);
        }
    }

    /// Whether the pins and the Comments lane are shown.
    pub fn comments_shown(&self) -> bool {
        !self.comment_list.hidden
    }

    /// Which conversations the list shows.
    pub fn comment_filter(&self) -> Filter {
        self.comment_list.filter
    }

    /// Whether somebody else wrote in `c` since it was last open.
    pub(crate) fn is_new(&self, c: &Conversation) -> bool {
        let me = self.session.author().id;
        let read = self.comment_list.read.get(&c.id);
        c.messages.iter().any(|m| m.by != me && read.is_none_or(|r| m.id > *r)) || self.names_me(c)
    }

    /// Whether somebody else named the one writing here since it was last open: in a message
    /// written since, or in one changed since (an edit's line is newer than what was read).
    pub(crate) fn names_me(&self, c: &Conversation) -> bool {
        let me = self.session.author().id;
        let read = self.comment_list.read.get(&c.id);
        let since = |m: &moody_model::Message| read.is_none_or(|r| m.id > *r || (m.edited && c.last > *r));
        c.messages.iter().any(|m| m.by != me && since(m) && moody_model::named(&m.text).contains(&me))
    }

    /// How many open conversations somebody else wrote in since they were last open: the
    /// status line's piece. None while the comments are hidden.
    pub fn new_comments(&self) -> usize {
        match self.comment_list.hidden {
            true => 0,
            false => self.new_comments_anyway(),
        }
    }

    /// How many open conversations somebody else wrote in since they were last open, while
    /// the comments are hidden too: the top bar's dot.
    pub(crate) fn new_comments_anyway(&self) -> usize {
        self.session.comments().conversations().iter().filter(|c| c.is_open() && self.is_new(c)).count()
    }

    /// The conversation open is read up to its newest line.
    pub(crate) fn mark_read(&mut self) {
        let Some(id) = self.session.view().conversation else { return };
        let Some(last) = self.session.comments().conversation(id).map(|c| c.last) else { return };
        if self.comment_list.read.get(&id) != Some(&last) {
            self.comment_list.read.insert(id, last);
        }
    }

    /// The conversations the list shows, in the order of the song: the song's own, the
    /// tracks' in the order of the rows, then by where they are in time; those on
    /// something deleted last. At one place, in the order they were started.
    pub(crate) fn listed(&self) -> Vec<&Conversation> {
        let rows = self.track_rows();
        let project = self.session.project();
        let key = |c: &Conversation| -> (u8, f64) {
            if !c.on.exists_in(project) {
                return (3, 0.0);
            }
            match &c.on {
                Target::Song => (0, 0.0),
                Target::Track { track } => (1, rows.iter().position(|r| r.track == *track).unwrap_or(usize::MAX) as f64),
                on => (2, self.session.comment_secs(on).unwrap_or(0.0)),
            }
        };
        let filter = self.comment_list.filter;
        let mut listed: Vec<(u8, f64, &Conversation)> = self
            .session
            .comments()
            .conversations()
            .iter()
            .filter(|c| filter.lists(c))
            .map(|c| {
                let (group, at) = key(c);
                (group, at, c)
            })
            .collect();
        listed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.id.cmp(&b.2.id)));
        listed.into_iter().map(|(_, _, c)| c).collect()
    }

    /// Where the list is drawn inside the main window, when the system gives no window of
    /// its own: at the right of the lanes.
    fn comment_list_inside(&self) -> Option<Rect> {
        if self.out.windows || !self.out.comments_open() {
            return None;
        }
        let lanes = self.lanes;
        let h = (lanes.height() - 16.0).clamp(MIN_H.min(lanes.height()), COMMENTS_SIZE.y);
        let left = (lanes.right() - COMMENTS_SIZE.x - 14.0).max(lanes.left());
        Some(Rect::from_min_size(pos2(left, lanes.top() + 8.0), vec2(COMMENTS_SIZE.x, h)))
    }

    /// Where the parts of the list were drawn last, in the window it is drawn in; none
    /// while it is not shown.
    pub fn comment_list_layout(&self) -> Option<CommentListLayout> {
        let rect = self.comment_list.rect.filter(|_| self.out.comments_open())?;
        Some(self.comment_list_layout_in(rect))
    }

    fn comment_list_layout_in(&self, rect: Rect) -> CommentListLayout {
        let inner = rect.shrink(PAD);
        let mut x = inner.left();
        let filters = Filter::ALL
            .into_iter()
            .zip(FILTER_W)
            .map(|(filter, w)| {
                let r = Rect::from_min_size(pos2(x, inner.top()), vec2(w, crate::panel::BUTTON_H));
                x += w + 2.0;
                (filter, r)
            })
            .collect();
        let foot_y = inner.bottom() - crate::panel::BUTTON_H;
        let button = |x: f32, w: f32| Rect::from_min_size(pos2(x, foot_y), vec2(w, crate::panel::BUTTON_H));
        let add = button(inner.left(), ADD_W);
        let song = button(add.right() + 4.0, SONG_W);
        let pins = button(song.right() + 4.0, PINS_W);
        let list =
            Rect::from_min_max(pos2(inner.left(), inner.top() + crate::panel::BUTTON_H + PAD), pos2(inner.right(), foot_y - PAD));
        let mut spans = Vec::new();
        let mut y = 0.0;
        for c in self.listed() {
            let h = row_h(self.comment_list.lines.get(&c.id).copied().unwrap_or(2));
            spans.push((c.id, y, h));
            y += h + ROW_GAP;
        }
        let total = (y - ROW_GAP).max(0.0);
        let scroll = self.comment_list.scroll.clamp(0.0, (total - list.height()).max(0.0));
        let rows = spans
            .into_iter()
            .map(|(id, top, h)| (id, Rect::from_min_size(pos2(list.left(), list.top() + top - scroll), vec2(list.width(), h))))
            .filter(|(_, r)| r.bottom() > list.top() && r.top() < list.bottom())
            .collect();
        CommentListLayout { rect, filters, list, rows, add, song, pins, total }
    }

    /// Takes the pointer in the list drawn inside the main window, before the parts under it.
    pub(crate) fn comment_list_pointer(&mut self) {
        if let Some(rect) = self.comment_list_inside() {
            self.comment_list_press(rect);
        }
    }

    /// The Comments window's own frame: the list fills it.
    pub(crate) fn comment_window(&mut self, ui: &mut egui::Ui) {
        // Below the title bar, where there is one.
        let rect = ui.available_rect_before_wrap();
        self.comment_list_press(rect);
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, self.theme.bg);
        self.draw_comment_list(&painter, rect);
    }

    /// Draws the list inside the main window, when it is drawn there.
    pub(crate) fn comment_list_ui(&mut self, ctx: &egui::Context) {
        let Some(rect) = self.comment_list_inside() else {
            if !self.out.comments_open() {
                self.comment_list.rect = None;
            }
            return;
        };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("comment list")));
        kit::menu::frame(&painter, &self.theme, rect);
        // The rows stand on the window's ground, as they do in a window of their own.
        painter.rect_filled(rect.shrink(1.0), 5.0, self.theme.bg);
        self.draw_comment_list(&painter, rect);
    }

    fn comment_list_press(&mut self, rect: Rect) {
        self.comment_list.rect = Some(rect);
        let pointer = self.pointer_in(Part::Comments, rect);
        self.comment_list.hover = pointer.over;
        let layout = self.comment_list_layout_in(rect);
        let d = crate::scroll::wheel(&self.turned(&pointer)).y;
        if d != 0.0 && pointer.over.is_some_and(|p| layout.list.contains(p)) {
            self.did(places::COMMENTS_LIST, Kind::Wheel);
            self.comment_list.scroll -= d;
        }
        self.comment_list.scroll = self.comment_list.scroll.clamp(0.0, (layout.total - layout.list.height()).max(0.0));
        let Some(p) = pointer.press() else { return };
        if let Some((filter, _)) = layout.filters.iter().find(|(_, r)| r.contains(p)) {
            self.press_on(places::COMMENTS_FILTER);
            self.does(Kind::Click);
            (self.comment_list.filter, self.comment_list.scroll) = (*filter, 0.0);
        } else if let Some((id, _)) = layout.rows.iter().find(|(_, r)| r.contains(p) && layout.list.contains(p)) {
            self.press_on(places::COMMENTS_ROW);
            self.does(Kind::Click);
            self.go_to_conversation(*id);
        } else if let Some((rect, args)) =
            [(layout.add, json!({})), (layout.song, json!({ "on": "song" }))].into_iter().find(|(r, _)| r.contains(p))
        {
            let _ = rect;
            self.press_on(places::COMMENTS_BUTTON);
            self.does(Kind::Click);
            self.run_command("comment.add", args);
            self.comments.keep_open = true;
        } else if layout.pins.contains(p) {
            self.press_on(places::COMMENTS_BUTTON);
            self.does(Kind::Click);
            self.run_command(TOGGLE, Value::Null);
        } else {
            self.press_on(places::COMMENTS_REST);
        }
    }

    /// A row's click: the playhead goes to the conversation, what it is on is selected and
    /// brought into view, and it opens at its pin. One on something deleted only opens.
    pub(crate) fn go_to_conversation(&mut self, id: ConversationId) {
        let Some(c) = self.session.comments().conversation(id).cloned() else { return };
        self.show_comments();
        if c.on.exists_in(self.session.project()) {
            if let Some(t) = self.session.comment_secs(&c.on) {
                self.session.view_mut().cursor = t;
                self.reveal = true;
            }
            let project = self.session.project();
            let track = match &c.on {
                Target::Items { items } => {
                    let live: Vec<_> = items.iter().copied().filter(|id| project.item(*id).is_some()).collect();
                    let track = live.first().and_then(|id| project.item(*id)).map(|r| r.track.id);
                    self.session.view_mut().selection.items = live.into_iter().collect();
                    track
                }
                Target::Track { track } => {
                    self.session.view_mut().selection.tracks = [*track].into();
                    Some(*track)
                }
                Target::Section { section } => {
                    self.pick_section(*section);
                    None
                }
                _ => None,
            };
            // Its row into sight, a third of the way down, when it is not.
            if let Some(row) = track.and_then(|track| self.track_rows().into_iter().find(|r| r.track == track))
                && (row.top < self.scroll_y || row.top + row.h > self.scroll_y + self.view_h)
            {
                self.scroll_y = (row.top - self.view_h / 3.0).max(0.0);
            }
        }
        self.open_conversation(id);
        self.comments.keep_open = true;
    }

    fn draw_comment_list(&mut self, painter: &Painter, rect: Rect) {
        let t = &self.theme;
        let layout = self.comment_list_layout_in(rect);
        let hover = self.comment_list.hover;
        let conversations = self.session.comments().conversations();
        let count = |f: Filter| conversations.iter().filter(|c| f.lists(c)).count();
        if let (Some(first), Some(last)) = (layout.filters.first(), layout.filters.last()) {
            kit::button::group(painter, t, first.1, last.1);
        }
        for (filter, r) in &layout.filters {
            let words = format!("{} {}", filter.title(), count(*filter));
            kit::button::grouped(painter, t, *r, &words, State::hovered(*r, hover), *filter == self.comment_list.filter);
        }

        let clip = crate::scroll::view(painter, layout.list, crate::scroll::Axis::Down);
        let open = self.session.view().conversation;
        let listed = self.listed();
        if listed.is_empty() {
            let hint = match self.comment_list.filter {
                Filter::Resolved => "Nothing is resolved yet.".to_string(),
                _ => match self.key_label("comment.add") {
                    Some(key) => format!("No comments. {key} adds one on what is selected."),
                    None => "No comments. Add comment adds one on what is selected.".to_string(),
                },
            };
            let galley = painter.layout(hint, FontId::proportional(11.0), t.dim, layout.list.width());
            clip.galley(layout.list.left_top() + vec2(2.0, 4.0), galley, t.dim);
        }
        let now = crate::comments::now_ms();
        let mut lines = Vec::new();
        for (id, row) in &layout.rows {
            let Some(c) = conversations.iter().find(|c| c.id == *id) else { continue };
            let state = State::hovered(*row, hover.filter(|p| layout.list.contains(*p)));
            lines.push((c.id, self.draw_row(&clip, row, c, open == Some(c.id), state, now)));
        }
        crate::scroll::draw_bar(
            painter,
            t,
            Rect::from_min_size(layout.list.right_top() + vec2(2.0, 0.0), vec2(3.0, layout.list.height())),
            layout.list.height(),
            layout.total,
            self.comment_list.scroll,
        );

        kit::button::text(painter, t, layout.add, "Add comment", State::hovered(layout.add, hover), false);
        kit::button::text(painter, t, layout.song, "On the song", State::hovered(layout.song, hover), false);
        kit::button::text(painter, t, layout.pins, "Pins", State::hovered(layout.pins, hover), !self.comment_list.hidden);
        let pressable = [layout.add, layout.song, layout.pins].into_iter().chain(layout.filters.iter().map(|(_, r)| *r));
        let over_row = layout.rows.iter().any(|(_, r)| hover.is_some_and(|p| r.contains(p) && layout.list.contains(p)));
        if hover.is_some_and(|p| pressable.clone().any(|r| r.contains(p))) || over_row {
            painter.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // A row is as tall as its message: drawn again when one turned out otherwise.
        let mut changed = false;
        for (id, n) in lines {
            changed |= self.comment_list.lines.insert(id, n) != Some(n);
        }
        if changed {
            painter.ctx().request_repaint();
        }
    }

    /// A row: what it is on and where; who wrote first and what, on two lines at most; how
    /// many replies and who wrote last, and whether it is resolved or new. Says how many
    /// lines the message took.
    fn draw_row(&self, clip: &Painter, row: &Rect, c: &Conversation, lit: bool, state: State, now: u64) -> usize {
        let t = &self.theme;
        let gone = !c.on.exists_in(self.session.project());
        let resolved = !c.is_open();
        let ground = match state {
            State::Hover | State::Press => t.button,
            _ => t.panel,
        };
        clip.rect_filled(*row, 5.0, ground);
        let edge = Rect::from_min_size(row.min, vec2(2.0, row.height()));
        clip.rect_filled(edge, egui::CornerRadius { nw: 5, sw: 5, ne: 0, se: 0 }, if resolved { t.faint } else { t.accent });
        if lit {
            clip.rect_stroke(*row, 5.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
        let (left, right) = (row.left() + 10.0, row.right() - 8.0);
        let width = right - left;

        // What it is on, and where.
        let (what, sub) = self.target_words(&c.on);
        let top = row.top() + ROW_TOP;
        let sub = crate::scroll::fitted(clip, &sub, FontId::proportional(10.0), t.dim, width * 0.6);
        let sub_w = sub.size().x;
        clip.galley(pos2(right - sub_w, top + 1.5), sub, t.dim);
        let what_ink = if gone { t.dim } else { t.text };
        let what = crate::scroll::fitted(clip, &what, FontId::proportional(12.0), what_ink, width - sub_w - 8.0);
        clip.galley(pos2(left, top), what, what_ink);

        // The first message, who wrote it first.
        let first = c.messages.first();
        let mut job = egui::text::LayoutJob::default();
        let format =
            |size: f32, colour| egui::TextFormat { font_id: FontId::proportional(size), color: colour, ..Default::default() };
        let text_ink = if resolved { t.dim } else { t.text };
        match first {
            Some(m) => {
                let who = self.session.comments().name(m.by).unwrap_or("Someone");
                job.append(&format!("{who}  "), 0.0, format(11.5, t.dim));
                self.said(&mut job, &m.text, 11.5, text_ink, true);
            }
            None => job.append("Every message was deleted", 0.0, format(11.5, t.dim)),
        }
        job.wrap =
            egui::text::TextWrapping { max_width: width, max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
        let message = clip.layout_job(job);
        let lines = message.rows.len();
        clip.galley(pos2(left, row.top() + MESSAGE_Y - 2.0), message, text_ink);

        // How many replies and who wrote last; resolved, or new.
        let foot = row.bottom() - 6.0;
        let small = FontId::proportional(10.0);
        let said = match (c.messages.len(), c.messages.last()) {
            (0, _) | (_, None) => String::new(),
            (1, Some(m)) => ago(m.id.unix_ms(), now),
            (n, Some(m)) => {
                let who = self.session.comments().name(m.by).unwrap_or("someone");
                let replies = if n == 2 { "1 reply".to_string() } else { format!("{} replies", n - 1) };
                format!("{replies} · latest {who}, {}", ago(m.id.unix_ms(), now))
            }
        };
        let state_word = match (resolved, self.is_new(c)) {
            (true, _) => Some(("resolved", t.dim)),
            (false, true) if self.names_me(c) => Some(("new · names you", t.armed)),
            (false, true) => Some(("new", t.armed)),
            _ => None,
        };
        let word_w = match state_word {
            Some((word, ink)) => clip.text(pos2(right, foot), Align2::RIGHT_BOTTOM, word, small.clone(), ink).width() + 8.0,
            None => 0.0,
        };
        let said = crate::scroll::fitted(clip, &said, small, t.dim, width - word_w);
        clip.galley(pos2(left, foot - said.size().y), said, t.dim);
        lines
    }
}
