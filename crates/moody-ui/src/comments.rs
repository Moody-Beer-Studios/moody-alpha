//! Comments in the window (O-1; the design page's section `comments`, step 3): a pin on an
//! item and after a track's name, and the conversation that opens at a pin, over the
//! window. The conversations are the session's (`moody_core`, `comments.jsonl`); here is
//! what the window adds: who writes, the lines not yet in the file, the field and where
//! the conversation hangs.
//!
//! - A click on a pin opens its conversation; it selects and moves nothing.
//! - `⌥C` (*Add comment*) opens an empty one on what is selected (`Session::comment_target`).
//!   Nothing exists until its first message is sent with Enter; Escape leaves nothing.
//! - Escape, the cross or a press beside it close it. What was typed in an existing
//!   conversation and not sent is kept for it until the project closes.
//! - *Resolve* closes it and takes its pin away; *Reopen* or a reply opens it again.
//! - `@` in the field lists who can be named: whoever has written here. Typing narrows it,
//!   Enter or Tab takes the line chosen, the arrows choose, Escape puts the list away. A
//!   name is kept as its author's id (`moody_model::mark_names`) and drawn in the accent.
//!
//! The conversation open is the session's `View::conversation`, so that *Next comment* and
//! *Previous comment* open theirs too. A new one before its first message is the window's
//! alone.

use crate::app::App;
use crate::assistant::{Ask, AskButton};
use crate::field::TextField;
use crate::gestures::{Kind, headers, lanes, overlays as places, ruler};
use crate::kit::{self, State, comment};
use crate::lanes::GlobalLane;
use crate::pointer::Part;
use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use moody_model::{AuthorId, Conversation, ConversationId, Event, EventId, Item, ItemId, SectionId, Target, TrackId};
use serde_json::json;
use std::collections::HashMap;

/// The conversation's width, its title line, the room round its messages and field, the
/// field's height, and how tall its messages grow before the oldest go out of sight.
pub(crate) const WIDTH: f32 = 300.0;
const HEAD_H: f32 = 40.0;
const PAD: f32 = 10.0;
const FIELD_H: f32 = 26.0;
const MESSAGES_MOST: f32 = 230.0;
const GAP: f32 = 8.0;
const NAME_FONT: f32 = 10.5;
const TEXT_FONT: f32 = 12.0;
const RESOLVE_W: f32 = 58.0;
const BUTTON_H: f32 = 22.0;
/// How many names the `@` list shows at most.
const NAMES_MOST: usize = 5;

/// What the window keeps of the comments.
#[derive(Default)]
pub(crate) struct Comments {
    /// A new conversation before its first message: what it will be on.
    draft: Option<Target>,
    field: TextField,
    /// Whose the field is: a conversation's, or none for the draft.
    field_of: Option<Option<ConversationId>>,
    /// What was typed in a conversation and not sent, kept until the project closes.
    typed: HashMap<ConversationId, String>,
    /// Where it hangs from, as last found: under its pin.
    at: Option<Pos2>,
    /// How tall its messages were when last drawn.
    measured: Option<f32>,
    /// How far the messages are scrolled back from the newest, in points: the wheel shows
    /// the older ones, which a long conversation puts out of sight above.
    back: f32,
    hover: Option<Pos2>,
    /// Lines written that are not in the file yet: an untitled project's, until it has a
    /// folder.
    unwritten: Vec<Event>,
    author: Option<AuthorId>,
    /// The list opened it with a press in its own window, which the main window hears of
    /// next as a press beside the conversation: that one does not close it.
    pub(crate) keep_open: bool,
    /// A message of one's own whose words are in the field to be changed.
    editing: Option<EventId>,
    /// Where each message was drawn last, in the open conversation.
    message_rects: Vec<(EventId, Rect)>,
    /// The line of the `@` list chosen with the arrows.
    name_chosen: usize,
    /// How long the file was when last read, and when that was looked at.
    file_len: Option<u64>,
    file_checked: f64,
    /// The field's words when Escape put the `@` list away: it stays away until they change.
    names_away: Option<String>,
    /// Where the assistant's buttons were drawn last, in the open conversation.
    ask_buttons: Vec<(AskButton, Rect)>,
}

impl Comments {
    /// What a project closing leaves: nothing open, nothing typed. The author stays.
    pub(crate) fn forget(&mut self) {
        *self = Comments { author: self.author, ..Comments::default() };
    }
}

/// A pin on screen: on an item, or after a track's name in its header.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentPin {
    pub conversation: ConversationId,
    /// The room it takes and is pressed in.
    pub rect: Rect,
    pub on: PinOn,
}

/// Where a pin is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinOn {
    /// In an item's lower right corner.
    Item,
    /// After a track's name.
    Header,
    /// In the Comments lane, at its bar or the start of its stretch.
    Lane,
    /// In the Sections lane, at a section's end.
    Section,
}

/// What pins stand side by side on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Host {
    Item(ItemId),
    Track(TrackId),
    Section(SectionId),
    /// Each place in time has its own.
    Time,
}

/// Where the parts of the open conversation are.
#[derive(Clone, Debug, PartialEq)]
pub struct ConversationLayout {
    /// None while it is a new one, before its first message.
    pub conversation: Option<ConversationId>,
    pub rect: Rect,
    pub head: Rect,
    /// Resolve, or Reopen on a resolved one; none on a new one.
    pub resolve: Option<Rect>,
    pub close: Rect,
    pub messages: Rect,
    pub field: Rect,
    /// The `@` list over the field while a name is typed, and where each of its names is.
    pub names: Option<Rect>,
    pub name_rows: Vec<(AuthorId, Rect)>,
}

/// The `@` before the caret that a name is being typed after, and what follows it: none
/// once a space or a mark follows it, or when the `@` is inside a word (an address).
fn name_typed(field: &TextField) -> Option<(usize, &str)> {
    let head = &field.text()[..field.caret()];
    let at = head.rfind('@')?;
    let typed = &head[at + 1..];
    let inside = head[..at].chars().next_back().is_some_and(crate::field::is_word);
    (!inside && typed.chars().all(crate::field::is_word)).then_some((at, typed))
}

/// The name of who writes on this computer when the settings name none: the account's.
fn account_name() -> String {
    let name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Me".into(),
    }
}

