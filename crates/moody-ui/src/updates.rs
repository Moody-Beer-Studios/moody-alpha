//! New versions of Moody (the design page's `#updates`, `docs/design/details/updates.md`): the
//! first start's question, the look once a day (`moody_update`, on a thread of its own), the
//! status line's icon while a new version waits and the card it opens, the hand-over to the
//! helper that installs it when Moody quits, and What's changed, the notes of the versions an
//! update brought, read from `CHANGELOG.md` as it was built in.

use crate::app::App;
use crate::gestures::Kind as Gest;
use crate::gestures::overlays as places;
use crate::kit::{State, font, form};
use crate::pointer::Part;
use crate::scroll::{self, Spans};
use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Key, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use moody_update::notes::{self, Block, Span};
use moody_update::{Found, Install, Place, Ready, Version};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Help › What's changed: the running version's notes.
pub(crate) const NEWS: &str = "updates.news";
/// Settings › Updates' Look now: a look at once, whatever the day.
pub(crate) const CHECK: &str = "updates.check";

/// Where a relative link or picture of the notes is taken from.
const SITE: &str = "https://moody-beer-studios.github.io/";
/// Every version's notes, as this copy was built.
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// The first start's card and the update's card.
const ASK_W: f32 = 352.0;
const CARD_W: f32 = 300.0;
const CARD_PAD: f32 = 14.0;
const BUTTON_H: f32 = 24.0;
/// What's changed.
const NEWS_W: f32 = 600.0;
const NEWS_MOST_H: f32 = 560.0;
const HEAD_H: f32 = 46.0;
const FOOT_H: f32 = 46.0;
const PAD: f32 = 20.0;
/// The notes' text.
const BODY: f32 = 12.5;
/// A wait between two looks while Moody runs.
const DAY: Duration = Duration::from_secs(moody_update::DAY);

/// How the window looks for, fetches and installs a new version: `moody_update` in the app,
/// stand-ins in the tests, which must not reach GitHub or replace anything.
pub struct Updates {
    /// The updater's folder: its state and the download.
    pub dir: PathBuf,
    /// Whether this copy can replace itself, and where it is.
    pub install: Install,
    pub running: Version,
    /// The version that ran before this one, when this start is the first after an update.
    pub had: Option<Version>,
    pub look: fn(&Path, &Install) -> Result<Found, String>,
    pub hand_over: fn(&Path, &Path, &Place, bool) -> Result<(), String>,
}

impl Updates {
    /// The app's: `had` is what `moody_update::on_start` found.
    pub fn standard(had: Option<Version>) -> Self {
        let exe = std::env::current_exe().unwrap_or_default();
        Updates {
            dir: moody_update::default_dir(),
            install: moody_update::install::classify(&exe),
            running: moody_update::running(),
            had,
            look: moody_update::look,
            hand_over: moody_update::install::hand_over,
        }
    }
}

/// What the window knows of new versions.
#[derive(Default)]
pub(crate) struct Update {
    pub updates: Option<Updates>,
    /// The start's work is done: the update waiting found, What's changed shown.
    began: bool,
    /// A new version: ready to install, or out and this copy can't install it.
    found: Option<Found>,
    /// A look under way, and whether the person asked for it (Look now).
    looking: Option<(Receiver<Result<Found, String>>, bool)>,
    /// When the next look is due while Moody runs.
    next: Option<Instant>,
    /// When the last look of this run ended, or the state's, in seconds since 1970.
    last: u64,
    /// The card over the status line's icon is open.
    card: bool,
    /// The window should close: Restart now handed over.
    close: bool,
    /// The helper was started, and whether it starts Moody again.
    handed: Option<bool>,
    news: Option<News>,
    /// The links opened, for the tests.
    opened: Vec<String>,
    /// Where the pointer is over a card, for its buttons' look.
    over: Option<Pos2>,
    layout: UpdateLayout,
}

/// Where the cards were drawn last frame.
#[derive(Clone, Debug, Default)]
pub struct UpdateLayout {
    /// The first start's card: its frame, Not now and Keep Moody up to date.
    pub ask: Option<(Rect, Rect, Rect)>,
    /// The status line's icon.
    pub icon: Option<Rect>,
    /// The update's card and its buttons.
    pub card: Option<Rect>,
    pub buttons: Vec<(Rect, Button)>,
}

/// A button of the update's card or of What's changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Skip,
    News,
    Restart,
    Download,
    Later,
    Close,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Button::Skip => "Skip this version",
            Button::News => "What's new",
            Button::Restart => "Restart now",
            Button::Download => "Download…",
            Button::Later => "Later",
            Button::Close => "Close",
        }
    }
}

/// A version's notes as What's changed shows them.
#[derive(Clone, Debug)]
pub(crate) struct Section {
    pub title: String,
    pub after: String,
    pub blocks: Vec<Block>,
}

