//! The About window: Moody's version, and the open-source components it is built on with
//! the notice each one's licence asks to go with Moody, filtered by typing. It lies over the
//! window as the settings window does, in its frame. The notices are written from
//! Cargo.lock by `tools/licences.sh` into `about/notices.txt`, which `tools/check.sh`
//! holds to the lockfile; the window only reads them.

use crate::app::App;
use crate::field::TextField;
use crate::gestures::Kind as Gest;
use crate::gestures::overlays as places;
use crate::kit::form;
use crate::pointer::Part;
use crate::scroll::{self, Spans};
use crate::timeline::Press;
use eframe::egui::{self, Align2, FontId, Key, Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

const WIDTH: f32 = 920.0;
const HEIGHT: f32 = 620.0;
const HEAD_H: f32 = 46.0;
/// The column of components at the left.
const LIST_W: f32 = 320.0;
/// How many there are, or found, over the column.
const COUNT_H: f32 = 30.0;
const ROW_H: f32 = 28.0;
/// What's changed, over the components, and the filter under it.
const NEWS_H: f32 = 40.0;
const FILTER_H: f32 = 26.0;
/// The chosen component's name, what it is under and where it comes from.
const HEADING_H: f32 = 84.0;
/// The name of a licence when a component has more than one.
const PART_H: f32 = 30.0;
const FOOT_H: f32 = 26.0;
const PAD: f32 = 16.0;
/// The licence texts: written for 80 columns, in a fixed font.
const TEXT_FONT: f32 = 10.5;
/// What a page key scrolls the text by, of the room it has.
const PAGE: f32 = 0.9;

/// A crate Moody ships, as `tools/licences.sh` wrote it.
#[derive(Clone, Debug, Default)]
pub struct Component {
    pub name: String,
    pub version: String,
    /// What it is published under, as it says (`MIT OR Apache-2.0`).
    pub expression: String,
    pub repository: String,
    /// The texts it is taken under: more than one where it asks for all of them.
    pub licences: Vec<usize>,
}

/// The text of a licence as a component ships it, with its copyright lines.
#[derive(Clone, Debug)]
pub struct Licence {
    /// Its SPDX id (`MIT`) and name (`MIT License`).
    pub id: String,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Notices {
    pub components: Vec<Component>,
    pub licences: Vec<Licence>,
}

impl Notices {
    /// The ids of what `component` is taken under, joined (`MIT`, `MIT AND Unicode-3.0`).
    pub fn taken(&self, component: &Component) -> String {
        let ids: Vec<&str> = component.licences.iter().map(|n| self.licences[*n].id.as_str()).collect();
        ids.join(" AND ")
    }

    /// The components whose name, licence or what they are published under hold every
    /// word of `query`, in their order; all of them for an empty one.
    pub fn found(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let found = self.components.iter().enumerate().filter(|(_, component)| {
            let mut said = format!("{} {}", component.name, component.expression);
            for n in &component.licences {
                said.push(' ');
                said.push_str(&self.licences[*n].name);
            }
            let said = said.to_lowercase();
            words.iter().all(|word| said.contains(word.as_str()))
        });
        found.map(|(n, _)| n).collect()
    }
}

/// The notices Moody holds, read once.
pub fn notices() -> &'static Notices {
    static NOTICES: LazyLock<Notices> = LazyLock::new(|| parse(include_str!("../about/notices.txt")));
    &NOTICES
}

/// Reads the notices' lines: `@crate name version expression`, then per licence text
/// `@licence id name`, an `@by name version repository` per component taken under it, and
/// the text between `@text` and `@end`.
pub fn parse(file: &str) -> Notices {
    let mut notices = Notices::default();
    let mut index = HashMap::new();
    let mut lines = file.lines().map(|line| line.trim_end_matches('\r'));
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("@crate ") {
            let mut parts = rest.splitn(3, ' ');
            let (name, version) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let expression = parts.next().unwrap_or_default().to_string();
            index.insert((name.to_string(), version.to_string()), notices.components.len());
            notices.components.push(Component {
                name: name.to_string(),
                version: version.to_string(),
                expression,
                ..Component::default()
            });
        } else if let Some(rest) = line.strip_prefix("@licence ") {
            let (id, name) = rest.split_once(' ').unwrap_or((rest, rest));
            notices.licences.push(Licence { id: id.to_string(), name: name.to_string(), text: String::new() });
        } else if let Some(rest) = line.strip_prefix("@by ") {
            let mut parts = rest.splitn(3, ' ');
            let key = (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string());
            let (Some(&n), Some(licence)) = (index.get(&key), notices.licences.len().checked_sub(1)) else { continue };
            let component = &mut notices.components[n];
            component.repository = parts.next().unwrap_or_default().trim().to_string();
            component.licences.push(licence);
        } else if line == "@text" {
            let text: Vec<&str> = lines.by_ref().take_while(|line| *line != "@end").collect();
            if let Some(licence) = notices.licences.last_mut() {
                // Blank lines around it go; the first line's indent stays (Apache's heading is centred).
                licence.text = text.join("\n").trim_end().trim_start_matches('\n').to_string();
            }
        }
    }
    notices
}