/// How long ago a line was written, in a few characters: *now*, *5 min*, *3 h*, *26 Nov*.
pub(crate) fn ago(then_ms: u64, now_ms: u64) -> String {
    let secs = now_ms.saturating_sub(then_ms) / 1000;
    match secs {
        0..60 => "now".into(),
        60..3600 => format!("{} min", secs / 60),
        3600..86_400 => format!("{} h", secs / 3600),
        _ => {
            // The civil date from a day count (Howard Hinnant's algorithm), in UTC.
            let z = (then_ms / 86_400_000) as i64 + 719_468;
            let doe = z.rem_euclid(146_097);
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let day = doy - (153 * mp + 2) / 5 + 1;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{day} {}", MONTHS[(month - 1) as usize])
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl App {
    /// Tells the session who writes: the id kept on this computer and the name in the
    /// settings, else the account's.
    pub(crate) fn share_author(&mut self) {
        let id = *self.comments.author.get_or_insert_with(|| self.machine.author());
        let set = self.settings.text("comment_name").trim();
        let name = if set.is_empty() { account_name() } else { set.to_string() };
        let author = self.session.author();
        if author.id != id || author.name != name {
            self.session.set_author(moody_core::Author { id, name });
        }
    }

    /// Adds what was written to the project's `comments.jsonl` at once, not with the next
    /// save; an untitled project keeps it until it has a folder.
    pub(crate) fn write_comments(&mut self) {
        let lines = self.session.take_comment_lines();
        self.comments.unwritten.extend(lines);
        if self.comments.unwritten.is_empty() {
            return;
        }
        let Some(store) = self.store() else { return };
        match store.append_comments(&self.comments.unwritten) {
            Ok(()) => self.comments.unwritten.clear(),
            Err(e) => self.message = format!("comments not written: {e}"),
        }
    }

    /// Lines another program added to the file (`moody mcp`, a synced folder) are taken in
    /// within a second, whether or not anything else happens in the window.
    pub(crate) fn watch_comments(&mut self, ctx: &egui::Context, now: f64) {
        if self.store().is_none() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if (now - self.comments.file_checked).abs() < 0.5 {
            return;
        }
        self.comments.file_checked = now;
        let Some(file) = self.store().map(|s| s.comments_file()) else { return };
        let len = std::fs::metadata(file).map(|m| m.len()).ok();
        if len == self.comments.file_len {
            return;
        }
        self.comments.file_len = len;
        let Some(store) = self.store() else { return };
        match store.read_comments() {
            Ok(read) => self.session.merge_comments(&read),
            Err(e) => self.message = format!("comments: {e}"),
        }
        // Answered from outside (`moody mcp`): what it said here is old news.
        self.clear_answered_asks();
    }

    /// The conversations that have a pin: the open ones, the resolved ones too while the
    /// list shows them, and the one open at its pin; none while the comments are hidden.
    fn pinned(&self) -> impl Iterator<Item = &Conversation> {
        let open = self.session.view().conversation;
        let (shown, filter) = (self.comments_shown(), self.comment_filter());
        self.session.comments().conversations().iter().filter(move |c| shown && (filter.pins(c) || open == Some(c.id)))
    }

    /// The conversations with a pin after the name of `track`.
    pub(crate) fn header_pins(&self, track: TrackId) -> usize {
        self.pinned().filter(|c| c.on == Target::Track { track }).count()
    }

    /// Where `id` is drawn: the first row it is in, a track's own (where it plays) before
    /// its lane rows.
    fn item_box(&self, lanes: Rect, id: ItemId) -> Option<Rect> {
        let project = self.session.project();
        let span = |item: &Item, top: f32, h: f32| {
            let (x0, x1) = (self.x_of(lanes, item.start), self.x_of(lanes, item.end()));
            Rect::from_min_max(pos2(x0, top + 1.0), pos2(x1.max(x0 + 1.0), top + h - 3.0))
        };
        for row in self.track_rows() {
            let Some(track) = project.track(row.track) else { continue };
            let top = lanes.top() + row.top - self.scroll_y;
            let drop = crate::timeline::own_drop(track);
            let own = match track.has_takes() {
                true => track.played(self.alone_on(track)).into_iter().rfind(|p| p.item.id == id).map(|p| p.item),
                false => track.lanes[0].items.iter().find(|i| i.id == id).cloned(),
            };
            if let Some(item) = own {
                return Some(span(&item, top + drop, row.h - drop));
            }
            for (n, lane) in row.lanes.iter().enumerate() {
                if let Some(item) = track.lane(*lane).and_then(|l| l.items.iter().find(|i| i.id == id)) {
                    return Some(span(item, lanes.top() + row.lane_top(n) - self.scroll_y, row.lane_h(n)));
                }
            }
        }
        None
    }

    /// The `n`th pin on an item drawn in `host`: in its lower right corner, as the upper
    /// corners are the fades and the top the gain, further pins to the left.
    fn item_pin(host: Rect, n: usize) -> Rect {
        let x = (host.right() - 22.0 - n as f32 * comment::STEP).max(host.left() + 2.0);
        let y = (host.bottom() - 18.0).max(host.top() + 1.0);
        Rect::from_min_size(pos2(x - 2.0, y - 2.0), comment::ROOM)
    }

    /// Every pin in sight: on the items in the lanes, and in the headers.
    pub fn comment_pins(&self) -> Vec<CommentPin> {
        self.comment_pins_in(self.lanes)
    }

    pub(crate) fn comment_pins_in(&self, lanes: Rect) -> Vec<CommentPin> {
        let mut pins = Vec::new();
        let mut side: HashMap<Host, usize> = HashMap::new();
        for c in self.pinned() {
            let Some(host) = self.pin_host(&c.on) else { continue };
            let n = side.entry(host).or_default();
            if let Some((rect, on)) = self.pin_rect(lanes, &c.on, *n) {
                pins.push(CommentPin { conversation: c.id, rect, on });
            }
            *n += 1;
        }
        pins
    }

    /// What the pin of a conversation on `on` stands on: none for the song.
    fn pin_host(&self, on: &Target) -> Option<Host> {
        match on {
            Target::Items { items } => {
                items.iter().copied().find(|id| self.session.project().item(*id).is_some()).map(Host::Item)
            }
            Target::Track { track } => Some(Host::Track(*track)),
            Target::Section { section } => Some(Host::Section(*section)),
            Target::Bar { .. } | Target::Stretch { .. } => Some(Host::Time),
            Target::Song => None,
        }
    }

    /// Where the `n`th pin on what `on` names is, when that is in sight: on an item, in a
    /// header, in the Comments lane at its bar or the start of its stretch, in the Sections
    /// lane at a section's end (beside a marker's flag).
    fn pin_rect(&self, lanes: Rect, on: &Target, n: usize) -> Option<(Rect, PinOn)> {
        let step = n as f32 * comment::STEP;
        match (on, self.pin_host(on)?) {
            (_, Host::Item(host)) => {
                let rect = Self::item_pin(self.item_box(lanes, host)?, n);
                lanes.intersects(rect).then_some((rect, PinOn::Item))
            }
            (_, Host::Track(track)) => {
                let row = self.track_rows().into_iter().find(|r| r.track == track)?;
                let room = self.header_layout(lanes, &row).comments?;
                let rect = Rect::from_min_size(pos2(room.left() + step, room.top()), comment::ROOM);
                (rect.bottom() > lanes.top()).then_some((rect, PinOn::Header))
            }
            (_, Host::Section(id)) => {
                let lane = self.sections_rect(lanes);
                let (section, block) = self.section_blocks(lane).into_iter().find(|(s, _)| s.id == id)?;
                // Inside the last points of a region, which resize it.
                let x = match section.is_marker() {
                    true => block.right() + 1.0 + step,
                    false => (block.right() - 28.0 - step).max(block.left() + 2.0),
                };
                let rect = Rect::from_min_size(pos2(x, block.top() + 1.0), comment::ROOM);
                (lane.height() > 0.0 && lane.intersects(rect)).then_some((rect, PinOn::Section))
            }
            (Target::Bar { at: ticks } | Target::Stretch { start: ticks, .. }, Host::Time) => {
                let lane = self.comments_rect(lanes);
                let x = self.x_of(lanes, moody_core::secs_at(&self.session.project().props.tempo, *ticks));
                let rect = Rect::from_min_size(pos2(x + 1.0, lane.top() + 1.0), comment::ROOM);
                (lane.height() > 0.0 && lane.intersects(rect)).then_some((rect, PinOn::Lane))
            }
            _ => None,
        }
    }

    /// The global lane a conversation on `on` has its pin in, if any.
    fn pin_lane(on: &Target) -> Option<GlobalLane> {
        match on {
            Target::Bar { .. } | Target::Stretch { .. } => Some(GlobalLane::Comments),
            Target::Section { .. } => Some(GlobalLane::Sections),
            _ => None,
        }
    }

    /// What is open at its pin: a conversation, or a new one (`None`).
    fn opened(&self) -> Option<Option<ConversationId>> {
        if self.comments.draft.is_some() {
            return Some(None);
        }
        let id = self.session.view().conversation?;
        self.session.comments().conversation(id).map(|_| Some(id))
    }

    /// Where the open conversation hangs from: under its pin, or where the pin of a new
    /// one will be; else where it was last.
    fn conversation_anchor(&self, lanes: Rect) -> Option<Pos2> {
        let under = |r: Rect| r.left_bottom() + vec2(2.0, 1.0);
        let on = match self.opened()? {
            Some(id) => {
                if let Some(pin) = self.comment_pins_in(lanes).into_iter().find(|p| p.conversation == id) {
                    return Some(under(pin.rect));
                }
                self.session.comments().conversation(id)?.on.clone()
            }
            None => self.comments.draft.clone()?,
        };
        // Where its pin will be: after those already on the same thing.
        let host = self.pin_host(&on);
        let n = self.pinned().filter(|c| host.is_some() && self.pin_host(&c.on) == host).count();
        if let Some((rect, _)) = self.pin_rect(lanes, &on, n) {
            return Some(under(rect));
        }
        match &on {
            Target::Track { track } => {
                let row = self.track_rows().into_iter().find(|r| r.track == *track)?;
                let head = self.header_layout(lanes, &row);
                Some(pos2(head.name.right() + 2.0, head.name.bottom()))
            }
            _ => self.session.comment_secs(&on).map(|t| pos2(self.x_of(lanes, t), lanes.top() + 4.0)),
        }
        .or(self.comments.at)
    }

    /// Where the open conversation's parts are; none while none is open.
    pub fn conversation_layout(&self) -> Option<ConversationLayout> {
        let conversation = self.opened()?;
        let at = self.conversation_anchor(self.lanes).unwrap_or(self.lanes.center_top());
        let empty = conversation.is_none();
        let messages_h = if empty { 16.0 } else { self.comments.measured.unwrap_or(40.0).clamp(16.0, MESSAGES_MOST) };
        let height = HEAD_H + PAD + messages_h + PAD + FIELD_H + 8.0;
        let window = self.window;
        let x = at.x.min(window.right() - 6.0 - WIDTH).max(window.left() + 6.0);
        let y = match at.y + height > window.bottom() - 6.0 {
            // Above the pin where it would run out of the window below it.
            true => (at.y - 24.0 - height).max(window.top() + 6.0),
            false => at.y,
        };
        let rect = Rect::from_min_size(pos2(x, y), vec2(WIDTH, height));
        let head = Rect::from_min_size(rect.min, vec2(WIDTH, HEAD_H));
        let close = Rect::from_center_size(pos2(rect.right() - 6.0 - BUTTON_H * 0.5, head.center().y), vec2(BUTTON_H, BUTTON_H));
        let resolve = (!empty).then(|| {
            Rect::from_center_size(pos2(close.left() - 4.0 - RESOLVE_W * 0.5, head.center().y), vec2(RESOLVE_W, BUTTON_H))
        });
        let messages = Rect::from_min_size(pos2(rect.left() + PAD, head.bottom() + PAD), vec2(WIDTH - 2.0 * PAD, messages_h));
        let field = Rect::from_min_size(pos2(rect.left() + 8.0, messages.bottom() + PAD), vec2(WIDTH - 16.0, FIELD_H));
        // The `@` list stands on the field, over the newest messages.
        let choices = self.name_choices();
        let names = (!choices.is_empty()).then(|| {
            let h = choices.len() as f32 * kit::menu::LINE_H + 2.0 * kit::menu::PAD;
            Rect::from_min_max(pos2(field.left(), field.top() - 3.0 - h), pos2(field.right(), field.top() - 3.0))
        });
        let name_rows = names.map_or(Vec::new(), |names| {
            let row = |n: usize| {
                let top = names.top() + kit::menu::PAD + n as f32 * kit::menu::LINE_H;
                Rect::from_min_size(pos2(names.left(), top), vec2(names.width(), kit::menu::LINE_H))
            };
            choices.iter().enumerate().map(|(n, (id, _))| (*id, row(n))).collect()
        });
        Some(ConversationLayout { conversation, rect, head, resolve, close, messages, field, names, name_rows })
    }

    /// Who the `@` list offers for what is typed after the `@`: whoever has written here
    /// but the one writing, by name, whose name starts with it.
    pub(crate) fn name_choices(&self) -> Vec<(AuthorId, String)> {
        let Some((_, typed)) = self.opened().and_then(|_| name_typed(&self.comments.field)) else { return Vec::new() };
        if self.comments.names_away.as_deref() == Some(self.comments.field.text()) {
            return Vec::new();
        }
        let me = self.session.author().id;
        let typed = typed.to_lowercase();
        let mut people = self.session.people();
        // The assistant first: it is the one most often named.
        people.sort_by_key(|(id, n)| (*id != moody_model::ASSISTANT, n.to_lowercase()));
        people.into_iter().filter(|(id, n)| *id != me && n.to_lowercase().starts_with(&typed)).take(NAMES_MOST).collect()
    }

    /// The name chosen goes into the field in place of what was typed after the `@`.
    fn take_name(&mut self, name: &str) {
        if let Some((at, _)) = name_typed(&self.comments.field) {
            self.comments.field.replace_before(at, &format!("@{name} "));
        }
        self.comments.name_chosen = 0;
    }

    /// The words of a message as they are drawn: a name in the accent colour, under the name
    /// its author last wrote under. `one_line` puts the line breaks out.
    pub(crate) fn said(&self, job: &mut egui::text::LayoutJob, text: &str, size: f32, ink: egui::Color32, one_line: bool) {
        let format = |colour| egui::TextFormat { font_id: FontId::proportional(size), color: colour, ..Default::default() };
        for piece in moody_model::pieces(text) {
            match piece {
                moody_model::Said::Words(w) if one_line => job.append(&w.replace('\n', " "), 0.0, format(ink)),
                moody_model::Said::Words(w) => job.append(w, 0.0, format(ink)),
                moody_model::Said::Name(id) => {
                    let name = match self.session.comments().name(id) {
                        _ if id == moody_model::ASSISTANT => moody_model::ASSISTANT_NAME.to_string(),
                        Some(n) => n.to_string(),
                        None if id == self.session.author().id => self.session.author().name.clone(),
                        None => "someone".to_string(),
                    };
                    job.append(&format!("@{name}"), 0.0, format(self.theme.accent));
                }
            }
        }
    }

    /// Opens a new conversation on what is selected (`comment.add` with no words): the
    /// field opens at once where its pin will be, and nothing is kept until it is sent.
    pub(crate) fn new_comment(&mut self, args: &serde_json::Value) {
        let text = |key: &str| args.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let at = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
        match self.session.comment_target(&text("on"), &text("id"), at) {
            Ok(target) => {
                self.session.view_mut().conversation = None;
                self.show_comments();
                if let Some(lane) = Self::pin_lane(&target) {
                    self.show_lane(lane);
                }
                self.comments.draft = Some(target);
                self.comments.at = None;
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    /// Opens `id` at its pin.
    pub(crate) fn open_conversation(&mut self, id: ConversationId) {
        self.comments.draft = None;
        self.comments.at = None;
        self.session.view_mut().conversation = Some(id);
    }

    /// Closes what is open; what was typed in an existing one is kept for it.
    pub(crate) fn close_conversation(&mut self) -> bool {
        let open = self.opened().is_some();
        self.keep_typed();
        self.comments.draft = None;
        self.comments.field_of = None;
        self.session.view_mut().conversation = None;
        open
    }

    fn keep_typed(&mut self) {
        // What was being changed is not a reply to keep.
        if self.comments.editing.take().is_some() {
            return;
        }
        if let Some(Some(id)) = self.comments.field_of {
            let typed = self.comments.field.text().to_string();
            match typed.is_empty() {
                true => self.comments.typed.remove(&id),
                false => self.comments.typed.insert(id, typed),
            };
        }
    }

    /// Whether the field of a conversation has the keys.
    pub(crate) fn conversation_typing(&self) -> bool {
        self.opened().is_some()
    }

    /// The field follows what is open: what was typed for it comes back.
    fn conversation_field(&mut self) {
        let now = self.opened();
        if now != self.comments.field_of {
            // A conversation opened (from its pin, a step, the list) brings the comments and
            // its lane back.
            if now.is_some() {
                self.show_comments();
            }
            let on = now.flatten().and_then(|id| self.session.comments().conversation(id)).map(|c| c.on.clone());
            if let Some(lane) = on.as_ref().and_then(Self::pin_lane) {
                self.show_lane(lane);
            }
            self.keep_typed();
            self.comments.editing = None;
            let typed = now.flatten().and_then(|id| self.comments.typed.get(&id).cloned()).unwrap_or_default();
            (self.comments.field, self.comments.field_of, self.comments.measured) = (TextField::new(typed), now, None);
            self.comments.back = 0.0;
            (self.comments.name_chosen, self.comments.names_away) = (0, None);
        }
    }

    /// Takes the pointer in the open conversation, before the parts under it: its buttons
    /// act; a press beside it closes it and goes on to what it lands on.
    pub(crate) fn conversation_pointer(&mut self) {
        self.conversation_field();
        self.mark_read();
        let keep = std::mem::take(&mut self.comments.keep_open);
        let Some(layout) = self.conversation_layout() else {
            self.comments.hover = None;
            return;
        };
        self.comments.at = Some(layout.rect.left_top());
        let pointer = self.pointer_in(Part::Conversation, layout.rect);
        self.comments.hover = pointer.over;
        let d = crate::scroll::wheel(&self.turned(&pointer)).y;
        let over_messages = |p: Pos2| layout.messages.contains(p) && !layout.names.is_some_and(|r| r.contains(p));
        if d != 0.0 && pointer.over.is_some_and(over_messages) {
            self.did(places::CONVERSATION_MESSAGES, Kind::Wheel);
            // Drawing keeps it within the messages.
            self.comments.back += d;
        }
        if let (true, Some(p), Some(c)) = (pointer.secondary, pointer.over, layout.conversation) {
            let on =
                self.comments.message_rects.iter().find(|(_, r)| r.contains(p) && layout.messages.contains(p)).map(|(m, _)| *m);
            if let Some(m) = on {
                self.did(places::CONVERSATION_MESSAGE, Kind::Right);
                if !self.message_lines(c, m).is_empty() {
                    self.open_context_on(p, crate::context::Target::Message(c, m));
                }
            }
        }
        let Some(p) = pointer.press() else {
            if pointer.pressed && !keep {
                self.close_conversation();
            }
            return;
        };
        let id = layout.conversation;
        let ask = self.comments.ask_buttons.iter().find(|(_, r)| r.contains(p)).map(|(b, _)| *b);
        if let (Some(button), Some(id)) = (ask, id) {
            self.press_on(places::CONVERSATION_ASK);
            self.does(Kind::Click);
            self.proposal_button(id, button);
        } else if layout.names.is_some_and(|r| r.contains(p)) {
            self.press_on(places::CONVERSATION_NAME);
            let names = self.name_choices();
            let name = layout.name_rows.iter().find(|(_, r)| r.contains(p)).and_then(|(id, _)| names.iter().find(|n| n.0 == *id));
            if let Some((_, name)) = name {
                self.does(Kind::Click);
                self.take_name(&name.clone());
            }
        } else if let Some((resolve, id)) = layout.resolve.zip(id).filter(|(r, _)| r.contains(p)) {
            let _ = resolve;
            self.press_on(places::CONVERSATION_RESOLVE);
            self.does(Kind::Click);
            let open = self.session.comments().conversation(id).is_some_and(|c| c.is_open());
            self.keep_typed();
            self.act(if open { "comment.resolve" } else { "comment.reopen" }, json!({ "conversation": id.to_string() }));
            if open {
                self.close_conversation();
            }
        } else if layout.close.contains(p) {
            self.press_on(places::CONVERSATION_CLOSE);
            self.does(Kind::Click);
            self.close_conversation();
        } else {
            self.press_on(places::CONVERSATION_REST);
        }
    }

    /// A press on a pin opens its conversation: it selects nothing and
    /// moves nothing.
    pub(crate) fn press_comment_pin(&mut self, p: Pos2, lanes: Rect, mods: egui::Modifiers) -> bool {
        // A `⌃`-press alone is a right click: on an item it opens the item's menu.
        if mods.ctrl && !mods.command {
            return false;
        }
        let in_timeline = |pin: &CommentPin| matches!(pin.on, PinOn::Item | PinOn::Header) && pin.rect.contains(p);
        let Some(pin) = self.comment_pins_in(lanes).into_iter().rfind(in_timeline) else { return false };
        self.press_on(if pin.on == PinOn::Header { headers::COMMENT_PIN } else { lanes::COMMENT_PIN });
        self.does(Kind::Click);
        self.open_conversation(pin.conversation);
        true
    }

    /// A press on a pin in the global lanes, the Comments lane's or one at a section's end:
    /// it opens its conversation, and picks nothing.
    pub(crate) fn press_lane_pin(&mut self, lanes: Rect, p: Pos2) -> bool {
        let in_lanes = |pin: &CommentPin| matches!(pin.on, PinOn::Lane | PinOn::Section) && pin.rect.contains(p);
        let Some(pin) = self.comment_pins_in(lanes).into_iter().rfind(in_lanes) else { return false };
        self.press_on(if pin.on == PinOn::Section { ruler::SECTION_PIN } else { ruler::COMMENT_PIN });
        self.does(Kind::Click);
        self.open_conversation(pin.conversation);
        true
    }

    /// The keys while a conversation is open: they go to its field. Enter sends, Escape
    /// closes.
    pub(crate) fn conversation_input(&mut self, events: &[egui::Event]) {
        self.conversation_field();
        for event in events {
            let choices = self.name_choices();
            let chosen = self.comments.name_chosen.min(choices.len().saturating_sub(1));
            match event {
                egui::Event::Text(text) | egui::Event::Paste(text) => {
                    self.comments.field.insert(text);
                    self.comments.name_chosen = 0;
                }
                egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => match physical_key.unwrap_or(*key) {
                    // While the `@` list is up, Enter and Tab take a name and the arrows choose one.
                    egui::Key::Enter | egui::Key::Tab if !choices.is_empty() => self.take_name(&choices[chosen].1),
                    egui::Key::ArrowDown if !choices.is_empty() => {
                        self.comments.name_chosen = (chosen + 1).min(choices.len() - 1)
                    }
                    egui::Key::ArrowUp if !choices.is_empty() => self.comments.name_chosen = chosen.saturating_sub(1),
                    egui::Key::Escape if !choices.is_empty() => {
                        self.comments.names_away = Some(self.comments.field.text().to_string());
                    }
                    egui::Key::Enter => self.send_comment(),
                    egui::Key::Escape if self.comments.editing.is_some() => {
                        // The message stays as it was; the field is for a reply again.
                        self.comments.editing = None;
                        self.comments.field = TextField::default();
                        self.message = "The message stays as it was".into();
                    }
                    egui::Key::Escape => {
                        self.close_conversation();
                        return;
                    }
                    key => {
                        self.comments.field.key(key, *modifiers);
                        self.comments.name_chosen = 0;
                    }
                },
                _ => {}
            }
        }
    }

    /// Sends what is typed: the first message of a new conversation, or a reply.
    fn send_comment(&mut self) {
        let text = self.comments.field.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let sent = match (self.comments.draft.clone(), self.opened(), self.comments.editing) {
            (None, Some(Some(id)), Some(message)) => self.session.edit_message(id, message, &text).map(|_| {
                self.comments.editing = None;
                format!("Changed a message on {}", self.on_words(id).0)
            }),
            (draft, opened, _) => self.send_new(draft, opened, &text),
        };
        let me = self.session.author().id;
        let ids = moody_model::named(&moody_model::mark_names(&text, &self.session.people()));
        let named: Vec<String> = ids
            .iter()
            .filter(|id| **id != me && **id != moody_model::ASSISTANT)
            .filter_map(|id| self.session.comments().name(*id).map(str::to_string))
            .collect();
        match sent {
            Ok(said) => {
                // What was sent shows at the foot.
                (self.comments.field, self.comments.back) = (TextField::default(), 0.0);
                self.message = match named.as_slice() {
                    [] => said,
                    names => format!("{said}, naming {}", and_list(names)),
                };
                // Naming the assistant asks it: about this conversation, here.
                if let Some(Some(id)) = self.opened() {
                    self.assistant.asks.remove(&id);
                    if ids.contains(&moody_model::ASSISTANT) {
                        self.ask_assistant(id);
                    }
                }
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    /// The first message of a new conversation, or a reply: what the status line says of it.
    fn send_new(
        &mut self,
        draft: Option<Target>,
        opened: Option<Option<ConversationId>>,
        text: &str,
    ) -> Result<String, moody_core::Error> {
        let text = text.to_string();
        match (draft, opened) {
            (Some(on), _) => self.session.start_conversation(on, &text).map(|id| {
                self.comments.draft = None;
                // The field is the conversation's now, and empty.
                self.comments.field_of = Some(Some(id));
                self.session.view_mut().conversation = Some(id);
                format!("Comment on {}", self.on_words(id).0)
            }),
            (None, Some(Some(id))) => {
                let was_open = self.session.comments().conversation(id).is_some_and(|c| c.is_open());
                self.session.reply(id, &text).map(|_| match was_open {
                    true => format!("Replied on {}", self.on_words(id).0),
                    false => format!("Replied on {}: it is open again", self.on_words(id).0),
                })
            }
            _ => Err(moody_core::Error::Refused("nothing is open to write in".into())),
        }
    }

    /// `comment.edit` with no words: the message's words go into the field of its
    /// conversation, opened, to be changed there; Enter keeps the change, Escape not.
    pub(crate) fn edit_in_field(&mut self, args: &serde_json::Value) {
        let text = |key: &str| args.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let conversation = match text("conversation").as_str() {
            "" => self.session.view().conversation,
            id => id.parse().ok(),
        };
        let me = self.session.author().id;
        let found = conversation.and_then(|c| self.session.comments().conversation(c)).and_then(|c| {
            let m = text("message").parse::<EventId>().ok()?;
            c.messages.iter().find(|x| x.id == m).map(|m| (c.id, m.id, m.by, m.text.clone()))
        });
        match found {
            None => self.message = "there is no such message".into(),
            Some((_, _, by, _)) if by != me => self.message = "only the one who wrote a message can change it".into(),
            Some((c, m, _, words)) => {
                self.open_conversation(c);
                // The field follows what is open before it takes the words.
                self.conversation_field();
                self.comments.editing = Some(m);
                // A name goes back into the field as it is read, and is kept as an id again.
                self.comments.field = TextField::new(self.session.comments().plain(&words));
            }
        }
    }

    /// Where each message of the open conversation was drawn.
    pub fn conversation_messages(&self) -> Vec<(EventId, Rect)> {
        match self.opened() {
            Some(Some(_)) => self.comments.message_rects.clone(),
            _ => Vec::new(),
        }
    }

    /// The menu of a message: changing and deleting one's own, and deleting the whole
    /// conversation for whoever started it.
    pub(crate) fn message_lines(
        &self,
        conversation: ConversationId,
        message: EventId,
    ) -> Vec<(crate::menu::MenuItem, serde_json::Value)> {
        use crate::menu::MenuItem;
        let Some(c) = self.session.comments().conversation(conversation) else { return Vec::new() };
        let me = self.session.author().id;
        let line = |id: &'static str, title: &str| MenuItem::Action { id, title: title.into(), shortcut: None, enabled: true };
        let (c_id, m_id) = (conversation.to_string(), message.to_string());
        let mut lines = Vec::new();
        if c.messages.iter().any(|m| m.id == message && m.by == me) {
            lines.push((line("comment.edit", "Edit message"), json!({ "conversation": c_id, "message": m_id })));
            lines.push((line("comment.delete", "Delete message"), json!({ "conversation": c_id, "message": m_id })));
        }
        if c.by == me {
            if !lines.is_empty() {
                lines.push((MenuItem::Separator, serde_json::Value::Null));
            }
            lines.push((line("comment.delete", "Delete conversation"), json!({ "conversation": c_id })));
        }
        lines
    }

    /// What a conversation is on and where, in words: the title line's two lines.
    pub(crate) fn on_words(&self, id: ConversationId) -> (String, String) {
        match self.session.comments().conversation(id) {
            Some(c) => self.target_words(&c.on),
            None => ("A comment".into(), String::new()),
        }
    }

    pub(crate) fn target_words(&self, on: &Target) -> (String, String) {
        let project = self.session.project();
        let tempo = &project.props.tempo;
        let bar = |secs: f64| tempo.bar_at_secs(secs).floor() as u32 + 1;
        let bars = |a: f64, b: f64| match (bar(a), bar((b - 1e-6).max(a))) {
            (p, q) if q > p => format!("bars {p}–{q}"),
            (p, _) => format!("bar {p}"),
        };
        match on {
            Target::Song => ("The song".into(), "as a whole".into()),
            Target::Track { track } => match project.track(*track) {
                Some(t) => (t.props.name.clone(), if t.children.is_empty() { "Track" } else { "Folder" }.into()),
                None => ("A track".into(), "the track was deleted".into()),
            },
            Target::Section { section } => match project.props.sections.iter().find(|s| s.id == *section) {
                Some(s) if s.is_marker() => (s.name.clone(), format!("Marker · {}", bars(s.start, s.start))),
                Some(s) => (s.name.clone(), format!("Section · {}", bars(s.start, s.end()))),
                None => ("A section".into(), "the section was removed".into()),
            },
            Target::Bar { at } => {
                let secs = moody_core::secs_at(tempo, *at);
                let (b, within) = tempo.bar_at(tempo.beat_at(secs));
                let beat = within.floor() as u32 + 1;
                let what = if within > 1e-6 { format!("Bar {}.{beat}", b + 1) } else { format!("Bar {}", b + 1) };
                (what, "A place in the song".into())
            }
            Target::Stretch { start, end } => {
                let (a, b) = (moody_core::secs_at(tempo, *start), moody_core::secs_at(tempo, *end));
                let mut what = bars(a, b);
                what[..1].make_ascii_uppercase();
                (what, "A stretch of the song".into())
            }
            Target::Items { items } => {
                let live: Vec<_> = items.iter().filter_map(|id| project.item(*id)).collect();
                let name = match (items.len(), live.first()) {
                    (1, Some(r)) => self.item_name(r.item),
                    (1, None) => "An item".into(),
                    (n, _) => format!("{n} items"),
                };
                if live.is_empty() {
                    let gone = if items.len() > 1 { "the items were deleted" } else { "the item was deleted" };
                    return (name, gone.into());
                }
                let mut tracks: Vec<&str> = Vec::new();
                for r in &live {
                    if !tracks.contains(&r.track.props.name.as_str()) {
                        tracks.push(&r.track.props.name);
                    }
                }
                let a = live.iter().map(|r| r.item.start).fold(f64::INFINITY, f64::min);
                let b = live.iter().map(|r| r.item.end()).fold(0.0, f64::max);
                let lead = if items.len() > 1 { "" } else { "Item · " };
                (name, format!("{lead}{} · {}", tracks.join(", "), bars(a, b)))
            }
        }
    }

    /// Draws the pins over the items and in the headers, and, for the open conversation,
    /// its place: a dashed edge round its items, a line down the lanes at its bar, a wash
    /// over its stretch.
    pub(crate) fn draw_comment_pins(&self, lane_clip: &Painter, head_clip: &Painter, lanes: Rect, hover: Option<Pos2>) {
        let t = &self.theme;
        let open = self.session.view().conversation;
        if let Some(c) = open.and_then(|id| self.session.comments().conversation(id)) {
            match &c.on {
                Target::Items { items } => {
                    for host in items.iter().filter_map(|id| self.item_box(lanes, *id)) {
                        dashed(lane_clip, host.shrink(1.0), t.text);
                    }
                }
                Target::Bar { at } => {
                    let x = self.x_of(lanes, moody_core::secs_at(&self.session.project().props.tempo, *at)).round();
                    lane_clip.vline(x, lanes.y_range(), Stroke::new(1.0, t.accent.gamma_multiply(0.7)));
                }
                Target::Stretch { start, end } => {
                    let tempo = &self.session.project().props.tempo;
                    let (x0, x1) = (
                        self.x_of(lanes, moody_core::secs_at(tempo, *start)),
                        self.x_of(lanes, moody_core::secs_at(tempo, *end)),
                    );
                    let wash = Rect::from_x_y_ranges(x0..=x1, lanes.y_range());
                    lane_clip.rect_filled(wash, 0.0, t.accent.gamma_multiply(0.07));
                    for x in [x0, x1] {
                        lane_clip.vline(x, lanes.y_range(), Stroke::new(1.0, t.accent.gamma_multiply(0.5)));
                    }
                }
                _ => {}
            }
        }
        for pin in self.comment_pins_in(lanes) {
            let painter = match pin.on {
                PinOn::Item => lane_clip,
                PinOn::Header => head_clip,
                PinOn::Lane | PinOn::Section => continue,
            };
            self.draw_pin(painter, &pin, hover);
        }
    }

    fn draw_pin(&self, painter: &Painter, pin: &CommentPin, hover: Option<Pos2>) {
        let Some(c) = self.session.comments().conversation(pin.conversation) else { return };
        let open = self.session.view().conversation == Some(c.id);
        let shown = comment::Pin { messages: c.messages.len(), resolved: !c.is_open(), lit: open, new: self.is_new(c) };
        comment::pin(painter, &self.theme, pin.rect, shown, State::hovered(pin.rect, hover));
    }

    /// Draws the Comments lane's conversations, a pole at a bar and a band over a stretch,
    /// each with its pin and its first words while there is room before the next; and the
    /// pins at the ends of sections.
    pub(crate) fn draw_comment_lane(&self, painter: &Painter, lanes: Rect, hover: Option<Pos2>) {
        let t = &self.theme;
        let lane = self.comments_rect(lanes);
        if lane.height() > 0.0 {
            let clip = painter.with_clip_rect(lane);
            let tempo = &self.session.project().props.tempo;
            let x = |ticks: i64| self.x_of(lanes, moody_core::secs_at(tempo, ticks));
            let open = self.session.view().conversation;
            let mut marks: Vec<(f32, Option<f32>, &Conversation)> = self
                .pinned()
                .filter_map(|c| match c.on {
                    Target::Bar { at } => Some((x(at), None, c)),
                    Target::Stretch { start, end } => Some((x(start), Some(x(end)), c)),
                    _ => None,
                })
                .collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (n, (x0, x1, c)) in marks.iter().enumerate() {
                let (x0, resolved, lit) = (*x0, !c.is_open(), open == Some(c.id));
                match x1 {
                    Some(x1) => {
                        let alpha = if resolved {
                            0.1
                        } else if lit {
                            0.42
                        } else {
                            0.22
                        };
                        let band = Rect::from_min_max(pos2(x0, lane.top() + 3.0), pos2(x1 - 1.0, lane.bottom() - 2.0));
                        clip.rect_filled(band, 2.0, t.accent.gamma_multiply(alpha));
                    }
                    None => {
                        let pole = Rect::from_min_max(pos2(x0.round(), lane.top() + 1.0), pos2(x0.round() + 1.0, lane.bottom()));
                        clip.rect_filled(pole, 0.0, t.accent.gamma_multiply(if resolved { 0.4 } else { 1.0 }));
                    }
                }
                // The first words, as far as the stretch or the next mark leaves room.
                let next = marks.get(n + 1).map_or(f32::INFINITY, |m| m.0);
                let room = x1.map_or(190.0, |x1| x1 - x0).min(next - x0) - 28.0;
                if let Some(first) = c.messages.first().filter(|_| room > 30.0) {
                    let who = self.session.comments().name(first.by).unwrap_or("Someone");
                    let words = format!("{who}: {}", self.session.comments().plain(&first.text));
                    let ink = if resolved { t.dim } else { t.text };
                    let galley = crate::scroll::fitted(&clip, &words, FontId::proportional(10.0), ink, room);
                    clip.galley(pos2(x0 + 23.0, lane.center().y - galley.size().y * 0.5), galley, ink);
                }
            }
        }
        let sections = painter.with_clip_rect(self.sections_rect(lanes));
        for pin in self.comment_pins_in(lanes) {
            match pin.on {
                PinOn::Lane => self.draw_pin(&painter.with_clip_rect(lane), &pin, hover),
                PinOn::Section => self.draw_pin(&sections, &pin, hover),
                PinOn::Item | PinOn::Header => {}
            }
        }
    }

    /// Draws the open conversation over the window.
    pub(crate) fn conversation_ui(&mut self, ctx: &egui::Context) {
        let Some(layout) = self.conversation_layout() else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("conversation")));
        let t = &self.theme;
        let hover = self.comments.hover;
        kit::menu::frame(&painter, t, layout.rect);
        let conversation = layout.conversation.and_then(|id| self.session.comments().conversation(id));
        let on = match (conversation, &self.comments.draft) {
            (Some(c), _) => c.on.clone(),
            (None, Some(on)) => on.clone(),
            (None, None) => return,
        };
        // The title line: what it is on and where, Resolve and the cross.
        let (what, sub) = self.target_words(&on);
        let text_right = layout.resolve.unwrap_or(layout.close).left() - 6.0;
        let left = layout.rect.left() + PAD;
        let room = text_right - left;
        let galley = crate::scroll::fitted(&painter, &what, FontId::proportional(12.5), t.text, room);
        painter.galley(pos2(left, layout.head.center().y - galley.size().y), galley, t.text);
        let galley = crate::scroll::fitted(&painter, &sub, FontId::proportional(NAME_FONT), t.dim, room);
        painter.galley(pos2(left, layout.head.center().y + 1.0), galley, t.dim);
        if let Some(resolve) = layout.resolve {
            let word = if conversation.is_some_and(|c| !c.is_open()) { "Reopen" } else { "Resolve" };
            kit::button::text(&painter, t, resolve, word, State::hovered(resolve, hover), false);
        }
        kit::button::close(&painter, t, layout.close, State::hovered(layout.close, hover));
        let y = layout.head.bottom();
        painter.hline(layout.rect.x_range(), y, Stroke::new(1.0, t.line));

        // The messages, the newest at the foot; the oldest go out of sight at the top, and the
        // wheel brings them back.
        let clip = crate::scroll::view(&painter, layout.messages, crate::scroll::Axis::Down);
        let width = layout.messages.width();
        struct Block {
            who: String,
            when: String,
            colour: egui::Color32,
            galley: std::sync::Arc<egui::Galley>,
            id: Option<EventId>,
            /// The assistant's buttons under the words: each, and whether it is the lit one.
            buttons: Vec<(AskButton, &'static str, bool)>,
        }
        let block = |who: String, when: String, colour, galley, id| Block { who, when, colour, galley, id, buttons: Vec::new() };
        let mut blocks: Vec<Block> = Vec::new();
        let me = self.session.author().id;
        let now = now_ms();
        match conversation {
            None => {
                let hint = "Nothing is kept until the first message is sent.".to_string();
                let galley = painter.layout(hint, FontId::proportional(NAME_FONT), t.dim, width);
                blocks.push(block(String::new(), String::new(), t.dim, galley, None));
            }
            Some(c) => {
                for m in &c.messages {
                    let who = self.session.comments().name(m.by).unwrap_or("Someone").to_string();
                    let mut when = ago(m.id.unix_ms(), now) + if m.edited { " · edited" } else { "" };
                    if self.comments.editing == Some(m.id) {
                        when += " · being changed";
                    }
                    if m.by == moody_model::ASSISTANT {
                        when = match &m.via {
                            Some(via) => format!("assistant · via {via} · {when}"),
                            None => format!("assistant · {when}"),
                        };
                    }
                    let colour = if m.by == me { t.accent } else { t.text };
                    let mut job = egui::text::LayoutJob::default();
                    self.said(&mut job, &m.text, TEXT_FONT, t.text, false);
                    job.wrap.max_width = width;
                    let galley = painter.layout_job(job);
                    blocks.push(block(who, when, colour, galley, Some(m.id)));
                    // Its proposal: what it would do, with Audition and Apply while it can
                    // still be applied.
                    if let Some(p) = &m.proposal {
                        // While it is auditioned the lanes have it: an item it removes is gone meanwhile.
                        let auditioning = self.assistant.audition.as_ref().is_some_and(|a| a.message == m.id);
                        let can = if auditioning { Ok(p.clone()) } else { self.session.proposal_of(c.id, m.id) };
                        let (line, buttons) = match (m.applied, can) {
                            (Some((by, at)), _) => {
                                let who = self.session.comments().name(by).unwrap_or("someone");
                                let via = m.applied_via.as_deref().map(|v| format!(" via {v}")).unwrap_or_default();
                                (format!("Applied by {who}{via} · {}: {}", ago(at.unix_ms(), now), p.says), Vec::new())
                            }
                            (None, Ok(_)) => (
                                format!("Proposes: {}", p.says),
                                vec![
                                    (AskButton::Audition(m.id), if auditioning { "Stop" } else { "Audition" }, false),
                                    (AskButton::Apply(m.id), "Apply", true),
                                ],
                            ),
                            (None, Err(e)) => (format!("Proposed {}: it cannot be applied, {e}", p.says), Vec::new()),
                        };
                        let galley = painter.layout(line, FontId::proportional(NAME_FONT), t.dim, width);
                        let mut b = block(String::new(), String::new(), t.dim, galley, None);
                        b.buttons = buttons;
                        blocks.push(b);
                    }
                }
                if let Some((by, at)) = c.resolved {
                    let who = self.session.comments().name(by).unwrap_or("someone");
                    let line = format!("Resolved by {who} · {}", ago(at.unix_ms(), now));
                    let galley = painter.layout(line, FontId::proportional(NAME_FONT), t.dim, width);
                    blocks.push(block(String::new(), String::new(), t.dim, galley, None));
                }
                // What the assistant is doing here, on this computer: asking first, at
                // work, or what went wrong.
                let name = moody_model::ASSISTANT_NAME.to_string();
                let words = |text: String, colour| painter.layout(text, FontId::proportional(TEXT_FONT), colour, width);
                match self.assistant.asks.get(&c.id) {
                    Some(Ask::Question { connection }) => {
                        let host = self.assistant.connections.get(connection).map_or_else(String::new, |c| c.host());
                        let text = format!(
                            "This sends the conversation and a description of {}, as text and no audio, to {host}.",
                            self.target_words(&c.on).0
                        );
                        let mut b = block(name, "assistant · asks first".into(), t.text, words(text, t.dim), None);
                        b.buttons = vec![(AskButton::Send, "Send", true), (AskButton::NotNow, "Not now", false)];
                        blocks.push(b);
                    }
                    Some(Ask::Working { looking, .. }) => {
                        let mut b = block(name, "assistant".into(), t.text, words(looking.clone(), t.dim), None);
                        b.buttons = vec![(AskButton::Stop, "Stop", false)];
                        blocks.push(b);
                    }
                    Some(Ask::Failed(why)) => {
                        blocks.push(block(String::new(), String::new(), t.dim, words(why.clone(), t.dim), None))
                    }
                    Some(Ask::Outside(names)) => {
                        let text = format!("It answers when {names} reads the comments.");
                        blocks.push(block(name, format!("assistant · through {names}"), t.text, words(text, t.dim), None));
                    }
                    None => {}
                }
            }
        }
        let name_h = NAME_FONT + 4.0;
        let buttons_h = BUTTON_H + 6.0;
        let block_h = |b: &Block| {
            let words = if b.who.is_empty() { b.galley.size().y } else { name_h + b.galley.size().y };
            words + if b.buttons.is_empty() { 0.0 } else { buttons_h }
        };
        let total = blocks.iter().map(block_h).sum::<f32>() + GAP * blocks.len().saturating_sub(1) as f32;
        let hidden = (total - layout.messages.height()).max(0.0);
        self.comments.back = self.comments.back.clamp(0.0, hidden);
        let mut y = layout.messages.top() - hidden + self.comments.back;
        let mut rects = Vec::new();
        let mut buttons = Vec::new();
        for block in &blocks {
            let Block { who, when, colour, galley, id, .. } = block;
            let mut at = y;
            if let Some(id) = id {
                let rect = Rect::from_min_size(pos2(left, y), vec2(width, block_h(block)));
                rects.push((*id, rect.intersect(layout.messages)));
                // The message being changed has the accent at its left.
                if self.comments.editing == Some(*id) {
                    let bar = Rect::from_min_size(pos2(left - 6.0, y), vec2(2.0, block_h(block)));
                    let margin = painter.with_clip_rect(layout.messages.expand2(vec2(PAD, 0.0)));
                    margin.rect_filled(bar, 1.0, t.accent);
                }
            }
            if !who.is_empty() {
                let name = clip.text(pos2(left, at), Align2::LEFT_TOP, who, FontId::proportional(NAME_FONT), *colour);
                clip.text(pos2(name.right() + 6.0, at), Align2::LEFT_TOP, when, FontId::proportional(NAME_FONT), t.dim);
                at += name_h;
            }
            clip.galley(pos2(left, at), galley.clone(), t.text);
            let mut x = left;
            for (button, word, lit) in &block.buttons {
                let font = FontId::proportional(kit::button::TEXT_BUTTON_FONT);
                let w = (painter.layout_no_wrap(word.to_string(), font, t.text).size().x + 20.0).max(RESOLVE_W);
                let rect = Rect::from_min_size(pos2(x, at + galley.size().y + 6.0), vec2(w, BUTTON_H));
                kit::button::text(&clip, t, rect, word, State::hovered(rect, hover), *lit);
                if layout.messages.intersects(rect) {
                    buttons.push((*button, rect.intersect(layout.messages)));
                }
                x = rect.right() + 6.0;
            }
            y += block_h(block) + GAP;
        }
        self.comments.message_rects = rects;
        self.comments.ask_buttons = buttons;
        if self.comments.measured.is_none_or(|m| (m - total).abs() > 0.5) {
            self.comments.measured = Some(total);
            ctx.request_repaint();
        }

        // The field, which has the keys while the conversation is open.
        let field = layout.field;
        let at = pos2(field.left() + 8.0, field.center().y);
        let placeholder = match conversation {
            _ if self.comments.editing.is_some() => "The message's words, then Enter",
            None => "Comment, then Enter · @ names someone",
            Some(c) if !c.is_open() => "Reply, and it is open again",
            Some(_) => "Reply, then Enter · @ names someone",
        };
        let font = FontId::proportional(TEXT_FONT);
        kit::value::filter(&painter, t, field, 5.0, (&self.comments.field, true), placeholder, (at, font.clone()));
        if self.comments.field.is_empty() {
            painter.text(at + vec2(2.0, 0.0), Align2::LEFT_CENTER, placeholder, font, t.faint);
        }

        // The `@` list: each name in the accent, and what naming them does.
        if let Some(names) = layout.names {
            kit::menu::frame(&painter, t, names);
            let choices = self.name_choices();
            let hovered = layout.name_rows.iter().position(|(_, r)| hover.is_some_and(|p| r.contains(p)));
            let chosen = hovered.unwrap_or(self.comments.name_chosen.min(choices.len().saturating_sub(1)));
            for (n, ((id, row), (_, name))) in layout.name_rows.iter().zip(&choices).enumerate() {
                if n == chosen {
                    kit::menu::lit(&painter, t, *row);
                }
                let y = row.center().y;
                let hint = match *id == moody_model::ASSISTANT {
                    true if self.assistant.connections.used().is_some() => "the assistant: it answers here",
                    true => "no connection: Settings › Assistant",
                    false => "sees it as new",
                };
                let hint = painter.text(
                    pos2(row.right() - kit::menu::TEXT_PAD, y),
                    Align2::RIGHT_CENTER,
                    hint,
                    FontId::proportional(kit::menu::KEY_FONT),
                    t.dim,
                );
                let room = hint.left() - 8.0 - (row.left() + kit::menu::TEXT_PAD);
                let galley = crate::scroll::fitted(&painter, format!("@{name}"), FontId::proportional(TEXT_FONT), t.accent, room);
                painter.galley(pos2(row.left() + kit::menu::TEXT_PAD, y - galley.size().y * 0.5), galley, t.accent);
            }
        }
    }
}

/// "Mila", "Mila and Joris", "Mila, Joris and Ann".
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A dashed edge round `rect`: an item a conversation is on, while it is open.
fn dashed(painter: &Painter, rect: Rect, colour: egui::Color32) {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    painter.extend(Shape::dashed_line(&corners, Stroke::new(1.5, colour), 4.0, 3.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_ago_is_said_in_a_few_characters() {
        let now = 1_795_000_000_000;
        assert_eq!(ago(now - 20_000, now), "now");
        assert_eq!(ago(now - 5 * 60_000, now), "5 min");
        assert_eq!(ago(now - 3 * 3_600_000, now), "3 h");
        // 2026-11-24, in UTC.
        assert_eq!(ago(1_795_478_400_000, 1_796_256_000_000), "24 Nov");
    }
}