impl Section {
    fn of(notes: &notes::Notes) -> Self {
        Section { title: format!("Moody {}", notes.version), after: notes.after.clone(), blocks: notes.blocks.clone() }
    }
}

/// Every version's notes, newest first, up to the running one.
pub(crate) fn all_notes(running: &Version) -> Vec<Section> {
    notes::parse(CHANGELOG).iter().filter(|n| n.version <= *running).map(Section::of).collect()
}

/// What's changed, open.
struct News {
    sections: Vec<Section>,
    /// Opened before the update is installed: what the foot offers.
    ahead: Option<Ahead>,
    scroll: f32,
    page: f32,
    layout: NewsLayout,
}

#[derive(Clone, Copy, PartialEq)]
enum Ahead {
    /// Downloaded: it installs at a restart.
    Ready,
    /// This copy can't install it: the page to download it from.
    Out,
}

/// Where What's changed was drawn last frame.
#[derive(Clone, Debug)]
pub struct NewsLayout {
    pub frame: Rect,
    pub body: Rect,
    /// The links in sight, and where they go.
    pub links: Vec<(Rect, String)>,
    pub buttons: Vec<(Rect, Button)>,
    /// What the foot says at its left.
    pub foot: String,
}

impl Default for NewsLayout {
    fn default() -> Self {
        NewsLayout { frame: Rect::NOTHING, body: Rect::NOTHING, links: Vec::new(), buttons: Vec::new(), foot: String::new() }
    }
}

/// The notes laid out for a width: what to draw where, from the top.
pub(crate) struct Sheet {
    bits: Vec<(Vec2, Bit)>,
    links: Vec<(Rect, String)>,
    pub height: f32,
}

enum Bit {
    Text(Arc<egui::Galley>),
    Rule(f32),
    Bullet,
    /// A picture: its frame's size; the caption under it is a text of its own.
    Picture(Vec2),
}

/// Where a link or a picture of the notes goes: a relative one is the website's.
fn url_of(link: &str) -> String {
    if link.contains("://") || link.starts_with("mailto:") {
        link.to_owned()
    } else {
        format!("{SITE}{}", link.trim_start_matches("./"))
    }
}

/// Lays `sections` out `width` wide.
pub(crate) fn lay_out(painter: &Painter, t: &Theme, sections: &[Section], width: f32) -> Sheet {
    let mut sheet = Sheet { bits: Vec::new(), links: Vec::new(), height: 0.0 };
    let mut y = 0.0;
    let text = |sheet: &mut Sheet, spans: &[Span], at: Vec2, wide: f32| -> f32 {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = wide;
        let mut links = Vec::new();
        for span in spans {
            let (said, font, ink, link) = match span {
                Span::Text(s) => (s.as_str(), FontId::proportional(BODY), t.text, None),
                Span::Bold(s) => (s.as_str(), font::bold(BODY), t.text, None),
                Span::Code(s) => (s.as_str(), FontId::monospace(BODY - 1.5), t.text, None),
                Span::Link { text, url } => (text.as_str(), FontId::proportional(BODY), t.accent, Some(url)),
            };
            let start = job.text.chars().count();
            let mut format = egui::TextFormat::simple(font, ink);
            if link.is_some() {
                format.underline = Stroke::new(1.0, t.accent);
            }
            if matches!(span, Span::Code(_)) {
                format.background = t.groove;
            }
            job.append(said, 0.0, format);
            if let Some(url) = link {
                links.push((start, job.text.chars().count(), url_of(url)));
            }
        }
        let galley = painter.ctx().fonts_mut(|f| f.layout_job(job));
        for (start, end, url) in links {
            // A link that wraps is a rect a row.
            let a = galley.pos_from_cursor(egui::text::CCursor::new(start));
            let b = galley.pos_from_cursor(egui::text::CCursor::new(end));
            let rects = if (a.top() - b.top()).abs() < 1.0 {
                vec![Rect::from_min_max(a.left_top(), b.right_bottom())]
            } else {
                vec![
                    Rect::from_min_max(a.left_top(), pos2(galley.rect.right(), a.bottom())),
                    Rect::from_min_max(pos2(0.0, b.top()), b.right_bottom()),
                ]
            };
            sheet.links.extend(rects.into_iter().map(|r| (r.translate(at), url.clone())));
        }
        let h = galley.size().y;
        sheet.bits.push((at, Bit::Text(galley)));
        h
    };
    let plain = |sheet: &mut Sheet, said: &str, font: FontId, ink: Color32, at: Vec2| -> f32 {
        let galley = painter.layout(said.to_owned(), font, ink, width);
        let h = galley.size().y;
        sheet.bits.push((at, Bit::Text(galley)));
        h
    };
    for (n, section) in sections.iter().enumerate() {
        if n > 0 {
            y += 22.0;
        }
        let title = painter.layout_no_wrap(section.title.clone(), font::bold(13.0), t.text);
        let title_w = title.size().x;
        sheet.bits.push((vec2(0.0, y), Bit::Text(title)));
        if !section.after.is_empty() {
            plain(&mut sheet, &section.after, FontId::proportional(11.0), t.faint, vec2(title_w + 8.0, y + 2.0));
        }
        y += 22.0;
        sheet.bits.push((vec2(0.0, y), Bit::Rule(width)));
        y += 10.0;
        for block in &section.blocks {
            match block {
                Block::Heading(h) => {
                    y += 4.0;
                    y += plain(&mut sheet, &h.to_uppercase(), FontId::proportional(10.5), t.faint, vec2(0.0, y)) + 6.0;
                }
                Block::Para(spans) => y += text(&mut sheet, spans, vec2(0.0, y), width) + 8.0,
                Block::Item(spans) => {
                    sheet.bits.push((vec2(3.0, y), Bit::Bullet));
                    y += text(&mut sheet, spans, vec2(14.0, y), width - 14.0) + 5.0;
                }
                Block::Picture { caption, path } => {
                    // Not built in yet: its frame, and a click opens it on the website.
                    let size = vec2(width, 56.0);
                    sheet.bits.push((vec2(0.0, y), Bit::Picture(size)));
                    let said = format!("Picture: {caption}");
                    let galley = painter.layout(said, FontId::proportional(11.0), t.accent, width - 24.0);
                    let at = vec2(12.0, y + (size.y - galley.size().y) * 0.5);
                    sheet.links.push((Rect::from_min_size(pos2(0.0, y), size), url_of(path)));
                    sheet.bits.push((at, Bit::Text(galley)));
                    y += size.y + 8.0;
                }
            }
        }
    }
    sheet.height = y;
    sheet
}