pub(crate) struct AboutWindow {
    query: TextField,
    /// The component shown, as an index of all of them: it stays chosen while the filter
    /// still finds it.
    chosen: Option<usize>,
    list_scroll: f32,
    text_scroll: f32,
    /// The chosen line comes into sight in the next frame.
    reveal: bool,
    /// The text scrolls by a page, up or down, in the next frame.
    page: f32,
    /// What's changed is shown in place of a component's licence.
    news: bool,
    layout: AboutLayout,
}

/// Where the About window was drawn last frame, and what it listed.
#[derive(Clone, Debug)]
pub struct AboutLayout {
    pub frame: Rect,
    /// The column of components, as it scrolls, and the licence's text.
    pub list: Rect,
    pub text: Rect,
    /// The lines in sight: where, and which component.
    pub rows: Vec<(Rect, usize)>,
    /// What the filter finds, in its order.
    pub found: Vec<usize>,
    pub chosen: Option<usize>,
    /// How far the text is scrolled, and how far it can be.
    pub text_scroll: (f32, f32),
    /// What's changed's line over the components, and the filter under it.
    pub news: Rect,
    pub filter: Rect,
    /// Whether What's changed is shown, and its links in sight.
    pub news_shown: bool,
    pub links: Vec<(Rect, String)>,
}

impl AboutWindow {
    /// What the filter finds now; the chosen one stays if it is among them, or the first
    /// found is chosen.
    fn refilter(&mut self) -> Vec<usize> {
        let found = notices().found(self.query.text());
        if self.chosen.is_none_or(|chosen| !found.contains(&chosen)) {
            self.choose(found.first().copied());
            self.list_scroll = 0.0;
        }
        found
    }

    fn choose(&mut self, chosen: Option<usize>) {
        self.news = false;
        if self.chosen != chosen {
            (self.chosen, self.text_scroll, self.reveal) = (chosen, 0.0, true);
        }
    }

    /// Moves the choice `by` lines through what is found.
    fn step(&mut self, by: isize) {
        let found = self.refilter();
        let at = self.chosen.and_then(|chosen| found.iter().position(|n| *n == chosen)).unwrap_or(0);
        // What's changed is the line over the first.
        if self.news || (by < 0 && at == 0) {
            self.news = by < 0;
            if by > 0 {
                self.reveal = true;
            } else {
                self.text_scroll = 0.0;
            }
            return;
        }
        let to = at.saturating_add_signed(by).min(found.len().saturating_sub(1));
        self.choose(found.get(to).copied());
        self.reveal = true;
    }
}

/// Shows the log of this run in the Finder, the runs before it beside it (`moody_log`).
pub(crate) const SHOW_LOGS: &str = "logs.show";

