//! The kit's sheet: every component in every state, in a theme, each row named by its
//! function and its file. `tests/it/kit.rs` renders it to
//! `target/tmp/look/kit/<theme>.png`; look there before and after changing a component.
//! A new component gets a row here.

use super::button::{self, Chip};
use super::fader::{self, Fader};
use super::knob::{self, Knob};
use super::pencil::{self, Does};
use super::state::{Look, State};
use super::status::{self, Part};
use super::{Icon, comment, icon, level, menu, meter, pad, param, swatch, trackpad, value};
use crate::field::TextField;
use crate::meter::MeterReading;
use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, pos2, vec2};

/// The sheet's size in points.
pub const SIZE: egui::Vec2 = egui::vec2(1060.0, 3368.0);
const LEFT: f32 = 270.0;
const STEP: f32 = 62.0;

/// The states a button is shown in, left to right, and their names under them.
const STATES: [(&str, State, bool); 6] = [
    ("rest", State::Rest, false),
    ("hover", State::Hover, false),
    ("press", State::Press, false),
    ("on", State::Rest, true),
    ("on, hover", State::Hover, true),
    ("not now", State::NotNow, false),
];

struct Rows<'a> {
    painter: &'a Painter,
    t: &'a Theme,
    y: f32,
}

impl Rows<'_> {
    /// A row `h` high named `name`, from `file`; returns where its components start.
    fn row(&mut self, name: &str, file: &str, h: f32) -> Pos2 {
        let (p, t) = (self.painter, self.t);
        p.line_segment([pos2(16.0, self.y - 8.0), pos2(SIZE.x - 16.0, self.y - 8.0)], egui::Stroke::new(1.0, t.line));
        p.text(pos2(16.0, self.y), Align2::LEFT_TOP, name, FontId::proportional(12.0), t.text);
        p.text(pos2(16.0, self.y + 16.0), Align2::LEFT_TOP, file, FontId::monospace(9.5), t.faint);
        let at = pos2(LEFT, self.y);
        self.y += h + 18.0;
        at
    }

    /// A small caption centred under `rect`.
    fn caption(&self, rect: Rect, text: &str) {
        let at = pos2(rect.center().x, rect.bottom() + 4.0);
        self.painter.text(at, Align2::CENTER_TOP, text, FontId::proportional(9.0), self.t.faint);
    }
}

fn reading(left: f32, right: f32, clip: bool, channels: usize) -> MeterReading {
    MeterReading { db: [left, right], hold: [left + 3.0, right + 2.0], clip, input: false, channels }
}