/// Draws `sheet` with its top left at `origin`, in `view` (clipped to what scrolls); the links
/// in sight, on screen.
pub(crate) fn paint(view: &Painter, t: &Theme, sheet: &Sheet, origin: Pos2) -> Vec<(Rect, String)> {
    let clip = view.clip_rect();
    for (at, bit) in &sheet.bits {
        let p = origin + *at;
        match bit {
            Bit::Text(galley) => {
                if p.y > clip.bottom() || p.y + galley.size().y < clip.top() {
                    continue;
                }
                view.galley(p, galley.clone(), t.text);
            }
            Bit::Rule(w) => {
                view.line_segment([p, pos2(p.x + w, p.y)], Stroke::new(1.0, t.line));
            }
            Bit::Bullet => {
                view.circle_filled(pos2(p.x + 2.0, p.y + BODY * 0.62), 1.8, t.dim);
            }
            Bit::Picture(size) => {
                let rect = Rect::from_min_size(p, *size);
                view.rect_filled(rect, form::BOX_R, t.groove);
            }
        }
    }
    sheet
        .links
        .iter()
        .map(|(r, url)| (r.translate(origin.to_vec2()).intersect(clip), url.clone()))
        .filter(|(r, _)| r.is_positive())
        .collect()
}

/// How long ago a look was, as Settings › Updates says it.
fn ago(then: u64, now: u64) -> String {
    if then == 0 {
        return "Never".into();
    }
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ if secs < 2 * 86400 => "Yesterday".into(),
        _ => format!("{} days ago", secs / 86400),
    }
}

impl Update {
    pub(crate) fn with(updates: Option<Updates>) -> Self {
        Update { updates, ..Default::default() }
    }
}

impl App {
    /// Gives the window its updates, or takes them away (the tests start without).
    pub fn set_updates(&mut self, updates: Option<Updates>) {
        self.update = Update { updates, ..Default::default() };
    }