impl App {
    pub(crate) fn show_logs(&mut self) {
        match moody_log::file() {
            Some(file) => self.reveal(file.to_owned()),
            None => self.message = "no log is kept in this run".into(),
        }
    }

    pub(crate) fn open_about(&mut self) {
        if self.about.is_some() {
            return;
        }
        self.session.commit_preview();
        self.press = Press::None;
        self.input_menu = None;
        self.close_fx_list();
        self.close_io_list();
        self.close_colour_picker();
        self.context = None;
        self.palette = None;
        self.settings_window = None;
        self.feedback = None;
        let mut window = AboutWindow {
            query: TextField::default(),
            chosen: None,
            list_scroll: 0.0,
            text_scroll: 0.0,
            reveal: false,
            page: 0.0,
            news: false,
            layout: AboutLayout {
                frame: Rect::NOTHING,
                list: Rect::NOTHING,
                text: Rect::NOTHING,
                rows: Vec::new(),
                found: Vec::new(),
                chosen: None,
                text_scroll: (0.0, 0.0),
                news: Rect::NOTHING,
                filter: Rect::NOTHING,
                news_shown: false,
                links: Vec::new(),
            },
        };
        window.refilter();
        self.about = Some(window);
    }

    /// While the About window is open, all typing goes to its filter.
    pub(crate) fn about_input(&mut self, events: &[egui::Event]) {
        let Some(mut window) = self.about.take() else { return };
        for event in events {
            let open = match event {
                egui::Event::Text(text) | egui::Event::Paste(text) => {
                    window.query.insert(&text.replace(['\n', '\r'], " "));
                    window.news = false;
                    window.refilter();
                    true
                }
                egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                    about_key(&mut window, physical_key.unwrap_or(*key), *modifiers)
                }
                _ => true,
            };
            if !open {
                return;
            }
        }
        self.about = Some(window);
    }

    /// Draws the About window over the window and takes the clicks on it. A click anywhere
    /// else closes it.
    pub(crate) fn about_ui(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.about.take() else { return };
        let pointer = self.pointer_in(Part::About, ctx.content_rect());
        let wheel = scroll::wheel(&self.turned(&pointer));
        let layout = &window.layout;
        if let Some(p) = pointer.press() {
            if !layout.frame.is_positive() {
                // Not drawn yet: there is nothing to press.
                self.press_on(places::ABOUT_REST);
            } else if !layout.frame.contains(p) {
                self.did(places::ABOUT_BESIDE, Gest::Click);
                return;
            } else if let Some(n) = on_row(layout, p) {
                self.did(places::ABOUT_ROW, Gest::Click);
                window.choose(Some(n));
            } else if layout.news.contains(p) {
                self.did(places::ABOUT_NEWS, Gest::Click);
                (window.news, window.text_scroll) = (true, 0.0);
            } else if let Some((_, url)) = layout.links.iter().find(|(r, _)| layout.news_shown && r.contains(p)) {
                self.did(places::ABOUT_LINK, Gest::Click);
                let url = url.clone();
                self.open_link(url);
            } else {
                self.press_on(places::ABOUT_REST);
            }
        }
        // The wheel scrolls what it is over: the column or the text.
        let over_list = pointer.over.is_some_and(|p| p.x < window.layout.list.right());
        if wheel.y != 0.0 {
            self.did(places::ABOUT_OPEN, Gest::Wheel);
        }
        let found = window.refilter();
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let frame =
            Rect::from_center_size(screen.center(), vec2(WIDTH.min(screen.width() - 32.0), HEIGHT.min(screen.height() - 64.0)));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("about-window")));
        painter.rect_filled(screen, 0.0, t.scrim);
        painter.rect_filled(frame, 8.0, t.panel);
        painter.rect_stroke(frame, 8.0, Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
        let painter = painter.with_clip_rect(frame);
        let (body, small, mono) = (FontId::proportional(13.0), FontId::proportional(11.0), FontId::monospace(10.0));
        let side = frame.left() + LIST_W;

        // The head: the window's name and Moody's version over the column, then the filter.
        let head_y = frame.top() + HEAD_H * 0.5;
        let name = painter.text(pos2(frame.left() + 18.0, head_y), Align2::LEFT_CENTER, "About Moody", body.clone(), t.text);
        let version = env!("CARGO_PKG_VERSION");
        painter.text(pos2(name.right() + 8.0, head_y + 0.5), Align2::LEFT_CENTER, version, mono.clone(), t.faint);
        let line = Stroke::new(1.0, t.line);
        painter.line_segment([pos2(frame.left(), frame.top() + HEAD_H), pos2(frame.right(), frame.top() + HEAD_H)], line);
        let foot = frame.bottom() - FOOT_H;
        painter.line_segment([pos2(frame.left(), foot), pos2(frame.right(), foot)], line);
        painter.text(
            pos2(frame.left() + 18.0, foot + FOOT_H * 0.5),
            Align2::LEFT_CENTER,
            "Moody is built on these open-source components. Their licences ask that these notices go with it.",
            small.clone(),
            t.faint,
        );
        painter.line_segment([pos2(side, frame.top() + HEAD_H), pos2(side, foot)], line);

        // The column: What's changed, the filter, how many are found, then a line for each.
        let news = Rect::from_min_size(pos2(frame.left(), frame.top() + HEAD_H + 6.0), vec2(LIST_W, NEWS_H));
        if window.news {
            painter.rect_filled(news.shrink2(vec2(6.0, 1.0)), 5.0, t.line);
        }
        let words =
            painter.text(pos2(news.left() + 18.0, news.center().y), Align2::LEFT_CENTER, "What's changed", body.clone(), t.text);
        painter.text(
            pos2(words.right() + 8.0, news.center().y + 0.5),
            Align2::LEFT_CENTER,
            "every version's notes",
            small.clone(),
            t.faint,
        );
        let filter = Rect::from_min_size(pos2(frame.left() + 12.0, news.bottom() + 6.0), vec2(LIST_W - 24.0, FILTER_H));
        form::field_box(&painter, &t, filter, false);
        let at = pos2(filter.left() + 10.0, filter.center().y);
        if window.query.is_empty() {
            painter.text(at, Align2::LEFT_CENTER, "Filter by name or licence", body.clone(), t.faint);
            painter.line_segment([pos2(at.x - 2.0, at.y - 8.0), pos2(at.x - 2.0, at.y + 8.0)], Stroke::new(1.0, t.accent));
        } else {
            window.query.paint(&painter.with_clip_rect(filter.shrink(1.0)), at, body.clone(), t.text, t.accent, t.selection());
        }
        let all = notices();
        let count = match (found.len(), all.components.len()) {
            (found, all) if found == all => format!("{all} components"),
            (found, all) => format!("{found} of {all} components"),
        };
        let count_y = filter.bottom() + COUNT_H * 0.5;
        painter.text(pos2(frame.left() + 18.0, count_y), Align2::LEFT_CENTER, count, small.clone(), t.faint);
        let list = Rect::from_min_max(pos2(frame.left(), filter.bottom() + COUNT_H), pos2(side, foot));
        let spans = Spans::stacked(found.iter().map(|_| ROW_H), 0.0, 0.0);
        if over_list {
            window.list_scroll -= wheel.y;
        }
        window.list_scroll = window.list_scroll.clamp(0.0, spans.most(list.height()));
        if std::mem::take(&mut window.reveal)
            && let Some(at) = window.chosen.and_then(|chosen| found.iter().position(|n| *n == chosen))
        {
            let (start, end) = spans.spans[at];
            window.list_scroll = spans.reveal(list.height(), window.list_scroll, start, end);
        }
        let mut rows = Vec::new();
        let view = scroll::view(&painter, list, scroll::Axis::Down);
        for (at, place) in spans.place(list.height(), window.list_scroll).into_iter().enumerate() {
            let Some(y) = place else { continue };
            let n = found[at];
            let component = &all.components[n];
            let rect = Rect::from_min_size(pos2(list.left(), list.top() + y), vec2(list.width(), ROW_H));
            if window.chosen == Some(n) && !window.news {
                view.rect_filled(rect.shrink2(vec2(6.0, 1.0)), 5.0, t.line);
            }
            let mid = rect.center().y;
            let taken =
                view.text(pos2(rect.right() - 18.0, mid), Align2::RIGHT_CENTER, all.taken(component), small.clone(), t.dim);
            let room = taken.left() - 12.0 - (rect.left() + 18.0);
            let name = scroll::fitted(&view, &component.name, body.clone(), t.text, room);
            let name_w = name.size().x;
            view.galley(pos2(rect.left() + 18.0, mid - name.size().y * 0.5), name, t.text);
            let left = room - name_w - 6.0;
            if left > 24.0 {
                let version = scroll::fitted(&view, &component.version, mono.clone(), t.faint, left);
                let x = rect.left() + 18.0 + name_w + 6.0;
                view.galley(pos2(x, mid - version.size().y * 0.5 + 0.5), version, t.faint);
            }
            rows.push((rect.intersect(list), n));
        }
        scroll::draw_bar(
            &painter,
            &t,
            Rect::from_min_max(pos2(side - 5.0, list.top() + 4.0), pos2(side - 3.0, list.bottom() - 4.0)),
            list.height(),
            spans.total,
            window.list_scroll,
        );

        // The chosen one: its name and what it is under over the texts of its licences.
        let pane = Rect::from_min_max(pos2(side + 1.0, frame.top() + HEAD_H + 1.0), pos2(frame.right(), foot));
        let (left, right) = (pane.left() + PAD + 6.0, pane.right() - PAD - 6.0);
        let mut text_rect = Rect::NOTHING;
        let mut text_most = 0.0;
        let mut links = Vec::new();
        match window.chosen.map(|n| &all.components[n]) {
            _ if window.news => {
                // Every version's notes up to this one, as What's changed draws them.
                text_rect = pane;
                let sections = crate::updates::all_notes(&self.running_version());
                let sheet = crate::updates::lay_out(&painter, &t, &sections, right - left);
                let room = text_rect.height();
                window.text_scroll -= wheel.y;
                window.text_scroll += std::mem::take(&mut window.page) * room * PAGE;
                text_most = (sheet.height + 36.0 - room).max(0.0);
                window.text_scroll = window.text_scroll.clamp(0.0, text_most);
                let view = scroll::view(&painter, text_rect, scroll::Axis::Down);
                links = crate::updates::paint(&view, &t, &sheet, pos2(left, text_rect.top() + 18.0 - window.text_scroll));
                let track = Rect::from_min_max(
                    pos2(pane.right() - 5.0, text_rect.top() + 4.0),
                    pos2(pane.right() - 3.0, text_rect.bottom() - 4.0),
                );
                scroll::draw_bar(&painter, &t, track, room, sheet.height + 36.0, window.text_scroll);
            }
            None => {
                let said = format!("Nothing is called “{}”", window.query.text().trim());
                painter.text(pane.center(), Align2::CENTER_CENTER, said, body.clone(), t.faint);
            }
            Some(component) => {
                let top = pane.top();
                let name = painter.text(
                    pos2(left, top + 26.0),
                    Align2::LEFT_CENTER,
                    &component.name,
                    FontId::proportional(17.0),
                    t.text,
                );
                painter.text(
                    pos2(name.right() + 8.0, top + 27.0),
                    Align2::LEFT_CENTER,
                    &component.version,
                    mono.clone(),
                    t.faint,
                );
                let taken = all.taken(component);
                let under = if component.expression == taken {
                    format!("Under {taken}")
                } else {
                    format!("Published under {}, taken under {taken}", component.expression)
                };
                painter.text(pos2(left, top + 48.0), Align2::LEFT_CENTER, under, small.clone(), t.dim);
                let from = scroll::fitted(&painter, &component.repository, small.clone(), t.faint, right - left);
                painter.galley(pos2(left, top + 66.0 - from.size().y * 0.5), from, t.faint);
                let rule = top + HEADING_H;
                painter.line_segment([pos2(pane.left(), rule), pos2(pane.right(), rule)], line);

                // The texts, one after the other, scrolled together by points.
                text_rect = Rect::from_min_max(pos2(pane.left(), rule + 1.0), pane.max);
                let font = FontId::monospace(TEXT_FONT);
                let many = component.licences.len() > 1;
                let mut blocks: Vec<(Option<&str>, Arc<egui::Galley>)> = Vec::new();
                for n in &component.licences {
                    let licence = &all.licences[*n];
                    let galley = painter.layout(licence.text.clone(), font.clone(), t.dim, right - left);
                    blocks.push((many.then_some(licence.name.as_str()), galley));
                }
                let heights = blocks.iter().map(|(name, galley)| galley.size().y + if name.is_some() { PART_H } else { 0.0 });
                let spans = Spans::stacked(heights, 14.0, 18.0);
                let room = text_rect.height();
                if !over_list {
                    window.text_scroll -= wheel.y;
                }
                window.text_scroll += std::mem::take(&mut window.page) * room * PAGE;
                window.text_scroll = window.text_scroll.clamp(0.0, spans.most(room));
                text_most = spans.most(room);
                let view = scroll::view(&painter, text_rect, scroll::Axis::Down);
                for ((name, galley), place) in blocks.into_iter().zip(spans.place(room, window.text_scroll)) {
                    let Some(y) = place else { continue };
                    let mut y = text_rect.top() + y;
                    if let Some(name) = name {
                        view.text(pos2(left, y + PART_H * 0.5), Align2::LEFT_CENTER, name, small.clone(), t.faint);
                        y += PART_H;
                    }
                    view.galley(pos2(left, y), galley, t.dim);
                }
                let track = Rect::from_min_max(
                    pos2(pane.right() - 5.0, text_rect.top() + 4.0),
                    pos2(pane.right() - 3.0, text_rect.bottom() - 4.0),
                );
                scroll::draw_bar(&painter, &t, track, room, spans.total, window.text_scroll);
            }
        }

        window.layout = AboutLayout {
            frame,
            list,
            text: text_rect,
            rows,
            found,
            chosen: window.chosen,
            text_scroll: (window.text_scroll, text_most),
            news,
            filter,
            news_shown: window.news,
            links,
        };
        self.about = Some(window);
    }

    /// The About window as it was drawn last, while it is open.
    pub fn about_layout(&self) -> Option<&AboutLayout> {
        self.about.as_ref().map(|window| &window.layout)
    }

    /// What is typed in the About window's filter.
    pub fn about_filter(&self) -> Option<&str> {
        self.about.as_ref().map(|window| window.query.text())
    }
}

/// A key pressed in the About window. Returns whether it stays open.
fn about_key(window: &mut AboutWindow, key: Key, modifiers: Modifiers) -> bool {
    let typed = window.query.text().len();
    if window.query.key(key, modifiers) {
        if window.query.text().len() != typed {
            window.refilter();
        }
        return true;
    }
    match key {
        Key::Escape => return false,
        Key::ArrowDown => window.step(1),
        Key::ArrowUp => window.step(-1),
        Key::PageDown => window.page = 1.0,
        Key::PageUp => window.page = -1.0,
        _ => {}
    }
    true
}

/// The component of the line of the column under `p`, of those in sight.
fn on_row(layout: &AboutLayout, p: Pos2) -> Option<usize> {
    layout.rows.iter().find(|(rect, _)| layout.list.contains(p) && rect.contains(p)).map(|(_, n)| *n)
}