/// Draws the sheet in `ui`, in the built-in theme `theme` ("dark" or "light").
pub fn sheet(ui: &mut egui::Ui, theme: &str) {
    let t = crate::theme::builtin(theme).unwrap_or_else(|| panic!("no theme {theme}"));
    let (rect, _) = ui.allocate_exact_size(SIZE, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t.bg);
    let mut rows = Rows { painter: &painter, t: &t, y: 20.0 };
    let p = &painter;
    let small = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));

    // Icons, by name.
    let at = rows.row("Icon", "kit/icon.rs", 5.0 * 40.0);
    for (n, icon) in icon::ALL.iter().enumerate() {
        let (col, line) = ((n % 15) as f32, (n / 15) as f32);
        let c = pos2(at.x + 12.0 + col * 50.0, at.y + 10.0 + line * 40.0);
        icon.draw(p, c, 16.0, t.text);
        let name = format!("{icon:?}");
        p.text(c + vec2(0.0, 12.0), Align2::CENTER_TOP, name, FontId::proportional(8.0), t.faint);
    }

    // A track header's own drawings, then the rack by how many fx run and the io by what
    // the track gets and sends.
    let at = rows.row("icon::HeadIcon, fx_rack, io", "kit/icon.rs", 2.0 * 40.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 78.0)), 0.0, t.panel);
    for (n, icon) in icon::HEAD.iter().enumerate() {
        let c = pos2(at.x + 12.0 + n as f32 * 50.0, at.y + 10.0);
        icon.draw(p, c, t.text);
        p.text(c + vec2(0.0, 12.0), Align2::CENTER_TOP, format!("{icon:?}"), FontId::proportional(8.0), t.faint);
    }
    let racks = [
        (0, t.dim, "none runs"),
        (1, t.dim, "1"),
        (2, t.dim, "2"),
        (3, t.dim, "3 or more"),
        (0, t.faint.gamma_multiply(0.45), "frozen"),
    ];
    for (n, (lit, ink, caption)) in racks.into_iter().enumerate() {
        let c = pos2(at.x + 12.0 + n as f32 * 50.0, at.y + 50.0);
        icon::fx_rack(p, c, ink, lit);
        p.text(c + vec2(0.0, 12.0), Align2::CENTER_TOP, caption, FontId::proportional(8.0), t.faint);
    }
    let ios = [
        (t.faint, t.faint, "rest"),
        (t.dim, t.accent, "sends"),
        (t.meter, t.dim, "gets"),
        (t.armed, t.dim, "armed"),
        (t.meter, t.accent, "both"),
    ];
    for (n, (input, output, caption)) in ios.into_iter().enumerate() {
        let c = pos2(at.x + 300.0 + n as f32 * 50.0, at.y + 50.0);
        icon::io(p, c, input, output);
        p.text(c + vec2(0.0, 12.0), Align2::CENTER_TOP, caption, FontId::proportional(8.0), t.faint);
    }

    // A header's buttons on lines 2 and 3: an icon in each state, the input of an armed
    // track, the automation's mode word, and what a full line ends in.
    let at = rows.row("button::head_icon, _input, _word, _more", "kit/button.rs · Theme::head_button", 36.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 28.0)), 0.0, t.panel);
    let heads = [
        ("rest", State::Rest, false, false),
        ("row lit", State::Rest, false, true),
        ("hover", State::Hover, false, false),
        ("press", State::Press, false, false),
        ("on", State::Rest, true, false),
        ("not now", State::NotNow, false, false),
    ];
    for (n, (name, state, on, lit)) in heads.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y, button::HEAD_W, button::HEAD_H);
        button::head_icon(p, r, icon::HeadIcon::Lanes, t.head_button(state, on, lit));
        rows.caption(r, name);
    }
    for (n, (state, caption)) in [(State::Rest, "input"), (State::Hover, "input, hover")].into_iter().enumerate() {
        let r = small(at.x + (6.0 + n as f32) * STEP, at.y, button::head_input_width("7–8"), button::HEAD_H);
        button::head_input(p, &t, r, "7–8", state);
        rows.caption(r, caption);
    }
    for (n, (word, struck)) in [("read", false), ("touch", false), ("off", true)].into_iter().enumerate() {
        let r = small(at.x + (8.0 + n as f32 * 0.7) * STEP, at.y, button::head_word_width(word), button::HEAD_H);
        button::head_word(p, r, word, t.head_button(State::Rest, false, true), struck);
        rows.caption(r, if struck { "off" } else { "word" });
    }
    let r = small(at.x + 10.2 * STEP, at.y, button::HEAD_W, button::HEAD_H);
    button::head_more(p, &t, r, 2, State::Rest);
    rows.caption(r, "more");

    // A group of a header's buttons on its one ground: the fx with its chain's dot, and the
    // automation with its mode; at rest, lifted whole, a button of it under the pointer,
    // and what is open in the accent.
    let at = rows.row("button::head_ground (a group)", "kit/button.rs · Theme::head_group", 36.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 28.0)), 0.0, t.panel);
    let groups =
        [("rest", false, State::Rest, false), ("lifted", true, State::Rest, false), ("its button", false, State::Hover, false)];
    for (n, (name, lifted, state, _)) in groups.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y, button::HEAD_W, button::HEAD_H);
        let dot = small(r.right() + button::CHAIN_GAP, at.y, button::CHAIN_W, button::HEAD_H);
        let group = t.head_group(lifted);
        button::head_ground(p, r.union(dot), group);
        let look =
            if state == State::Rest { Look::new(Color32::TRANSPARENT, group.ink) } else { t.head_button(state, false, true) };
        button::head_ground(p, r, look);
        icon::fx_rack(p, r.center(), look.ink, 2);
        button::chain_dot(p, &t, dot, button::Chain::On, if lifted { State::Hover } else { State::Rest });
        rows.caption(r.union(dot), name);
    }
    for (n, (name, lifted, shown)) in
        [("rest", false, false), ("lifted", true, false), ("open", false, true)].into_iter().enumerate()
    {
        let r = small(at.x + (3.4 + n as f32) * STEP, at.y, button::HEAD_W, button::HEAD_H);
        let word = small(r.right(), at.y, button::head_word_width("read"), button::HEAD_H);
        let group = t.head_group(lifted);
        button::head_ground(p, r.union(word), group);
        button::head_word(p, word, "read", Look::new(Color32::TRANSPARENT, group.ink), false);
        let ink = if shown { t.accent } else { group.ink };
        button::head_icon(p, r, icon::HeadIcon::Auto, Look::new(Color32::TRANSPARENT, ink));
        rows.caption(r.union(word), name);
    }

    // The chain's switch beside a header's fx button and at the top of its list, and the
    // polarity's button of the io list.
    let at = rows.row("button::chain_dot, chain_switch, phase, snowflake", "kit/button.rs", 36.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 28.0)), 0.0, t.panel);
    let chains = [
        (button::Chain::On, State::Rest, "on"),
        (button::Chain::On, State::Hover, "hover"),
        (button::Chain::Bypassed, State::Rest, "bypassed"),
        (button::Chain::Frozen, State::Rest, "frozen"),
    ];
    for (n, (chain, state, caption)) in chains.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y, button::CHAIN_W, button::HEAD_H);
        button::chain_dot(p, &t, r, chain, state);
        rows.caption(r, caption);
    }
    let mut x = at.x + 4.0 * STEP;
    for chain in [button::Chain::On, button::Chain::Bypassed, button::Chain::Frozen] {
        let r = small(x, at.y, button::chain_switch_width(chain), button::HEAD_H);
        button::chain_switch(p, &t, r, chain, State::Rest);
        rows.caption(r, if chain == button::Chain::Frozen { "frozen" } else { "switch" });
        x += r.width() + 14.0;
    }
    for (n, (on, state, caption)) in
        [(false, State::Rest, "ø"), (false, State::Hover, "hover"), (true, State::Rest, "inverted")].into_iter().enumerate()
    {
        let r = small(x + 10.0 + n as f32 * STEP, at.y, button::TITLE.x, button::TITLE.y);
        button::phase(p, &t, r, on, state);
        rows.caption(r, caption);
    }
    // The snowflake before a frozen track's name: at rest, under the pointer, filling.
    let frost = Look::new(t.frozen.gamma_multiply(0.16), t.frozen);
    let snows = [(frost, "frozen"), (Look { fill: frost.fill, ink: t.text, edge: t.dim }, "hover")];
    for (n, (look, caption)) in snows.into_iter().enumerate() {
        let r = small(x + 10.0 + (3 + n) as f32 * STEP, at.y, button::SNOW.x, button::SNOW.y);
        button::snowflake(p, r, look);
        rows.caption(r, caption);
    }
    // A level block of a list, which writes its value in itself.
    let at = rows.row("level::value_in", "kit/level.rs", 34.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 26.0)), 0.0, t.panel);
    for (n, (state, caption)) in [(State::Hover, "value, hover"), (State::Press, "held")].into_iter().enumerate() {
        let r = small(at.x + n as f32 * 116.0, at.y + 1.0, 96.0, level::H);
        let shows = level::Level { now: [-20.0; 2], hold: [-14.0; 2], rails: level::Rails::Band, clip: false, volume: -9.0 };
        level::draw(p, &t, r, &shows, state);
        level::value_in(p, &t, r, shows.volume, state == State::Press);
        rows.caption(r, caption);
    }

    // Icon buttons, in each state, then record as it records and with a range.
    let at = rows.row("button::icon", "kit/button.rs · Theme::icon_button", 36.0);
    for (n, (name, state, on)) in STATES.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y, button::ICON_BUTTON, button::ICON_BUTTON);
        button::icon(p, r, Icon::Loop, t.icon_button(state, on.then_some(t.accent)));
        rows.caption(r, name);
    }
    let r = small(at.x + 6.0 * STEP, at.y, button::ICON_BUTTON, button::ICON_BUTTON);
    button::icon(p, r, Icon::Record, Look::new(t.armed, Color32::WHITE));
    rows.caption(r, "recording");
    let r = small(at.x + 7.0 * STEP, at.y, button::ICON_BUTTON, button::ICON_BUTTON);
    button::icon(p, r, Icon::Record, Look { ink: t.armed, ..t.icon_button(State::Rest, None) });
    button::edge(p, r, button::ICON_BUTTON_R, t.armed);
    rows.caption(r, "range");

    // A group on its ground, the folded tools, and icons with labels.
    let at = rows.row("button::group, icon_label", "kit/button.rs", 36.0);
    let tools = [Icon::Select, Icon::Range, Icon::Split, Icon::Glue];
    let rects: Vec<Rect> = (0..4).map(|n| small(at.x + n as f32 * 26.0, at.y, 24.0, 24.0)).collect();
    button::group(p, &t, rects[0], rects[3]);
    for (n, (r, icon)) in rects.iter().zip(tools).enumerate() {
        let state = if n == 2 { State::Hover } else { State::Rest };
        button::icon(p, *r, icon, t.icon_button(state, (n == 0).then_some(t.accent)));
    }
    rows.caption(rects[0].union(rects[3]), "group, one lit");
    let r = small(at.x + 130.0, at.y, 36.0, 24.0);
    button::group(p, &t, r, r);
    let look = t.icon_button(State::Rest, Some(t.accent));
    p.rect_filled(r, button::ICON_BUTTON_R, look.fill);
    Icon::Select.draw(p, button::with_menu_mark(r), 16.0, look.ink);
    button::menu_mark(p, r, look.ink);
    rows.caption(r, "folded");
    let font = FontId::monospace(11.0);
    let w = button::icon_label_width(p.layout_no_wrap("1/16".into(), font.clone(), t.text).size().x);
    let r = small(at.x + 200.0, at.y, w, 24.0);
    button::icon_label(p, r, Icon::Snap, "1/16", font.clone(), t.icon_button(State::Rest, Some(t.accent)));
    rows.caption(r, "snap");
    let chip = FontId::proportional(10.5);
    let w = button::icon_label_width(p.layout_no_wrap("Verse · 2 of 5".into(), chip.clone(), t.text).size().x);
    let r = small(at.x + 290.0, at.y, w, 24.0);
    button::icon_label(p, r, Icon::Arrangement, "Verse · 2 of 5", chip.clone(), t.icon_button(State::Hover, None));
    rows.caption(r, "arrangement, hover");
    let r = small(at.x + 430.0, at.y, 24.0, 24.0);
    button::icon_label(p, r, Icon::Arrangement, "", chip, t.icon_button(State::Rest, Some(t.accent)));
    rows.caption(r, "given way");

    // The faces: egui's Light, the bold, the italic, at the sizes a header uses.
    let at = rows.row("font::bold, italic", "kit/font.rs", 48.0);
    for (n, size) in [9.0, 10.0, 11.0, 12.5].into_iter().enumerate() {
        let x = at.x + n as f32 * 190.0;
        let faces = [FontId::proportional(size), super::font::bold(size), super::font::italic(size)];
        for (line, (font, text)) in faces.into_iter().zip(["Light: Guitar 2", "Bold: M S R ø F", "Italic: Drum bus"]).enumerate()
        {
            p.text(pos2(x, at.y + line as f32 * 16.0), Align2::LEFT_TOP, text, font, t.text);
        }
    }

    // Letter buttons: a header's size, then a strip's.
    for (name, h, w) in [("button::letter (header 19 × 18)", 18.0, 19.0), ("button::letter (strip, 15 high)", 15.0, 15.0)] {
        let at = rows.row(name, "kit/button.rs · Theme::letter_button", 30.0);
        for (n, (caption, state, on)) in STATES.into_iter().enumerate() {
            let r = small(at.x + n as f32 * STEP, at.y + 4.0, w, h);
            button::letter(p, r, "M", t.letter_button(state, on.then_some(t.mute_fill)));
            rows.caption(r, caption);
        }
        let more = [("S", t.solo_fill, "solo"), ("R", t.arm_fill, "armed"), ("ø", t.accent, "phase"), ("F", t.frozen, "frozen")];
        for (n, (letter, colour, caption)) in more.into_iter().enumerate() {
            let r = small(at.x + (6.0 + n as f32 * 0.75) * STEP, at.y + 4.0, w, h);
            button::letter(p, r, letter, t.letter_button(State::Rest, Some(colour)));
            rows.caption(r, caption);
        }
        let r = small(at.x + 9.0 * STEP, at.y + 4.0, w, h);
        button::letter_filling(p, &t, r, "F", 0.4, t.frozen, t.quiet_on(false));
        rows.caption(r, "freezing");
        let r = small(at.x + 9.75 * STEP, at.y + 4.0, w, h);
        button::letter(p, r, "F", Look::new(t.quiet_on(false), t.frozen));
        button::edge(p, r, button::LETTER_R, t.armed);
        rows.caption(r, "thawed");
    }

    // Words on a panel's line.
    let at = rows.row("button::text", "kit/button.rs · Theme::text_button", 30.0);
    for (n, (caption, state, on)) in STATES.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y + 2.0, 48.0, 16.0);
        button::text(p, &t, r, if on { "Shown" } else { "Path" }, state, on);
        rows.caption(r, caption);
    }
    let r = small(at.x + 6.0 * STEP, at.y + 2.0, 40.0, 16.0);
    button::text(p, &t, r, "A name too long", State::Rest, false);
    rows.caption(r, "cut");
    let r = small(at.x + 7.0 * STEP, at.y + 2.0, 40.0, 16.0);
    button::text_in(p, &t, r, "Dim", State::Rest, Some(t.solo));
    rows.caption(r, "own colour");
    let r = small(at.x + 8.0 * STEP, at.y + 2.0, 40.0, 16.0);
    button::text_in(p, &t, r, "Mute", State::Rest, Some(t.muted));
    rows.caption(r, "own colour");

    // Words in a group that choose one thing, and a row of counts.
    let at = rows.row("button::grouped, count", "kit/button.rs · Theme::count_button", 30.0);
    let words = [(State::Rest, true, "on"), (State::Rest, false, "rest"), (State::Hover, false, "hover")];
    let rects: Vec<Rect> = (0..3).map(|n| small(at.x + n as f32 * 54.0, at.y + 2.0, 50.0, 16.0)).collect();
    button::group(p, &t, rects[0], rects[2]);
    for (r, (state, on, caption)) in rects.iter().zip(words) {
        button::grouped(p, &t, *r, if on { "Shown" } else { "Path" }, state, on);
        rows.caption(*r, caption);
    }
    for n in 0..4 {
        let r = small(at.x + 4.0 * STEP + n as f32 * 20.0, at.y + 2.0, 17.0, 15.0);
        button::count(p, &t, r, &(n + 1).to_string(), n == 1);
    }
    rows.caption(small(at.x + 4.0 * STEP, at.y + 2.0, 77.0, 15.0), "the click's splits");

    // The small controls of rows and panels.
    let at = rows.row("button::eye, disclosure, badge", "kit/button.rs", 30.0);
    let eyes = [(true, State::Rest, "shown"), (true, State::Hover, "hover"), (false, State::Rest, "hidden")];
    for (n, (shown, state, caption)) in eyes.into_iter().enumerate() {
        let r = small(at.x + n as f32 * STEP, at.y, 22.0, 20.0);
        button::eye(p, &t, r, 14.0, shown, state);
        rows.caption(r, caption);
    }
    for (n, open) in [false, true].into_iter().enumerate() {
        let r = small(at.x + (3 + n) as f32 * STEP, at.y, 20.0, 20.0);
        button::disclosure(p, r.center(), open, t.dim);
        rows.caption(r, if open { "open" } else { "folded" });
    }
    let r = small(at.x + 5.0 * STEP, at.y + 3.0, 18.0, 14.0);
    button::badge(p, &t, r, 3);
    rows.caption(r, "count");
    let at = rows.row("button::close, window, cancel, bypass", "kit/button.rs", 30.0);
    let r = small(at.x, at.y, 20.0, 20.0);
    button::close(p, &t, r, State::Rest);
    rows.caption(r, "close");
    let r = small(at.x + STEP, at.y, 20.0, 20.0);
    button::close(p, &t, r, State::Hover);
    rows.caption(r, "hover");
    for (n, out) in [false, true].into_iter().enumerate() {
        let r = small(at.x + (2 + n) as f32 * STEP, at.y, 20.0, 20.0);
        button::window(p, &t, r, out, State::Rest);
        rows.caption(r, if out { "back in" } else { "window" });
    }
    let r = small(at.x + 4.0 * STEP, at.y + 3.0, 14.0, 14.0);
    button::cancel(p, &t, r);
    rows.caption(r, "cancel");
    let places = [(button::Bypass::Strip, "strip"), (button::Bypass::Line, "line"), (button::Bypass::Window, "window")];
    for (n, (place, caption)) in places.into_iter().enumerate() {
        for (m, works) in [true, false].into_iter().enumerate() {
            let r = small(at.x + (5.0 + n as f32 * 1.2) * STEP + m as f32 * 18.0, at.y, 14.0, 20.0);
            button::bypass(p, &t, r.center(), place, works);
            if m == 0 {
                rows.caption(r.union(r.translate(vec2(18.0, 0.0))), caption);
            }
        }
    }

    // Chips and the channel format, on a row and on a selected row.
    let at = rows.row("button::chip, icon_chip, format", "kit/button.rs", 2.0 * 34.0);
    for (line, selected) in [(0.0, false), (34.0, true)] {
        let y = at.y + line;
        let ground = t.quiet_on(selected);
        let row = Rect::from_min_size(pos2(at.x - 6.0, y - 4.0), vec2(720.0, 24.0));
        p.rect_filled(row, 0.0, if selected { t.selected } else { t.panel });
        let chips = [
            (Chip::Filled, "fx+", t.faint, "no fx"),
            (Chip::Filled, "fx2", t.dim, "fx"),
            (Chip::Filled, "fx2", t.accent, "list open"),
            (Chip::Edged, "In 1", t.dim, "input"),
            (Chip::Edged, "In 1/2", t.text, "armed"),
            (Chip::Edged, "MIDI · all channels", t.dim, "cut"),
            (Chip::Edged, "Read", t.dim, "auto"),
            (Chip::Edged, "Touch", t.accent, "writes"),
        ];
        for (n, (kind, text, ink, caption)) in chips.into_iter().enumerate() {
            let w = if kind == Chip::Filled { 20.0 } else { 44.0 };
            let r = small(at.x + n as f32 * STEP * 0.9, y, w, 16.0);
            button::chip(p, r, kind, text, ink, ground);
            if !selected {
                rows.caption(r, caption);
            }
        }
        for (n, mono) in [true, false].into_iter().enumerate() {
            let r = small(at.x + 8.0 * STEP * 0.9 + n as f32 * 30.0, y, 16.0, 16.0);
            button::format(p, &t, r, mono);
        }
        for (n, (text, ink, caption)) in [("+", t.faint, "no sends"), ("2", t.dim, "sends")].into_iter().enumerate() {
            let r = small(at.x + 8.0 * STEP * 0.9 + 70.0 + n as f32 * 40.0, y, 24.0, 16.0);
            button::icon_chip(p, r, Icon::Path, text, ink, ground);
            if !selected {
                rows.caption(r, caption);
            }
        }
    }

    // The track chip of an fx window's bar, on the bar's ground: a track's, a long name cut,
    // and the master's, which has no dot.
    let at = rows.row("button::track_chip", "kit/button.rs", 34.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 6.0), vec2(500.0, 30.0)), 0.0, t.panel);
    let mut x = at.x;
    for (name, colour, caption) in [
        ("Guitar", Some(egui::Color32::from_rgb(0xe0, 0x8a, 0x3c)), "track"),
        ("A track with a very long name indeed", Some(egui::Color32::from_rgb(0x5a, 0x9e, 0xe0)), "cut"),
        ("Master", None, "master"),
    ] {
        let w = button::track_chip_width(p, name, colour.is_some());
        let r = small(x, at.y - 2.0, w, button::TRACK_CHIP_H);
        button::track_chip(p, &t, r, name, colour);
        rows.caption(r, caption);
        x += w + 40.0;
    }

    // The pan knob: a header's size on a header's ground, then a strip's.
    let at = rows.row("knob::pan", "kit/knob.rs", 2.0 * 34.0);
    let header = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(500.0, 26.0));
    p.rect_filled(header, 0.0, t.panel);
    let header_knobs = [
        (0.0, State::Rest, "centre"),
        (-0.3, State::Rest, "L30"),
        (1.0, State::Rest, "R100"),
        (-1.0, State::Hover, "hover"),
        (0.45, State::Press, "held"),
        (0.5, State::NotNow, "not now"),
    ];
    for (n, (pan, state, caption)) in header_knobs.into_iter().enumerate() {
        let r = small(at.x + n as f32 * 76.0, at.y, Knob::Header.width(), Knob::Header.height());
        knob::pan(p, &t, r, Knob::Header, pan, state, false);
        rows.caption(r, caption);
    }
    let strip = Rect::from_min_size(pos2(at.x - 6.0, at.y + 32.0), vec2(500.0, 30.0));
    p.rect_filled(strip, 0.0, t.strip);
    for (n, (pan, state)) in [(0.0, State::Rest), (-1.0, State::Rest), (0.45, State::Press)].into_iter().enumerate() {
        let r = small(at.x + n as f32 * 76.0, at.y + 36.0, Knob::Strip.width(), Knob::Strip.height());
        knob::pan(p, &t, r, Knob::Strip, pan, state, false);
    }

    // The level block, on a header's ground: at its two widths, mono and stereo, then its
    // thin form.
    let at = rows.row("level::draw, value", "kit/level.rs", 126.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 134.0)), 0.0, t.panel);
    let mono = |now: f32, hold: f32, clip, volume| level::Level {
        now: [now; 2],
        hold: [hold; 2],
        rails: level::Rails::One,
        clip,
        volume,
    };
    let stereo = |now: [f32; 2], hold: [f32; 2], clip, volume| level::Level { now, hold, rails: level::Rails::Two, clip, volume };
    let blocks = [
        (level::WIDE, mono(-60.0, -60.0, false, 0.0), State::Rest, "silent, 0 dB"),
        (level::WIDE, mono(-18.0, -12.0, false, -4.0), State::Rest, "playing, −4"),
        (level::WIDE, mono(-3.0, -1.0, true, -4.0), State::Hover, "hot, clipped, hover"),
        (level::WIDE, mono(-18.0, -12.0, false, 6.0), State::Press, "held"),
        (level::MID, mono(-9.0, -5.0, false, -12.0), State::Rest, "40 wide"),
        (level::MID, mono(-18.0, -12.0, false, -150.0), State::NotNow, "−∞, not now"),
        (level::WIDE, stereo([-60.0; 2], [-60.0; 2], false, 0.0), State::Rest, "stereo, silent"),
        (level::WIDE, stereo([-18.0, -26.0], [-12.0, -20.0], false, -4.0), State::Rest, "L above R"),
        (level::WIDE, stereo([-3.0, -8.0], [-1.0, -5.0], true, -4.0), State::Hover, "hot, clipped, hover"),
        (level::WIDE, stereo([-18.0, -14.0], [-12.0, -9.0], false, 6.0), State::Press, "held"),
        (level::MID, stereo([-9.0, -12.0], [-5.0, -7.0], false, -12.0), State::Rest, "40 wide"),
        (level::MID, stereo([-18.0, -20.0], [-12.0, -12.0], false, -150.0), State::NotNow, "−∞, not now"),
    ];
    for (n, (w, shows, state, caption)) in blocks.into_iter().enumerate() {
        let y = at.y + (n / 6) as f32 * 56.0;
        let r = small(at.x + (n % 6) as f32 * 84.0, y, w, level::H);
        level::draw(p, &t, r, &shows, state);
        if matches!(state, State::Hover | State::Press) {
            level::value(p, &t, pos2(r.right(), y + 24.0), shows.volume, state == State::Press);
        }
        rows.caption(Rect::from_min_size(pos2(r.left(), y + 28.0), vec2(w, 10.0)), caption);
    }
    let thins = [
        (60.0, mono(-60.0, -60.0, false, 0.0), State::Rest, "silent"),
        (60.0, mono(-14.0, -8.0, false, -4.0), State::Rest, "playing"),
        (60.0, mono(-2.0, 0.0, true, -9.0), State::Press, "held"),
        (16.0, mono(-14.0, -8.0, false, -4.0), State::Rest, "24 high"),
        (60.0, stereo([-14.0, -22.0], [-8.0, -15.0], false, -4.0), State::Rest, "L R"),
        (60.0, stereo([-2.0, -6.0], [0.0, -3.0], true, -9.0), State::Hover, "hover"),
        (16.0, stereo([-14.0, -22.0], [-8.0, -15.0], false, -4.0), State::Rest, "24"),
    ];
    for (n, (h, shows, state, caption)) in thins.into_iter().enumerate() {
        let r = small(at.x + 520.0 + n as f32 * 34.0, at.y, level::THIN, h);
        level::draw(p, &t, r, &shows, state);
        rows.caption(Rect::from_min_size(pos2(r.left(), at.y + 56.0), vec2(level::THIN, 4.0)), caption);
    }

    // Faders: as built, at rest and held; proposed, one column with its meter.
    let at = rows.row("fader::Fader", "kit/fader.rs", 170.0);
    let ground = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(640.0, 178.0));
    p.rect_filled(ground, 0.0, t.strip);
    for (n, (db, state, caption)) in [(0.0, State::Rest, "0 dB"), (-12.0, State::Press, "held")].into_iter().enumerate() {
        let fader = Fader { x: at.x + 50.0 + n as f32 * 90.0, foot: at.y + 150.0, top: at.y + 8.0 };
        fader.draw_scale(p, &t, fader::STRIP_MARKS);
        fader.draw(p, &t, db, state);
        rows.caption(Rect::from_center_size(pos2(fader.x, fader.foot + 6.0), vec2(1.0, 1.0)), &format!("draw: {caption}"));
    }
    let columns = [
        (-6.0, reading(-14.0, -10.0, false, 2), State::Rest, "stereo"),
        (0.0, reading(-3.0, -2.0, true, 2), State::Hover, "hot, clip, hover"),
        (-20.0, reading(-30.0, -30.0, false, 1), State::Press, "mono, held"),
    ];
    for (n, (db, level, state, caption)) in columns.into_iter().enumerate() {
        let x = at.x + 270.0 + n as f32 * 120.0;
        let fader = Fader { x, foot: at.y + 150.0, top: at.y + 8.0 };
        fader.draw_column_scale(p, &t, fader::STRIP_MARKS);
        let column = Rect::from_min_max(pos2(x - fader::COLUMN_W * 0.5, fader.top), pos2(x + fader::COLUMN_W * 0.5, fader.foot));
        fader.draw_column(p, &t, column, db, &level, state);
        rows.caption(column, &format!("draw_column: {caption}"));
    }

    // The column's levels, the handle out of the way at -30 dB: low, just under and just
    // over the hot line, well into it, at 0 dB with the clip mark, and at the travel's top.
    let at = rows.row("fader::draw_column, levels", "kit/fader.rs", 170.0);
    let ground = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(640.0, 178.0));
    p.rect_filled(ground, 0.0, t.strip);
    let levels = [
        (reading(-40.0, -44.0, false, 2), "low, -40"),
        (reading(-6.5, -7.0, false, 2), "just under, -6.5"),
        (reading(-5.5, -5.8, false, 2), "just over, -5.5"),
        (reading(-2.5, -3.0, false, 2), "hot, -2.5"),
        (reading(0.0, -0.5, true, 2), "0, clip"),
        (reading(12.0, 9.0, true, 2), "+12, the top"),
    ];
    for (n, (level, caption)) in levels.into_iter().enumerate() {
        let x = at.x + 40.0 + n as f32 * 104.0;
        let fader = Fader { x, foot: at.y + 150.0, top: at.y + 8.0 };
        fader.draw_column_scale(p, &t, fader::STRIP_MARKS);
        let column = Rect::from_min_max(pos2(x - fader::COLUMN_W * 0.5, fader.top), pos2(x + fader::COLUMN_W * 0.5, fader.foot));
        fader.draw_column(p, &t, column, -30.0, &level, State::Rest);
        rows.caption(column, caption);
    }

    // The level meter, as on a header.
    let at = rows.row("meter::draw", "kit/meter.rs", 46.0);
    for (n, (level, caption)) in [
        (reading(-60.0, -60.0, false, 2), "silent"),
        (reading(-18.0, -12.0, false, 2), "playing"),
        (reading(-2.0, -4.0, true, 2), "hot, clip"),
        (reading(-20.0, -20.0, false, 1), "mono"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = small(at.x + n as f32 * STEP, at.y, 7.0, 40.0);
        meter::draw(p, r, &level, &t);
        rows.caption(r, caption);
    }

    // Values.
    let at = rows.row("value::labelled, typing", "kit/value.rs", 40.0);
    for (n, state) in [State::Rest, State::Hover].into_iter().enumerate() {
        let r = small(at.x + n as f32 * 80.0, at.y, 64.0, 36.0);
        value::labelled(p, &t, r, "BPM", "120.00", state);
        rows.caption(r, if n == 0 { "rest" } else { "hover" });
    }
    let ground = Rect::from_min_size(pos2(at.x + 174.0, at.y - 4.0), vec2(320.0, 32.0));
    p.rect_filled(ground, 0.0, t.panel);
    let r = small(at.x + 180.0, at.y + 4.0, 120.0, 18.0);
    value::typing(p, &t, r, &TextField::selected("Guitar Left"), pos2(r.left() + 4.0, r.center().y), FontId::proportional(12.0));
    rows.caption(r, "selected");
    let r = small(at.x + 320.0, at.y + 4.0, 70.0, 18.0);
    value::typing(p, &t, r, &TextField::new("-3.5"), pos2(r.left() + 4.0, r.center().y), FontId::monospace(11.0));
    rows.caption(r, "caret");

    // Filters, and a form's controls.
    let at = rows.row("value::filter, form", "kit/value.rs · kit/form.rs", 36.0);
    let ground = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 34.0));
    p.rect_filled(ground, 0.0, t.panel);
    let font = FontId::proportional(12.0);
    let filters = [
        (TextField::new(""), false, State::Rest, "empty"),
        (TextField::new(""), false, State::Hover, "hover"),
        (TextField::new("gui"), true, State::Hover, "typing"),
    ];
    for (n, (field, typing, state, caption)) in filters.iter().enumerate() {
        let r = small(at.x + n as f32 * 92.0, at.y, 84.0, 22.0);
        let text = (pos2(r.left() + 8.0, r.center().y), font.clone());
        value::filter_at(p, &t, r, value::LIST_R, (field, *typing), *state, "Filter tracks", text);
        rows.caption(r, caption);
    }
    let r = small(at.x + 280.0, at.y - 1.0, 150.0, 24.0);
    super::form::field_box(p, &t, r, false);
    let parts = [("Off", false), ("On", true), ("Auto", false)];
    for (n, (text, current)) in parts.into_iter().enumerate() {
        super::form::choice(p, &t, small(r.left() + n as f32 * 50.0, r.top(), 50.0, 24.0), text, current);
    }
    rows.caption(r, "choices");
    let r = small(at.x + 440.0, at.y, 64.0, 22.0);
    super::form::push(p, &t, r, "Reveal", State::Rest);
    rows.caption(r, "push");
    let r = small(at.x + 520.0, at.y + 1.0, 56.0, 20.0);
    super::form::quiet_push(p, &t, r, "Reset", State::Rest);
    rows.caption(r, "quiet");
    let r = small(at.x + 590.0, at.y - 1.0, 110.0, 24.0);
    super::form::primary(p, &t, r, "Render 2 files", true);
    rows.caption(r, "primary");

    // A parameter's row, in a panel's ground: as a plug-in's or a built-in's, then a stepped
    // one, a choice, a switch and a value being typed.
    let at = rows.row("param::row, choice", "kit/param.rs", 2.0 * (param::HEIGHT + 18.0));
    let ground = Rect::from_min_size(pos2(at.x - 10.0, at.y - 4.0), vec2(4.0 * 196.0, 2.0 * (param::HEIGHT + 18.0)));
    p.rect_filled(ground, 0.0, t.panel);
    let cell =
        |n: usize, line: usize| small(at.x + n as f32 * 196.0, at.y + line as f32 * (param::HEIGHT + 18.0), 176.0, param::HEIGHT);
    let gain = param::Param { name: "Gain", value: Some("+3.5 dB"), at: 0.62, home: 0.5, steps: None };
    let read = param::Param { name: "Gain reduction", value: Some("-4.2 dB"), at: 0.3, home: 0.0, steps: None };
    for (n, (param, state, caption)) in [
        (gain, State::Rest, "rest"),
        (gain, State::Hover, "hover"),
        (gain, State::Press, "held"),
        (read, State::NotNow, "reported only"),
    ]
    .into_iter()
    .enumerate()
    {
        param::row(p, &t, cell(n, 0), &param, state);
        rows.caption(cell(n, 0), caption);
    }
    let mode =
        param::Param { name: "Oversampling of the low band filter", value: Some("4x"), at: 0.5, home: 0.25, steps: Some(4) };
    param::row(p, &t, cell(0, 1), &mode, State::Rest);
    rows.caption(cell(0, 1), "stepped, a long name");
    param::choice(p, &t, cell(1, 1), &param::Choice { name: "Type", text: "Bell", on: false, w: 96.0 }, State::Rest);
    rows.caption(cell(1, 1), "choice");
    param::choice(p, &t, cell(2, 1), &param::Choice { name: "On", text: "On", on: true, w: 40.0 }, State::Hover);
    rows.caption(cell(2, 1), "switch on, hover");
    let typed = param::Param { name: "Frequency", value: None, at: 0.4, home: 0.5, steps: None };
    param::row(p, &t, cell(3, 1), &typed, State::Rest);
    let field = param::value_rect(cell(3, 1)).shrink2(vec2(0.0, 1.0));
    value::typing(
        p,
        &t,
        field,
        &TextField::selected("1200 Hz"),
        pos2(field.left() + 4.0, field.center().y),
        FontId::monospace(11.0),
    );
    rows.caption(cell(3, 1), "typed");

    // The status line: a message cut to its room, a piece that comes and goes, standing
    // pieces, one under the pointer.
    let at = rows.row("status::message, piece", "kit/status.rs", 30.0);
    let said = [
        ("no audio input — waiting for it".to_string(), t.armed),
        ("Pan Guitar Left: L100, and a message long enough to be cut".to_string(), t.text),
    ];
    let line = Rect::from_min_size(pos2(at.x, at.y), vec2(SIZE.x - 16.0 - at.x, status::PIECE_H));
    let pieces: [(Vec<Part>, State, &str); 5] = [
        (vec![Part::Lit(Icon::Update)], State::Rest, "lit"),
        (vec![Part::Words { text: "1 dropout".into(), max: f32::INFINITY, ink: Some(t.armed) }], State::Rest, "comes and goes"),
        (vec![Part::Icon(Icon::Undo), Part::Name { text: "Pan Guitar Left".into(), room: status::NAME_W }], State::Rest, "undo"),
        (
            vec![Part::Icon(Icon::Mic), Part::words("MacBook Pro Mic"), Part::Bar { size: status::LEVEL, full: 0.6 }],
            State::Hover,
            "hover",
        ),
        (
            vec![Part::Bar { size: status::LOAD, full: 0.21 }, Part::Figures { text: "21%".into(), room: "100%".into() }],
            State::Rest,
            "load",
        ),
    ];
    let widths: Vec<f32> = pieces.iter().map(|(parts, ..)| status::width(p, parts)).collect();
    let mut x = line.right() - widths.iter().sum::<f32>();
    status::message(p, &t, Rect::from_x_y_ranges(line.left()..=x, line.y_range()), &said);
    for (n, ((parts, state, caption), w)) in pieces.iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, line.top()), vec2(w, status::PIECE_H));
        status::piece(p, &t, r, parts, *state, n > 0);
        rows.caption(r, caption);
        x += w;
    }

    // A menu.
    let at = rows.row("menu::frame, line, separator, heading", "kit/menu.rs", 7.0 * menu::LINE_H);
    let lines: [(Option<menu::Line>, &str); 7] = [
        (None, "heading:Item"),
        (Some(menu::Line { title: "Split at the playhead", key: Some("S"), enabled: true, tick: None }), ""),
        (Some(menu::Line { title: "Glue", key: Some("G"), enabled: true, tick: None }), "lit"),
        (Some(menu::Line { title: "Not here", key: None, enabled: false, tick: None }), ""),
        (None, "-"),
        (Some(menu::Line { title: "Tempo", key: None, enabled: true, tick: Some(true) }), ""),
        (Some(menu::Line { title: "Key", key: None, enabled: true, tick: Some(false) }), ""),
    ];
    let frame = Rect::from_min_size(at, vec2(menu::width(170.0, 20.0), 6.0 * menu::LINE_H + menu::SEPARATOR_H + 2.0 * menu::PAD));
    menu::frame(p, &t, frame);
    let mut y = frame.top() + menu::PAD;
    for (line, what) in lines {
        let h = if what == "-" { menu::SEPARATOR_H } else { menu::LINE_H };
        let row = Rect::from_min_size(pos2(frame.left(), y), vec2(frame.width(), h));
        match (line, what) {
            (Some(line), lit) => menu::line(p, &t, row, line, lit == "lit"),
            (None, "-") => menu::separator(p, &t, row),
            (None, heading) => menu::heading(p, &t, row, heading.trim_start_matches("heading:")),
        }
        y += h;
    }

    // A header's list on its raised ground: things at rest, one under the pointer.
    let at = rows.row("menu::raised, rest, raised_lit", "kit/menu.rs", 3.0 * menu::LINE_H + 2.0 * menu::PAD);
    let frame = Rect::from_min_size(at, vec2(220.0, 3.0 * menu::LINE_H + 2.0 * menu::PAD));
    menu::raised(p, &t, frame);
    for (n, title) in ["Tape", "Delay", "Add fx"].into_iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(frame.left(), frame.top() + menu::PAD + n as f32 * menu::LINE_H),
            vec2(frame.width(), menu::LINE_H),
        );
        match n {
            0 => menu::rest(p, &t, row),
            1 => menu::raised_lit(p, &t, row),
            _ => {}
        }
        p.text(pos2(row.left() + 14.0, row.center().y), Align2::LEFT_CENTER, title, FontId::proportional(12.0), t.text);
    }
    rows.caption(frame, "at rest, under the pointer, a plain line");

    // A line that opens a submenu, lit while it is open, and the submenu beside it.
    let at = rows.row("menu::more, a submenu beside its line", "kit/menu.rs", 3.0 * menu::LINE_H + 2.0 * menu::PAD);
    let size = vec2(menu::width(120.0, 10.0), 2.0 * menu::LINE_H + 2.0 * menu::PAD);
    let frame = Rect::from_min_size(at, size);
    menu::frame(p, &t, frame);
    for (n, title) in ["Gain and fades", "Transients"].into_iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(frame.left(), frame.top() + menu::PAD + n as f32 * menu::LINE_H),
            vec2(size.x, menu::LINE_H),
        );
        menu::line(p, &t, row, menu::Line { title, key: None, enabled: true, tick: None }, n == 1);
        menu::more(p, &t, row);
    }
    let sub = Rect::from_min_size(pos2(frame.right() - menu::PAD, frame.top() + menu::LINE_H), size);
    menu::frame(p, &t, sub);
    for (n, title) in ["Split at transients", "Quantize transients"].into_iter().enumerate() {
        let row =
            Rect::from_min_size(pos2(sub.left(), sub.top() + menu::PAD + n as f32 * menu::LINE_H), vec2(size.x, menu::LINE_H));
        menu::line(p, &t, row, menu::Line { title, key: None, enabled: true, tick: None }, false);
    }

    // A menu filtered by typing: the filter, and the lines it found, one from a submenu.
    let at = rows.row("menu::query, found", "kit/menu.rs", menu::QUERY_H + 4.0 * menu::LINE_H);
    let frame = Rect::from_min_size(at, vec2(menu::width(230.0, 20.0), menu::QUERY_H + 3.0 * menu::LINE_H + 2.0 * menu::PAD));
    menu::frame(p, &t, frame);
    let row = |n: f32| {
        Rect::from_min_size(pos2(frame.left(), frame.top() + menu::PAD + n * menu::LINE_H), vec2(frame.width(), menu::LINE_H))
    };
    menu::query(p, &t, row(0.0), &TextField::new("fade"));
    let below = |n: f32| row(n).translate(vec2(0.0, menu::PAD));
    let fade_in = menu::Line { title: "Set fade in…", key: None, enabled: true, tick: None };
    menu::found(p, &t, below(1.0), fade_in, Some("Gain and fades"), &[4, 5, 6, 7], true);
    let fades = menu::Line { title: "Remove fades", key: Some("⌥F"), enabled: true, tick: None };
    menu::found(p, &t, below(2.0), fades, None, &[7, 8, 9, 10], false);
    let greyed = menu::Line { title: "Set fade length", key: None, enabled: false, tick: None };
    menu::found(p, &t, below(3.0), greyed, None, &[4, 5, 6, 7], false);
    rows.caption(frame, "typed “fade”: lit, found, greyed");

    // A check in its states, and a box of several lines: empty with its hint, and typed in.
    let at = rows.row("form::check, text_box", "kit/form.rs", 64.0);
    let ground = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 72.0));
    p.rect_filled(ground, 0.0, t.panel);
    let checks = [(false, State::Rest, "off"), (false, State::Hover, "hover"), (true, State::Rest, "on")];
    for (n, (on, state, caption)) in checks.into_iter().enumerate() {
        let r = small(at.x + n as f32 * 50.0, at.y + 4.0, super::form::CHECK, super::form::CHECK);
        super::form::check(p, &t, r, on, state);
        rows.caption(r, caption);
    }
    let font = FontId::proportional(12.0);
    let r = small(at.x + 170.0, at.y, 250.0, 50.0);
    super::form::text_box(p, &t, r, &TextField::new(""), true, "What did you do, and what happened?", font.clone());
    rows.caption(r, "empty, typing");
    let r = small(at.x + 440.0, at.y, 250.0, 50.0);
    let said = TextField::new("Dragging a fade made the item jump a bar to the left, twice.");
    super::form::text_box(p, &t, r, &said, true, "", font);
    rows.caption(r, "wrapped, the caret at the end");

    // A comment's pin, on a lane's ground as on an item.
    let at = rows.row("comment::pin", "kit/comment.rs", 24.0);
    let ground = Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(7.0 * STEP, 28.0));
    p.rect_filled(ground, 0.0, t.lane);
    let pins = [
        (comment::Pin { messages: 1, resolved: false, lit: false, new: false }, State::Rest, "one message"),
        (comment::Pin { messages: 3, resolved: false, lit: false, new: false }, State::Rest, "three"),
        (comment::Pin { messages: 3, resolved: false, lit: false, new: false }, State::Hover, "hover"),
        (comment::Pin { messages: 3, resolved: false, lit: false, new: true }, State::Rest, "new"),
        (comment::Pin { messages: 3, resolved: false, lit: true, new: false }, State::Rest, "open"),
        (comment::Pin { messages: 2, resolved: true, lit: true, new: false }, State::Rest, "resolved, open"),
    ];
    for (n, (pin, state, caption)) in pins.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(at.x + n as f32 * STEP, at.y), comment::ROOM);
        comment::pin(p, &t, r, pin, state);
        rows.caption(r, caption);
    }

    // What ⌥ will do, beside the pointer.
    let at = rows.row("pencil::badge", "kit/pencil.rs", 34.0);
    let does = [
        (Does::Draw, "draw"),
        (Does::Erase, "erase"),
        (Does::Cut, "cut"),
        (Does::Stretch, "stretch"),
        (Does::Range, "range"),
        (Does::Slip, "slip"),
    ];
    for (n, (does, caption)) in does.into_iter().enumerate() {
        let tip = pos2(at.x + n as f32 * STEP, at.y - 4.0);
        pencil::badge(p, &t, tip, does);
        rows.caption(Rect::from_min_size(tip, vec2(30.0, 30.0)), caption);
    }

    // The pad of a drum part that follows: at rest with three sections, the middle chosen;
    // under the pointer with one; held.
    let at = rows.row("pad::pad, pad::dot, pad::path", "kit/pad.rs", 150.0);
    let colours = [Color32::from_rgb(214, 96, 77), Color32::from_rgb(90, 150, 220), Color32::from_rgb(120, 180, 110)];
    for (n, (state, caption)) in
        [(State::Rest, "three sections, one chosen"), (State::Hover, "hover"), (State::Press, "held")].into_iter().enumerate()
    {
        let r = Rect::from_min_size(pos2(at.x + pad::WORDS_ROOM + n as f32 * 230.0, at.y), vec2(130.0, 130.0));
        pad::pad(p, &t, r, state);
        let spots: &[(f64, f64, &str)] = match n {
            0 => &[(0.2, 0.25, "Verse"), (0.75, 0.8, "Chorus"), (0.45, 0.4, "Bridge")],
            _ => &[(0.6, 0.55, "Riff")],
        };
        let points: Vec<Pos2> = spots.iter().map(|(x, y, _)| pad::place(r, *x, *y)).collect();
        pad::path(p, &t, &points);
        for (k, ((_, _, name), c)) in spots.iter().zip(&points).enumerate() {
            let chosen = n == 2 || k == 1 && n == 0;
            let state = if n == 1 { State::Hover } else { State::Rest };
            pad::dot(p, &t, *c, colours[k % 3], name, chosen, state, r);
        }
        rows.caption(Rect::from_min_size(r.min, vec2(r.width(), r.height() + 14.0)), caption);
    }

    // The trackpad's pads: still; one lit by a hit, one empty; chosen in Set pads.
    let at = rows.row("trackpad::pads", "kit/trackpad.rs", 164.0);
    let accent = Color32::from_rgb(214, 96, 77);
    let names = ["Kick", "Snare", "Low tom", "High tom", "Closed HH", "Open HH", "Ride", "Crash"];
    for (n, caption) in ["still", "a hit, one empty", "chosen"].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(at.x + 4.0 + n as f32 * 260.0, at.y + 4.0), vec2(224.0, 140.0));
        let pads: Vec<trackpad::Pad> = names
            .iter()
            .enumerate()
            .map(|(k, name)| trackpad::Pad {
                name: (n != 1 || k != 6).then_some(*name),
                sub: None,
                root: false,
                lit: if n == 1 && k == 1 { trackpad::flash(110, 0.05) } else { 0.0 },
                chosen: n == 2 && k == 0,
            })
            .collect();
        trackpad::pads(p, &t, r, 4, &pads, accent, "");
        rows.caption(Rect::from_min_size(r.min, vec2(r.width(), r.height() + 6.0)), caption);
    }
    // Notes: a strip of E minor, the roots tinted, one held and moved up.
    let at = rows.row("trackpad::pads, held, moved", "kit/trackpad.rs", 164.0);
    let r = Rect::from_min_size(pos2(at.x + 4.0, at.y + 4.0), vec2(224.0, 140.0));
    let notes = [("E", "2"), ("F#", "2"), ("G", "2"), ("A", "2"), ("B", "2"), ("C", "3"), ("D", "3"), ("E", "3")];
    let pads: Vec<trackpad::Pad> = notes
        .iter()
        .enumerate()
        .map(|(k, (name, octave))| trackpad::Pad {
            name: Some(*name),
            sub: Some(*octave),
            root: k == 0 || k == 7,
            lit: if k == 2 { trackpad::held(100) } else { 0.0 },
            chosen: false,
        })
        .collect();
    trackpad::pads(p, &t, r, 8, &pads, accent, "");
    trackpad::moved(p, &t, trackpad::cell(r, 8, 1, 2), 0.6);
    rows.caption(Rect::from_min_size(r.min, vec2(r.width(), r.height() + 6.0)), "notes: roots, one held");

    // A colour swatch: at rest, under the pointer, the one in force.
    let at = rows.row("swatch::swatch", "kit/swatch.rs", 30.0);
    let looks = [(State::Rest, false, "rest"), (State::Hover, false, "hover"), (State::Rest, true, "in force")];
    for (n, (state, current, caption)) in looks.into_iter().enumerate() {
        let r = small(at.x + 4.0 + n as f32 * STEP, at.y + 2.0, swatch::SIDE, swatch::SIDE);
        swatch::swatch(p, &t, r, t.palette(n), current, state);
        rows.caption(r, caption);
    }

    // An automation row's header: its dot, the mark after its name, W's stand-in on a frozen
    // row, the cross, the value's bar with its text, a name on three lines, the add row's words.
    let at = rows.row("an automation row's header", "kit/button.rs row_dot… · kit/value.rs bar, wrapped", 72.0);
    p.rect_filled(Rect::from_min_size(pos2(at.x - 6.0, at.y - 4.0), vec2(760.0, 76.0)), 0.0, t.panel);
    let dots = [
        (button::RowDot::On, State::Rest, "on"),
        (button::RowDot::On, State::Hover, "hover"),
        (button::RowDot::Bypassed, State::Rest, "bypassed"),
        (button::RowDot::Frozen, State::Rest, "frozen"),
    ];
    for (n, (dot, state, caption)) in dots.into_iter().enumerate() {
        let r = small(at.x + n as f32 * 44.0, at.y, 16.0, 16.0);
        button::row_dot(p, &t, r.center(), dot, state);
        rows.caption(r, caption);
    }
    let r = small(at.x + 180.0, at.y, 16.0, 16.0);
    button::row_mark(p, r.center(), t.faint);
    rows.caption(r, "mark");
    let r = small(at.x + 224.0, at.y, 19.0, 16.0);
    button::frozen_mark(p, &t, r);
    rows.caption(r, "frozen");
    for (n, (state, caption)) in [(State::Rest, "cross"), (State::Hover, "hover")].into_iter().enumerate() {
        let r = small(at.x + 268.0 + n as f32 * 44.0, at.y, 17.0, 18.0);
        button::row_cross(p, &t, r, state);
        rows.caption(r, caption);
    }
    let bars = [
        (value::Bar::Read, State::Rest, "read"),
        (value::Bar::Read, State::Hover, "hover"),
        (value::Bar::Quiet, State::Rest, "off or bypassed"),
        (value::Bar::Frozen, State::Rest, "frozen"),
    ];
    for (n, (bar, state, caption)) in bars.into_iter().enumerate() {
        let r = small(at.x + 370.0 + n as f32 * 96.0, at.y + 5.0, 72.0, value::BAR_H);
        value::bar(p, &t, r, 0.6, accent, bar, state);
        value::bar_text(p, &t, pos2(r.right(), r.bottom() + 4.0), "-4.4 dB", bar, false);
        rows.caption(Rect::from_min_size(r.min, vec2(r.width(), 26.0)), caption);
    }
    let lines = value::wrapped(p, "Helix Native · Amp 2 · Presence and more", 120.0, 3);
    for (n, line) in lines.iter().enumerate() {
        let at = pos2(at.x, at.y + 32.0 + n as f32 * 13.0);
        p.text(at, Align2::LEFT_TOP, line, FontId::proportional(value::WRAP_FONT), t.dim);
    }
    for (n, (state, text)) in
        [(State::Rest, "+ Add automation"), (State::Hover, "Show all · 2 hidden"), (State::NotNow, "Show all")]
            .into_iter()
            .enumerate()
    {
        let r = small(at.x + 180.0 + n as f32 * 150.0, at.y + 46.0, button::words_width(p, text), 16.0);
        button::words(p, &t, r, text, state);
    }
}