    /// Once a frame: the start's work, the look when it is due, and what a look found.
    pub(crate) fn updates_frame(&mut self, ctx: &egui::Context) {
        let Some(updates) = &self.update.updates else { return };
        if !self.update.began {
            self.update.began = true;
            let dir = updates.dir.clone();
            let had = updates.had.clone();
            let running = updates.running.clone();
            // The window is up: the version before can go.
            moody_update::started_fine(&dir);
            let kept = moody_update::State::load(&dir);
            self.update.last = kept.last_check;
            // A download that waits from an earlier run.
            if let Some(ready) = kept.ready.filter(|r| r.version > running && r.file.exists())
                && matches!(updates.install, Install::Can(_))
            {
                self.update.found = Some(Found::Ready(ready));
            }
            if let Some(had) = had
                && self.settings.text("update_notes") != "hide"
            {
                let all = notes::parse(CHANGELOG);
                let sections: Vec<Section> = notes::since(&all, Some(&had), &running).into_iter().map(Section::of).collect();
                if !sections.is_empty() {
                    self.open_news(sections, None);
                }
            }
        }
        if let Some((rx, asked)) = &self.update.looking {
            let asked = *asked;
            match rx.try_recv() {
                Ok(result) => {
                    self.update.looking = None;
                    self.update.last = moody_update::now();
                    self.found(result, asked);
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        } else if self.settings.text("updates") == "daily" && self.update.next.is_none_or(|next| Instant::now() >= next) {
            let dir = self.update.updates.as_ref().map(|u| u.dir.clone()).unwrap_or_default();
            if moody_update::due(&dir) {
                self.look(false);
            } else {
                self.update.next = Some(Instant::now() + Duration::from_secs(60 * 60));
            }
        }
        if std::mem::take(&mut self.update.close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Asks GitHub on a thread of its own; `asked` when the person said Look now.
    fn look(&mut self, asked: bool) {
        let Some(updates) = &self.update.updates else { return };
        if self.update.looking.is_some() {
            return;
        }
        let (dir, install, look) = (updates.dir.clone(), updates.install.clone(), updates.look);
        let (tx, rx) = channel();
        let started = std::thread::Builder::new().name("moody-update".into()).spawn(move || {
            let _ = tx.send(look(&dir, &install));
        });
        self.update.next = Some(Instant::now() + DAY);
        match started {
            Ok(_) => {
                self.update.looking = Some((rx, asked));
                if asked {
                    self.message = "looking for a new version of Moody…".into();
                }
            }
            Err(e) => log::warn!("updates: no thread to look with: {e}"),
        }
    }

    /// What a look found: said once, and the icon stays while it waits.
    fn found(&mut self, result: Result<Found, String>, asked: bool) {
        let before = self.update.found.clone();
        match result {
            Ok(Found::Latest) => {
                log::info!("updates: this is the newest version");
                self.update.found = None;
                if asked {
                    let running = self.update.updates.as_ref().map(|u| u.running.to_string()).unwrap_or_default();
                    self.message = format!("Moody {running} is the newest version");
                }
            }
            Ok(found) => {
                let (version, said) = match &found {
                    Found::Ready(ready) => (ready.version.clone(), "is ready: it installs when you restart"),
                    Found::Out { version, .. } => (version.clone(), "is out"),
                    Found::Latest => unreachable!(),
                };
                log::info!("updates: Moody {version} {said}");
                if asked || before.as_ref() != Some(&found) {
                    self.message = format!("Moody {version} {said}");
                }
                self.update.found = Some(found);
            }
            Err(why) => {
                // Said only when asked: otherwise a line in the log, and the next day tries again.
                log::info!("updates: {why}");
                if asked {
                    self.message = format!("could not look for a new version: {why}");
                }
            }
        }
    }

    /// The version the icon stands for, and whether this copy can install it.
    pub(crate) fn update_waiting(&self) -> Option<(Version, bool)> {
        match &self.update.found {
            Some(Found::Ready(ready)) => Some((ready.version.clone(), true)),
            Some(Found::Out { version, .. }) => Some((version.clone(), false)),
            _ => None,
        }
    }

    /// The status line's icon was clicked: the card opens or folds.
    pub(crate) fn toggle_update_card(&mut self, icon: Rect) {
        self.update.layout.icon = Some(icon);
        self.update.card = !self.update.card;
    }

    /// The status line's icon, where it was drawn.
    pub(crate) fn update_icon_at(&mut self, icon: Option<Rect>) {
        self.update.layout.icon = icon;
        if icon.is_none() {
            self.update.card = false;
        }
    }

    /// `updates.check`: a look now.
    pub(crate) fn look_now(&mut self) {
        if self.update.updates.is_none() {
            self.message = "this Moody does not look for new versions".into();
            return;
        }
        if self.update.looking.is_some() {
            self.message = "already looking for a new version…".into();
            return;
        }
        self.look(true);
    }

    /// `updates.news`: the running version's notes.
    pub(crate) fn show_news(&mut self) {
        let running = self.update.updates.as_ref().map_or_else(moody_update::running, |u| u.running.clone());
        let all = notes::parse(CHANGELOG);
        let sections: Vec<Section> = notes::since(&all, None, &running).into_iter().map(Section::of).collect();
        self.open_news(sections, None);
    }

    fn open_news(&mut self, sections: Vec<Section>, ahead: Option<Ahead>) {
        self.session.commit_preview();
        self.press = crate::timeline::Press::None;
        self.context = None;
        self.palette = None;
        self.settings_window = None;
        self.about = None;
        self.feedback = None;
        self.update.card = false;
        self.update.news = Some(News { sections, ahead, scroll: 0.0, page: 0.0, layout: NewsLayout::default() });
    }

    /// The update's own notes, before it is installed.
    fn news_ahead(&mut self) {
        let (version, notes, ahead) = match &self.update.found {
            Some(Found::Ready(Ready { version, notes, .. })) => (version.clone(), notes.clone(), Ahead::Ready),
            Some(Found::Out { version, notes, .. }) => (version.clone(), notes.clone(), Ahead::Out),
            _ => return,
        };
        // The release's notes are its part of the changelog: its own heading, if it has one, goes.
        let body: String = notes.lines().filter(|l| !l.starts_with("## ")).collect::<Vec<_>>().join("\n");
        let section = Section { title: format!("Moody {version}"), after: String::new(), blocks: notes::blocks(&body) };
        self.open_news(vec![section], Some(ahead));
    }

    /// Skip this version: it is not offered again; the next one is.
    fn skip_update(&mut self) {
        let Some(updates) = &self.update.updates else { return };
        let Some((version, _)) = self.update_waiting() else { return };
        let mut kept = moody_update::State::load(&updates.dir);
        if let Some(ready) = kept.ready.take() {
            let _ = std::fs::remove_file(&ready.file);
        }
        kept.skip = Some(version.clone());
        let _ = kept.save(&updates.dir);
        self.update.found = None;
        self.update.card = false;
        self.message = format!("Moody {version} skipped: the next version will be offered");
    }

    /// Restart now, or Restart and install: refused while recording; otherwise the helper
    /// is started, and the window closes (saving, as any quit does).
    fn restart_to_update(&mut self) {
        if self.recording() {
            self.message = "Moody restarts when the recording has stopped".into();
            return;
        }
        if self.hand_over(true) {
            self.update.close = true;
        }
    }

    /// Starts the helper that installs the waiting update once Moody has quit.
    fn hand_over(&mut self, restart: bool) -> bool {
        let Some(updates) = &self.update.updates else { return false };
        let (Some(Found::Ready(ready)), Install::Can(place)) = (&self.update.found, &updates.install) else { return false };
        match (updates.hand_over)(&updates.dir, &ready.file, place, restart) {
            Ok(()) => {
                log::info!("updates: Moody {} is installed as Moody quits", ready.version);
                self.update.handed = Some(restart);
                true
            }
            Err(why) => {
                self.message = format!("Moody {} cannot be installed: {why}", ready.version);
                false
            }
        }
    }

    /// Moody quits: a waiting update goes in now, unless the person said only when they say.
    pub fn quitting(&mut self) {
        if self.update.handed.is_none() && self.settings.text("update_install") == "restart" {
            self.hand_over(false);
        }
    }

    pub(crate) fn open_link(&mut self, url: String) {
        if self.finder {
            let _ = open_in_browser(&url);
        }
        self.update.opened.push(url);
    }

    /// The first start's card and the update's card take their presses first: they lie over
    /// the window where they are drawn. A press beside the update's card folds it.
    pub(crate) fn updates_pointer(&mut self) {
        self.update.over = None;
        if let Some((frame, not_now, keep)) = self.update.layout.ask.filter(|_| self.asks_about_updates()) {
            let pointer = self.pointer_in(Part::Updates, frame);
            self.update.over = pointer.over;
            if let Some(p) = pointer.press() {
                if not_now.contains(p) || keep.contains(p) {
                    self.did(places::UPDATE_ASK_BUTTON, Gest::Click);
                    let daily = keep.contains(p);
                    let _ = self.set_setting("updates", &Value::from(if daily { "daily" } else { "never" }));
                    self.message = if daily {
                        "Moody looks for a new version once a day".into()
                    } else {
                        "Moody won't look for new versions: Settings › Updates can change that".into()
                    };
                } else {
                    self.press_on(places::UPDATE_CARD_REST);
                }
            }
            return;
        }
        let Some(card) = self.update.layout.card.filter(|_| self.update.card) else { return };
        let pointer = self.pointer_in(Part::Updates, card);
        self.update.over = pointer.over;
        let Some(p) = pointer.press() else {
            // The icon's own press folds it there.
            let on_icon = self.update.layout.icon.zip(pointer.hover).is_some_and(|(r, p)| r.contains(p));
            if pointer.pressed && !on_icon {
                self.update.card = false;
            }
            return;
        };
        let button = self.update.layout.buttons.iter().find(|(r, _)| r.contains(p)).map(|(_, b)| *b);
        match button {
            Some(button) => {
                self.did(places::UPDATE_CARD_BUTTON, Gest::Click);
                self.update_button(button);
            }
            None => self.press_on(places::UPDATE_CARD_REST),
        }
    }

    fn update_button(&mut self, button: Button) {
        match button {
            Button::Skip => self.skip_update(),
            Button::News => self.news_ahead(),
            Button::Restart => self.restart_to_update(),
            Button::Download => {
                let page = match &self.update.found {
                    Some(Found::Out { page, .. }) => page.clone(),
                    Some(Found::Ready(ready)) => ready.page.clone(),
                    _ => return,
                };
                self.open_link(page);
            }
            Button::Later | Button::Close => self.update.news = None,
        }
    }

    /// Whether the first start's card is up: the person has not answered, and nothing lies
    /// over the window.
    pub(crate) fn asks_about_updates(&self) -> bool {
        self.update.updates.is_some() && self.settings.text("updates") == "ask"
    }

    /// Escape folds the update's card.
    pub(crate) fn update_keys(&mut self, events: &mut Vec<egui::Event>) {
        if !self.update.card {
            return;
        }
        let escape = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Escape, pressed: true, .. });
        if events.iter().any(escape) {
            events.retain(|e| !escape(e));
            self.update.card = false;
        }
    }

    /// Draws the first start's card and the update's card, over the status line.
    pub(crate) fn updates_ui(&mut self, ctx: &egui::Context) {
        let t = self.theme.clone();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("update-cards")));
        let over = self.update.over;
        let state = |r: Rect| if over.is_some_and(|p| r.contains(p)) { State::Hover } else { State::Rest };
        let screen = ctx.content_rect();
        self.update.layout.ask = None;
        self.update.layout.card = None;
        self.update.layout.buttons.clear();
        if self.asks_about_updates() {
            let lines = [
                "Moody can look for a new version once a day and install it when you restart. It asks GitHub \
                 which version is the newest, and sends nothing else.",
                "Each update is signed: one that doesn't match Moody's key is never installed.",
            ];
            let wide = ASK_W - 2.0 * CARD_PAD;
            let galleys: Vec<_> =
                lines.iter().map(|l| painter.layout((*l).to_owned(), FontId::proportional(12.0), t.dim, wide)).collect();
            let h = CARD_PAD + 20.0 + galleys.iter().map(|g| g.size().y + 8.0).sum::<f32>() + 18.0 + 10.0 + BUTTON_H + CARD_PAD;
            let frame = Rect::from_min_size(pos2(screen.right() - 14.0 - ASK_W, self.status.top() - 12.0 - h), vec2(ASK_W, h));
            crate::kit::menu::frame(&painter, &t, frame);
            let left = frame.left() + CARD_PAD;
            let mut y = frame.top() + CARD_PAD;
            painter.text(pos2(left, y), Align2::LEFT_TOP, "New versions of Moody", font::bold(13.0), t.text);
            y += 20.0;
            for galley in galleys {
                let h = galley.size().y;
                painter.galley(pos2(left, y), galley, t.dim);
                y += h + 8.0;
            }
            painter.text(
                pos2(left, y),
                Align2::LEFT_TOP,
                "Settings › Updates can change this later.",
                FontId::proportional(11.0),
                t.faint,
            );
            let keep_w = 150.0;
            let keep = Rect::from_min_size(
                pos2(frame.right() - CARD_PAD - keep_w, frame.bottom() - CARD_PAD - BUTTON_H),
                vec2(keep_w, BUTTON_H),
            );
            let not_now = Rect::from_min_size(pos2(keep.left() - 8.0 - 76.0, keep.top()), vec2(76.0, BUTTON_H));
            form::push(&painter, &t, not_now, "Not now", state(not_now));
            form::primary(&painter, &t, keep, "Keep Moody up to date", true);
            self.update.layout.ask = Some((frame, not_now, keep));
        } else if self.update.card
            && let (Some(icon), Some((version, can))) = (self.update.layout.icon, self.update_waiting())
        {
            let (title, said) = if can {
                (
                    format!("Moody {version} is ready"),
                    "Downloaded and checked. It installs when Moody restarts; your project opens again where you left it."
                        .to_owned(),
                )
            } else {
                let why = match &self.update.found {
                    Some(Found::Out { why, .. }) => why.clone(),
                    _ => String::new(),
                };
                (format!("Moody {version} is out"), why)
            };
            let wide = CARD_W - 2.0 * CARD_PAD;
            let galley = painter.layout(said, FontId::proportional(12.0), t.dim, wide);
            let h = CARD_PAD + 20.0 + galley.size().y + 14.0 + BUTTON_H + CARD_PAD;
            let x = (icon.right() - CARD_W).clamp(screen.left() + 8.0, screen.right() - 8.0 - CARD_W);
            let frame = Rect::from_min_size(pos2(x, icon.top() - 8.0 - h), vec2(CARD_W, h));
            crate::kit::menu::frame(&painter, &t, frame);
            let left = frame.left() + CARD_PAD;
            painter.text(pos2(left, frame.top() + CARD_PAD), Align2::LEFT_TOP, title, font::bold(13.0), t.text);
            painter.galley(pos2(left, frame.top() + CARD_PAD + 20.0), galley, t.dim);
            let y = frame.bottom() - CARD_PAD - BUTTON_H;
            let main = if can { Button::Restart } else { Button::Download };
            let main_r = Rect::from_min_size(pos2(frame.right() - CARD_PAD - 92.0, y), vec2(92.0, BUTTON_H));
            let news_r = Rect::from_min_size(pos2(main_r.left() - 8.0 - 84.0, y), vec2(84.0, BUTTON_H));
            form::primary(&painter, &t, main_r, main.label(), true);
            form::push(&painter, &t, news_r, Button::News.label(), state(news_r));
            let mut buttons = vec![(main_r, main), (news_r, Button::News)];
            if can {
                let skip = painter.layout_no_wrap(Button::Skip.label().into(), FontId::proportional(11.0), t.faint);
                let skip_r = Rect::from_min_size(pos2(left, y + (BUTTON_H - skip.size().y) * 0.5), skip.size());
                let ink = if state(skip_r) == State::Hover { t.dim } else { t.faint };
                painter.galley(skip_r.min, skip, ink);
                buttons.push((skip_r.expand(3.0), Button::Skip));
            }
            self.update.layout.card = Some(frame);
            self.update.layout.buttons = buttons;
        }
        self.news_ui(ctx);
    }

    /// While What's changed is open, the keys are its: Escape closes it, Enter does what its
    /// lit button does, the page keys scroll.
    pub(crate) fn news_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let egui::Event::Key { key, pressed: true, .. } = event else { continue };
            let Some(news) = &mut self.update.news else { return };
            match key {
                Key::Escape => self.update.news = None,
                Key::Enter => match news.ahead {
                    Some(Ahead::Ready) => self.restart_to_update(),
                    Some(Ahead::Out) => self.update_button(Button::Download),
                    None => self.update.news = None,
                },
                Key::PageDown | Key::Space => news.page = 1.0,
                Key::PageUp => news.page = -1.0,
                Key::ArrowDown => news.scroll += 40.0,
                Key::ArrowUp => news.scroll -= 40.0,
                _ => {}
            }
        }
    }

    fn news_ui(&mut self, ctx: &egui::Context) {
        let Some(mut news) = self.update.news.take() else { return };
        let pointer = self.pointer_in(Part::News, ctx.content_rect());
        let wheel = scroll::wheel(&self.turned(&pointer));
        let layout = news.layout.clone();
        if let Some(p) = pointer.press() {
            if !layout.frame.is_positive() {
                self.press_on(places::NEWS_REST);
            } else if !layout.frame.contains(p) {
                self.did(places::NEWS_BESIDE, Gest::Click);
                return;
            } else if let Some((_, button)) = layout.buttons.iter().find(|(r, _)| r.contains(p)) {
                self.did(places::NEWS_BUTTON, Gest::Click);
                match button {
                    Button::Restart => self.restart_to_update(),
                    Button::Download => self.update_button(Button::Download),
                    _ => return,
                }
            } else if let Some((_, url)) = layout.links.iter().find(|(r, _)| r.contains(p)) {
                self.did(places::NEWS_LINK, Gest::Click);
                self.open_link(url.clone());
            } else {
                self.press_on(places::NEWS_REST);
            }
        }
        if wheel.y != 0.0 {
            self.did(places::NEWS_OPEN, Gest::Wheel);
        }
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let width = NEWS_W.min(screen.width() - 32.0);
        let measure = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("news-window")));
        let sheet = lay_out(&measure, &t, &news.sections, width - 2.0 * PAD);
        let most = NEWS_MOST_H.min(screen.height() - 64.0);
        let height = (HEAD_H + 1.0 + sheet.height + 32.0 + FOOT_H).min(most);
        let frame = Rect::from_center_size(screen.center(), vec2(width, height));
        let painter = measure.clone();
        painter.rect_filled(screen, 0.0, t.scrim);
        painter.rect_filled(frame, 8.0, t.panel);
        painter.rect_stroke(frame, 8.0, Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
        let painter = painter.with_clip_rect(frame);
        let line = Stroke::new(1.0, t.line);
        let head_y = frame.top() + HEAD_H * 0.5;
        let name = painter.text(
            pos2(frame.left() + PAD, head_y),
            Align2::LEFT_CENTER,
            "What's changed",
            FontId::proportional(13.0),
            t.text,
        );
        let running = self.update.updates.as_ref().map_or_else(moody_update::running, |u| u.running.clone());
        painter.text(
            pos2(name.right() + 8.0, head_y + 0.5),
            Align2::LEFT_CENTER,
            running.to_string(),
            FontId::monospace(10.0),
            t.faint,
        );
        painter.line_segment([pos2(frame.left(), frame.top() + HEAD_H), pos2(frame.right(), frame.top() + HEAD_H)], line);
        let foot = frame.bottom() - FOOT_H;
        painter.line_segment([pos2(frame.left(), foot), pos2(frame.right(), foot)], line);

        let body = Rect::from_min_max(pos2(frame.left(), frame.top() + HEAD_H + 1.0), pos2(frame.right(), foot));
        let spans = Spans::stacked([sheet.height], 16.0, 0.0);
        let room = body.height();
        news.scroll -= wheel.y;
        news.scroll += std::mem::take(&mut news.page) * room * 0.9;
        news.scroll = news.scroll.clamp(0.0, spans.most(room));
        let view = scroll::view(&painter, body, scroll::Axis::Down);
        let links = paint(&view, &t, &sheet, pos2(body.left() + PAD, body.top() + 16.0 - news.scroll));
        let track = Rect::from_min_max(pos2(body.right() - 5.0, body.top() + 4.0), pos2(body.right() - 3.0, body.bottom() - 4.0));
        scroll::draw_bar(&painter, &t, track, room, spans.total, news.scroll);

        // The foot: where this is again, or what is ahead, and the buttons.
        let mid = foot + FOOT_H * 0.5;
        let right = frame.right() - PAD;
        let (said, buttons): (String, Vec<(Button, f32, bool)>) = match news.ahead {
            None => ("Help › What's changed shows this again".into(), vec![(Button::Close, 72.0, true)]),
            Some(Ahead::Ready) => (
                format!("Not installed yet: Moody {running} is running"),
                vec![(Button::Restart, 132.0, true), (Button::Later, 64.0, false)],
            ),
            Some(Ahead::Out) => (
                format!("Not installed: Moody {running} is running"),
                vec![(Button::Download, 96.0, true), (Button::Later, 64.0, false)],
            ),
        };
        let mut x = right;
        let mut rects = Vec::new();
        for (button, w, lit) in buttons {
            let rect = Rect::from_min_size(pos2(x - w, mid - BUTTON_H * 0.5), vec2(w, BUTTON_H));
            x = rect.left() - 8.0;
            let label = if button == Button::Restart { "Restart and install" } else { button.label() };
            if lit {
                form::primary(&painter, &t, rect, label, true);
            } else {
                let over = pointer.over.is_some_and(|p| rect.contains(p));
                form::push(&painter, &t, rect, label, if over { State::Hover } else { State::Rest });
            }
            rects.push((rect, button));
        }
        let note = crate::scroll::fitted(&painter, &said, FontId::proportional(11.0), t.faint, x - frame.left() - PAD);
        painter.galley(pos2(frame.left() + PAD, mid - note.size().y * 0.5), note, t.faint);
        news.layout = NewsLayout { frame, body, links, buttons: rects, foot: said };
        // Restart and install closed nothing: the window stays until Moody quits.
        self.update.news = Some(news);
    }

    /// The version running, as the updates have it (the tests give their own).
    pub(crate) fn running_version(&self) -> Version {
        self.update.updates.as_ref().map_or_else(moody_update::running, |u| u.running.clone())
    }

    pub(crate) fn update_news_open(&self) -> bool {
        self.update.news.is_some()
    }

    /// The cards as they were drawn last.
    pub fn update_cards(&self) -> &UpdateLayout {
        &self.update.layout
    }

    /// What's changed as it was drawn last, while it is open.
    pub fn news_layout(&self) -> Option<&NewsLayout> {
        self.update.news.as_ref().map(|n| &n.layout)
    }

    /// The helper was started, and whether it starts Moody again.
    pub fn update_handed(&self) -> Option<bool> {
        self.update.handed
    }

    /// The links the notes opened.
    pub fn links_opened(&self) -> &[String] {
        &self.update.opened
    }

    /// Whether a look is under way.
    pub fn update_looking(&self) -> bool {
        self.update.looking.is_some()
    }

    /// The lines of Settings › Updates: what this copy is, before the settings, and the last
    /// look after them.
    pub(crate) fn update_told(&self) -> (String, String, String) {
        let running = self.update.updates.as_ref().map_or_else(moody_update::running, |u| u.running.clone());
        let why = match self.update.updates.as_ref().map(|u| &u.install) {
            Some(Install::Cannot(why)) => why.clone(),
            None => "This Moody was built without updates.".into(),
            _ => String::new(),
        };
        let last = if self.update.looking.is_some() { "Looking…".into() } else { ago(self.update.last, moody_update::now()) };
        (format!("Moody {running}"), why, last)
    }
}

/// Opens `url` in the system's browser.
fn open_in_browser(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(url).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_link_is_the_websites() {
        assert_eq!(url_of("docs/keys.html"), "https://moody-beer-studios.github.io/docs/keys.html");
        assert_eq!(url_of("https://example.org/x"), "https://example.org/x");
    }

    #[test]
    fn the_last_look_is_said_as_how_long_ago() {
        assert_eq!(ago(0, 100), "Never");
        assert_eq!(ago(100, 130), "Just now");
        assert_eq!(ago(100, 100 + 7200), "2 h ago");
        assert_eq!(ago(100, 100 + 3 * 86400), "3 days ago");
    }

    #[test]
    fn the_changelog_built_in_has_the_running_versions_notes() {
        let running = Version::parse("0.1.0-alpha.1").unwrap();
        assert!(!all_notes(&running).is_empty());
    }
}
