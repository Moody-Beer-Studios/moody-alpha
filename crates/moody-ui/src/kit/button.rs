//! Buttons (the design page, sections `mouse`, `top` and `headers`): an icon on the bars,
//! a letter for M S R ø F, a word in a panel's line, an icon with a label, a chip that
//! counts or names something, and the ground a group of buttons stands on.

use super::icon::{GRID, Icon};
use super::state::{Look, State};
use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

/// The side of a button with an icon on a bar, its corner, and the side of its icon.
pub(crate) const ICON_BUTTON: f32 = 24.0;
pub(crate) const ICON_BUTTON_R: f32 = 5.0;
/// A lettered button: a track header's is 19 × 18, a strip's lower and narrower. One
/// corner for both, as the refined header has it (`docs/design/track-controls`, `.new .tl`).
pub(crate) const LETTER_R: f32 = 3.0;
pub(crate) const LETTER_FONT: f32 = 10.0;
/// A header's letter, from 18 points of height. The Proposal's is bold; the window has
/// one face, so it is the regular one.
const LETTER_FONT_HEAD: f32 = 11.0;
/// A word on a panel's line (Shown, Path, the Editor's keys, Render's settings).
pub(crate) const TEXT_BUTTON_R: f32 = 3.0;
pub(crate) const TEXT_BUTTON_FONT: f32 = 10.0;
/// A count's font, the click's splits.
pub(crate) const COUNT_FONT: f32 = 9.0;
/// A chip on a header's second line: `fx2`, the input, the automation mode.
pub(crate) const CHIP_R: f32 = 3.0;
pub(crate) const CHIP_FONT: f32 = 10.0;
/// How far the ground of a group of buttons reaches past them, and its corner.
pub(crate) const GROUP_PAD: f32 = 2.0;
pub(crate) const GROUP_R: f32 = 6.0;
/// An icon with a label: the room before the icon, the icon's room, and the gap to the text.
pub(crate) const LABEL_PAD: f32 = 4.0;
pub(crate) const LABEL_ICON: f32 = 16.0;
pub(crate) const LABEL_GAP: f32 = 5.0;

/// A button with an icon in `rect`, painted with `look` (`Theme::icon_button`).
pub(crate) fn icon(painter: &Painter, rect: Rect, icon: Icon, look: Look) {
    painter.rect_filled(rect, ICON_BUTTON_R, look.fill);
    icon.draw(painter, rect.center(), GRID, look.ink);
}

/// A button with an icon and a label after it, as the snap and the arrangement's chip:
/// the icon alone, centred, when `label` is empty.
pub(crate) fn icon_label(painter: &Painter, rect: Rect, icon: Icon, label: &str, font: FontId, look: Look) {
    painter.rect_filled(rect, ICON_BUTTON_R, look.fill);
    if label.is_empty() {
        return icon.draw(painter, rect.center(), GRID, look.ink);
    }
    icon.draw(painter, pos2(rect.left() + LABEL_PAD + GRID * 0.5, rect.center().y), GRID, look.ink);
    let x = rect.left() + LABEL_PAD + LABEL_ICON + LABEL_GAP;
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, font, look.ink);
}

/// How wide `icon_label` wants to be for `label`, given its text's width.
pub(crate) fn icon_label_width(text_width: f32) -> f32 {
    if text_width <= 0.0 { ICON_BUTTON } else { LABEL_PAD + LABEL_ICON + LABEL_GAP + text_width + LABEL_PAD * 2.0 }
}

/// A lettered button (M S R ø F), its letter in the bold as the design has it, painted with `look` (`Theme::letter_button`).
pub(crate) fn letter(painter: &Painter, rect: Rect, letter: &str, look: Look) {
    ground(painter, rect, LETTER_R, look);
    let size = match rect.height() {
        h if h < 16.0 => LETTER_FONT - 1.0,
        h if h < 18.0 => LETTER_FONT,
        _ => LETTER_FONT_HEAD,
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, letter, super::font::bold(size), look.ink);
}

/// A lettered button that fills from the left as a job comes along (freezing, rendering in
/// place): `done` of it in `colour`, on `ground` (`Theme::quiet_on`).
pub(crate) fn letter_filling(
    painter: &Painter,
    t: &Theme,
    rect: Rect,
    letter: &str,
    done: f32,
    colour: Color32,
    ground: Color32,
) {
    painter.rect_filled(rect, LETTER_R, ground);
    let mut part = rect;
    part.set_right(rect.left() + rect.width() * done.clamp(0.0, 1.0));
    painter.with_clip_rect(part).rect_filled(rect, LETTER_R, colour.gamma_multiply(0.7));
    self::letter(painter, rect, letter, Look::new(Color32::TRANSPARENT, t.text));
}

/// A look's fill in `rect` and, where it has one, its line: a point wide inside `rect`, so
/// that a button with a line and one without cover the same pixels. Under a solid line the
/// fill ends half a point in: none of it shows around the line's corners.
fn ground(painter: &Painter, rect: Rect, corner: f32, look: Look) {
    if look.edge == Color32::TRANSPARENT {
        painter.rect_filled(rect, corner, look.fill);
    } else if look.edge.is_opaque() {
        painter.rect_filled(rect.shrink(0.5), corner - 0.5, look.fill);
        edge(painter, rect, corner, look.edge);
    } else {
        painter.rect_filled(rect, corner, look.fill);
        edge(painter, rect, corner, look.edge);
    }
}

/// A button edged in `colour`, over what was painted: record with a range to punch into,
/// a frozen track that plays live. The line's outer side is `rect`'s.
pub(crate) fn edge(painter: &Painter, rect: Rect, corner: f32, colour: Color32) {
    painter.rect_stroke(rect, corner, Stroke::new(1.0, colour), StrokeKind::Inside);
}

/// A word on a panel's line: on its own faint ground, the accent over a tint of itself
/// when it is what is set, its text cut to fit.
pub(crate) fn text(painter: &Painter, t: &Theme, rect: Rect, text: &str, state: State, on: bool) {
    text_in(painter, t, rect, text, state, on.then_some(t.accent));
}

/// A word in its own colour, `on`, over a tint of it when it is on: the monitor's Dim and
/// Mute.
pub(crate) fn text_in(painter: &Painter, t: &Theme, rect: Rect, text: &str, state: State, on: Option<Color32>) {
    word(painter, rect, text, TEXT_BUTTON_FONT, t.text_button(state, on));
}

/// A word in a group (`group`), one of a few that choose one thing: Shown and Path, Piano
/// roll and Drum grid, the click's sounds. Each keeps its own faint ground inside the group's,
/// so that the ones not chosen still read as buttons, and the one chosen is the accent over a tint.
pub(crate) fn grouped(painter: &Painter, t: &Theme, rect: Rect, text: &str, state: State, on: bool) {
    self::text(painter, t, rect, text, state, on);
}

/// One of a row of small counts that picks one, the click's splits of a beat: the one picked
/// in the lit colour.
pub(crate) fn count(painter: &Painter, t: &Theme, rect: Rect, text: &str, on: bool) {
    word(painter, rect, text, COUNT_FONT, t.count_button(on));
}

fn word(painter: &Painter, rect: Rect, text: &str, font: f32, look: Look) {
    painter.rect_filled(rect, TEXT_BUTTON_R, look.fill);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(font), look.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
    let galley = painter.layout_job(job);
    painter.galley(rect.center() - galley.size() * 0.5, galley, look.ink);
}

/// How a chip says what it holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Chip {
    /// Filled: what can be opened (the fx chain).
    Filled,
    /// Edged: what is chosen from a list (the input, the automation mode).
    Edged,
}

/// A chip on a header's second line: `text` in `ink` (faint for what is normal, dim for
/// what is set, the accent while its list is open), on `ground`, the quiet colour of the
/// row it is on (`Theme::quiet_on`). Text too long for it ends in "…".
pub(crate) fn chip(painter: &Painter, rect: Rect, kind: Chip, text: &str, ink: Color32, ground: Color32) {
    match kind {
        Chip::Filled => _ = painter.rect_filled(rect, CHIP_R, ground),
        Chip::Edged => _ = painter.rect_stroke(rect, CHIP_R, Stroke::new(1.0, ground), StrokeKind::Inside),
    }
    let galley = crate::scroll::fitted(painter, text.to_string(), FontId::proportional(CHIP_FONT), ink, rect.width() - 4.0);
    painter.galley(rect.center() - galley.size() * 0.5, galley, ink);
}

/// How large the icon of an `icon_chip` is drawn.
const CHIP_ICON: f32 = 11.0;

/// A filled chip with an icon before its text, as the sends' path and a count: `text` in
/// `ink` on `ground`, as `chip`.
pub(crate) fn icon_chip(painter: &Painter, rect: Rect, icon: Icon, text: &str, ink: Color32, ground: Color32) {
    painter.rect_filled(rect, CHIP_R, ground);
    let font = FontId::proportional(CHIP_FONT);
    let galley = painter.layout_no_wrap(text.to_string(), font, ink);
    let w = CHIP_ICON + 1.0 + galley.size().x;
    let left = rect.center().x - w * 0.5;
    icon.draw(painter, pos2(left + CHIP_ICON * 0.5, rect.center().y), CHIP_ICON, ink);
    painter.galley(pos2(left + CHIP_ICON + 1.0, rect.center().y - galley.size().y * 0.5), galley, ink);
}

/// The track chip in an fx window's bar: the track's colour as a dot, then its name, on a
/// button's ground (the design page's `plugins`, the mock's `.plugwin .chip`).
pub(crate) const TRACK_CHIP_H: f32 = 20.0;
const TRACK_CHIP_PAD: f32 = 6.0;
const TRACK_CHIP_DOT: f32 = 3.0;
const TRACK_CHIP_GAP: f32 = 5.0;
const TRACK_CHIP_FONT: f32 = 11.0;
/// The widest a track chip is: a longer name is cut.
pub(crate) const TRACK_CHIP_MOST: f32 = 140.0;

/// How wide the track chip of `name` is, with a dot or without.
pub(crate) fn track_chip_width(painter: &Painter, name: &str, dot: bool) -> f32 {
    let text = painter.layout_no_wrap(name.to_string(), FontId::proportional(TRACK_CHIP_FONT), Color32::WHITE).size().x;
    let lead = if dot { 2.0 * TRACK_CHIP_DOT + TRACK_CHIP_GAP } else { 0.0 };
    (2.0 * TRACK_CHIP_PAD + lead + text).min(TRACK_CHIP_MOST)
}

/// The track chip in `rect`: `colour`'s dot where there is one (the master and the monitor
/// have none), and the name in the dim ink, cut to fit.
pub(crate) fn track_chip(painter: &Painter, t: &Theme, rect: Rect, name: &str, colour: Option<Color32>) {
    painter.rect_filled(rect, LETTER_R, t.button);
    let mut left = rect.left() + TRACK_CHIP_PAD;
    if let Some(colour) = colour {
        painter.circle_filled(pos2(left + TRACK_CHIP_DOT, rect.center().y), TRACK_CHIP_DOT, colour);
        left += 2.0 * TRACK_CHIP_DOT + TRACK_CHIP_GAP;
    }
    let room = rect.right() - TRACK_CHIP_PAD - left;
    let galley = crate::scroll::fitted(painter, name.to_string(), FontId::proportional(TRACK_CHIP_FONT), t.dim, room);
    painter.galley(pos2(left, rect.center().y - galley.size().y * 0.5), galley, t.dim);
}

/// The ground of a group of buttons, such as Shown and Path: one rounded field
/// a little larger than the buttons in `first`..`last`.
pub(crate) fn group(painter: &Painter, t: &Theme, first: Rect, last: Rect) {
    painter.rect_filled(first.union(last).expand(GROUP_PAD), GROUP_R, t.button);
}

/// Where a bypass switch is drawn, which decides its size: a strip's is the smallest. It
/// is green wherever it is, as a meter that sees signal (the design page, section
/// `plugins`): the accent is for what is selected and lit, not for what works.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bypass {
    /// A line of a strip's fx, the mixer's or the monitor's.
    Strip,
    /// A line of a chain in a list: the header's fx list, the inspector.
    Line,
    /// The title bar of an fx's window.
    Window,
}

/// A bypass switch at `centre`: full while the fx works, a ring while it is bypassed.
pub(crate) fn bypass(painter: &Painter, t: &Theme, centre: egui::Pos2, at: Bypass, works: bool) {
    let (full, ring, width, on, off) = match at {
        Bypass::Strip => (3.0, 2.5, 1.0, t.meter, t.faint),
        Bypass::Line => (4.0, 3.5, 1.2, t.meter, t.dim),
        Bypass::Window => (4.5, 4.0, 1.3, t.meter, t.dim),
    };
    match works {
        true => _ = painter.circle_filled(centre, full, on),
        false => _ = painter.circle_stroke(centre, ring, Stroke::new(width, off)),
    }
}

/// A small button with an icon and no ground at rest, lifted under the pointer: an eye.
pub(crate) fn small_icon(painter: &Painter, t: &Theme, rect: Rect, icon: Icon, size: f32, ink: Color32, state: State) {
    if matches!(state, State::Hover | State::Press) {
        painter.rect_filled(rect, LETTER_R, t.button_hover);
    }
    icon.draw(painter, rect.center(), size, ink);
}

/// The eye that shows or hides a track or a lane: open and dim while it is shown, struck
/// through and faint while it is hidden.
pub(crate) fn eye(painter: &Painter, t: &Theme, rect: Rect, size: f32, shown: bool, state: State) {
    let (icon, ink) = if shown { (Icon::Eye, t.dim) } else { (Icon::EyeOff, t.faint) };
    small_icon(painter, t, rect, icon, size, ink, state);
}

/// The triangle that folds what is under a row: right when folded, down when open.
pub(crate) fn disclosure(painter: &Painter, c: egui::Pos2, open: bool, ink: Color32) {
    let points = match open {
        false => vec![pos2(c.x - 2.5, c.y - 4.0), pos2(c.x - 2.5, c.y + 4.0), pos2(c.x + 3.5, c.y)],
        true => vec![pos2(c.x - 4.0, c.y - 2.5), pos2(c.x + 4.0, c.y - 2.5), pos2(c.x, c.y + 3.5)],
    };
    painter.add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
}

/// A count beside a folded row: how many lanes are hidden under it.
pub(crate) fn badge(painter: &Painter, t: &Theme, rect: Rect, count: usize) {
    painter.rect_filled(rect, rect.height() * 0.5, t.line);
    painter.text(rect.center(), Align2::CENTER_CENTER, count.to_string(), FontId::proportional(9.0), t.text);
}

/// The cross that closes a panel or a window, lifted under the pointer.
pub(crate) fn close(painter: &Painter, t: &Theme, rect: Rect, state: State) {
    let lit = matches!(state, State::Hover | State::Press);
    if lit {
        painter.rect_filled(rect, TEXT_BUTTON_R, t.line);
    }
    let c = rect.shrink(5.5);
    let stroke = Stroke::new(1.3, if lit { t.text } else { t.dim });
    painter.line_segment([c.left_top(), c.right_bottom()], stroke);
    painter.line_segment([c.right_top(), c.left_bottom()], stroke);
}

/// The button that takes a panel into a window of its own: a window with an arrow out of
/// its corner, pointing in for the way back (`out`).
pub(crate) fn window(painter: &Painter, t: &Theme, rect: Rect, out: bool, state: State) {
    let lit = matches!(state, State::Hover | State::Press);
    if lit {
        painter.rect_filled(rect, TEXT_BUTTON_R, t.line);
    }
    let stroke = Stroke::new(1.2, if lit { t.text } else { t.dim });
    let c = rect.shrink(4.5);
    let pane = Rect::from_min_max(pos2(c.left(), c.top() + 3.0), pos2(c.right() - 3.0, c.bottom()));
    painter.rect_stroke(pane, 1.0, stroke, StrokeKind::Inside);
    let (tip, tail) = (pos2(c.right() + 0.5, c.top() - 0.5), pos2(c.right() - 4.5, c.top() + 4.5));
    let (tip, tail) = if out { (tail, tip) } else { (tip, tail) };
    let back = if out { 1.0 } else { -1.0 };
    painter.line_segment([tail, tip], stroke);
    painter.line_segment([tip, pos2(tip.x + 3.5 * back, tip.y)], stroke);
    painter.line_segment([tip, pos2(tip.x, tip.y - 3.5 * back)], stroke);
}

/// The small cross that cancels a running job or takes a line out of a list.
pub(crate) fn cancel(painter: &Painter, t: &Theme, rect: Rect) {
    let c = rect.shrink(3.5);
    let stroke = Stroke::new(1.4, t.dim);
    painter.line_segment([c.left_top(), c.right_bottom()], stroke);
    painter.line_segment([c.right_top(), c.left_bottom()], stroke);
}

/// A menu's mark at the right end of a button.
pub(crate) fn menu_mark(painter: &Painter, rect: Rect, ink: Color32) {
    Icon::Down.draw(painter, pos2(rect.right() - 7.0, rect.center().y), 10.0, ink);
}

/// Where the icon of a button with a menu's mark goes: in the room left of the mark.
pub(crate) fn with_menu_mark(rect: Rect) -> egui::Pos2 {
    pos2(rect.left() + ICON_BUTTON * 0.5, rect.center().y)
}

/// The two rings of the channel format (mono one, stereo two), as on a header and a strip:
/// mono in the text's colour, stereo, what most tracks are, quiet.
pub(crate) fn format(painter: &Painter, t: &Theme, rect: Rect, mono: bool) {
    let (apart, ink) = if mono { (0.0, t.text) } else { (2.5, t.faint) };
    for side in [-apart, apart] {
        painter.circle_stroke(rect.center() + vec2(side, 0.0), 4.0, Stroke::new(1.0, ink));
    }
}

/// A track header's buttons on lines 2 and 3 (Track Headers Compared, `#try`): 22 by 20
/// around a 16-point drawing, 3 apart. Their corner is the refinement's of 2026-12-15; the
/// input's and what stands in a list keep the wider one.
pub(crate) const HEAD_W: f32 = 22.0;
pub(crate) const HEAD_H: f32 = 20.0;
pub(crate) const HEAD_GAP: f32 = 3.0;
pub(crate) const HEAD_R: f32 = 3.0;
const LIST_R: f32 = 4.0;
const HEAD_FONT: f32 = 11.0;
const MORE_FONT: f32 = 10.0;
/// The room a character takes in the header's 11-point mono, and in its 11-point words:
/// a layout is worked out without the fonts, so that a test can ask for it.
const HEAD_MONO_W: f32 = 6.7;
const HEAD_WORD_W: f32 = 5.6;

/// A header's button with one of its drawings, painted with `look` (`Theme::head_button`).
pub(crate) fn head_icon(painter: &Painter, rect: Rect, icon: super::icon::HeadIcon, look: Look) {
    head_ground(painter, rect, look);
    icon.draw(painter, rect.center(), look.ink);
}

/// The snowflake before the name of a frozen track (the Proposal's `.tq.frz`): 18 by 18
/// on line 1, its drawing at 14.
pub(crate) const SNOW: egui::Vec2 = vec2(18.0, 18.0);
const SNOW_ICON: f32 = 14.0;

pub(crate) fn snowflake(painter: &Painter, rect: Rect, look: Look) {
    head_ground(painter, rect, look);
    super::icon::HeadIcon::Freeze.draw_sized(painter, rect.center(), SNOW_ICON, look.ink);
}

/// What a header's button stands on, for a drawing the caller paints (the rack, the io).
pub(crate) fn head_ground(painter: &Painter, rect: Rect, look: Look) {
    ground(painter, rect, HEAD_R, look);
}

/// The switch of a whole fx chain, beside a header's fx button (the mock's `.tpow`): its
/// room, which begins `CHAIN_GAP` after the button, and the dot's radius.
pub(crate) const CHAIN_W: f32 = 12.0;
pub(crate) const CHAIN_GAP: f32 = 1.0;
const CHAIN_DOT: f32 = 3.0;

/// How a track's chain stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Chain {
    On,
    /// Every fx is passed over, each keeping its own switch.
    Bypassed,
    /// The track plays its rendered audio: the chain cannot be switched.
    Frozen,
}

/// The chain's dot in `rect`: green while the chain is on, an amber ring while it is
/// bypassed, grey on a frozen track, where it does not react.
pub(crate) fn chain_dot(painter: &Painter, t: &Theme, rect: Rect, chain: Chain, state: State) {
    let c = pos2(rect.left() + CHAIN_W * 0.5, rect.center().y);
    let lifted = matches!(state, State::Hover | State::Press) && chain != Chain::Frozen;
    // A halo of its own colour: the group it stands in is what the pointer lifts.
    if lifted {
        let halo = if chain == Chain::On { t.meter.gamma_multiply(0.24) } else { t.button_hover };
        painter.circle_filled(c, CHAIN_DOT + 2.0, halo);
    }
    match chain {
        Chain::On => _ = painter.circle_filled(c, CHAIN_DOT, t.meter.gamma_multiply(if lifted { 1.0 } else { 0.7 })),
        Chain::Bypassed => _ = painter.circle_stroke(c, CHAIN_DOT - 0.35, Stroke::new(1.3, t.accent)),
        Chain::Frozen => _ = painter.circle_filled(c, CHAIN_DOT, t.faint.gamma_multiply(0.45)),
    }
}

/// The same switch at the top of the chain's list, with its word (the mock's `.tall`):
/// how wide it is, and the switch.
pub(crate) fn chain_switch_width(chain: Chain) -> f32 {
    6.0 + 8.0 + 5.0 + (chain_word(chain).chars().count() as f32 * HEAD_WORD_W).ceil() + 6.0
}

fn chain_word(chain: Chain) -> &'static str {
    match chain {
        Chain::Bypassed => "all bypassed",
        Chain::On | Chain::Frozen => "chain on",
    }
}

pub(crate) fn chain_switch(painter: &Painter, t: &Theme, rect: Rect, chain: Chain, state: State) {
    let lifted = matches!(state, State::Hover | State::Press) && chain != Chain::Frozen;
    painter.rect_filled(rect, LIST_R, if lifted { t.button_hover } else { t.button });
    let c = pos2(rect.left() + 6.0 + 4.0, rect.center().y);
    let ink = match chain {
        Chain::On => t.dim,
        Chain::Bypassed => t.accent,
        Chain::Frozen => t.dim.gamma_multiply(super::state::NOT_NOW),
    };
    match chain {
        Chain::On => _ = painter.circle_filled(c, 4.0, t.meter),
        Chain::Bypassed => _ = painter.circle_stroke(c, 3.5, Stroke::new(1.0, t.accent)),
        Chain::Frozen => _ = painter.circle_filled(c, 4.0, t.faint.gamma_multiply(0.45)),
    }
    painter.text(
        pos2(c.x + 4.0 + 5.0, rect.center().y),
        Align2::LEFT_CENTER,
        chain_word(chain),
        FontId::proportional(HEAD_FONT),
        ink,
    );
}

/// A button in the heading of a header's list, the format's and the polarity's: 22 by 19.
pub(crate) const TITLE: egui::Vec2 = vec2(22.0, 19.0);

/// The polarity's button, Ø, in `rect`: faint, in the accent while the polarity is inverted.
pub(crate) fn phase(painter: &Painter, t: &Theme, rect: Rect, on: bool, state: State) {
    let c = rect.center();
    if matches!(state, State::Hover | State::Press) {
        painter.rect_filled(rect, HEAD_R, t.button_hover);
    }
    let ink = match (on, state) {
        (true, _) => t.accent,
        (false, State::Hover | State::Press) => t.text,
        (false, _) => t.faint,
    };
    let stroke = Stroke::new(1.3, ink);
    painter.circle_stroke(c, 4.2, stroke);
    painter.line_segment([c + vec2(-4.5, 5.5), c + vec2(4.5, -5.5)], stroke);
}

/// How wide the input of an armed track is for `name`: the drawing, the name, and air.
pub(crate) fn head_input_width(name: &str) -> f32 {
    3.0 + GRID + 3.0 + (name.chars().count() as f32 * HEAD_MONO_W).ceil() + 5.0
}

/// The input an armed track records from, in the record colour on a tint of it: the
/// signal into a jack, then the input's name. Lined under the pointer, as `Theme::head_button`.
pub(crate) fn head_input(painter: &Painter, t: &Theme, rect: Rect, name: &str, state: State) {
    // Its own colours, and under the pointer the dim line of the buttons beside it.
    let look = match state {
        State::Hover | State::Press => Look { fill: t.armed.gamma_multiply(0.2), ink: t.armed, edge: t.dim },
        State::Rest | State::NotNow => Look::new(t.armed.gamma_multiply(0.12), t.armed),
    };
    ground(painter, rect, LIST_R, look);
    super::icon::HeadIcon::Input.draw(painter, pos2(rect.left() + 3.0 + GRID * 0.5, rect.center().y), t.armed);
    let text = Rect::from_min_max(pos2(rect.left() + GRID + 6.0, rect.top()), pos2(rect.right() - 2.0, rect.bottom()));
    let at = pos2(text.left(), text.center().y);
    painter.with_clip_rect(text).text(at, Align2::LEFT_CENTER, name, FontId::monospace(HEAD_FONT), t.armed);
}

/// How wide a word after a header's button is: the automation's mode.
pub(crate) fn head_word_width(word: &str) -> f32 {
    1.0 + (word.chars().count() as f32 * HEAD_WORD_W).ceil() + 3.0
}

/// A word after a header's button, `struck` through while what it names is off.
pub(crate) fn head_word(painter: &Painter, rect: Rect, word: &str, look: Look, struck: bool) {
    head_ground(painter, rect, look);
    let at = pos2(rect.left() + 1.0, rect.center().y);
    let drawn = painter.text(at, Align2::LEFT_CENTER, word, FontId::proportional(HEAD_FONT), look.ink);
    if struck {
        let y = drawn.center().y.round() + 0.5;
        painter.line_segment([pos2(drawn.left(), y), pos2(drawn.right(), y)], Stroke::new(1.0, look.ink));
    }
}

/// How wide the end of a full line is for `n` buttons more.
pub(crate) fn head_more_width(n: usize) -> f32 {
    if n < 10 { HEAD_W } else { HEAD_W + 6.0 }
}

/// What a line of a header that hides wrapped buttons ends in: how many more there are.
pub(crate) fn head_more(painter: &Painter, t: &Theme, rect: Rect, n: usize, state: State) {
    let look = match state {
        State::Hover | State::Press => Look::new(t.button_hover, t.text),
        State::Rest | State::NotNow => Look::new(t.button, t.dim),
    };
    painter.rect_filled(rect, HEAD_R, look.fill);
    painter.text(rect.center(), Align2::CENTER_CENTER, format!("+{n}"), FontId::monospace(MORE_FONT), look.ink);
}

/// The dot before an automation row's name (the mock's `.tadot`): its room, which the
/// press goes by, and the dot's size.
pub(crate) const ROW_DOT_ROOM: f32 = 16.0;
const ROW_DOT: f32 = 4.0;

/// How an automation row stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowDot {
    On,
    /// Not read: the parameter stays where its control has it.
    Bypassed,
    /// A row of the chain's parameters on a frozen track: baked into the render.
    Frozen,
}

/// The dot of an automation row around `centre`: green while the row is read, a faint
/// ring while it is bypassed, grey on a frozen row, where it does not react.
pub(crate) fn row_dot(painter: &Painter, t: &Theme, centre: egui::Pos2, dot: RowDot, state: State) {
    if matches!(state, State::Hover | State::Press) && dot != RowDot::Frozen {
        painter.circle_filled(centre, ROW_DOT + 3.0, t.button_hover);
    }
    match dot {
        RowDot::On => _ = painter.circle_filled(centre, ROW_DOT, t.meter),
        RowDot::Bypassed => _ = painter.circle_stroke(centre, ROW_DOT - 0.65, Stroke::new(1.3, t.faint)),
        RowDot::Frozen => _ = painter.circle_filled(centre, ROW_DOT, t.faint.gamma_multiply(0.45)),
    }
}

/// In place of a frozen row's W: a small snowflake in the frozen colour (`.tl.afz`).
pub(crate) fn frozen_mark(painter: &Painter, t: &Theme, rect: Rect) {
    super::icon::HeadIcon::Freeze.draw_sized(painter, rect.center(), 12.0, t.frozen.gamma_multiply(0.6));
}

/// The cross that hides a row (`.tk.ahide`): faint, in the record colour under the pointer.
pub(crate) fn row_cross(painter: &Painter, t: &Theme, rect: Rect, state: State) {
    let lit = matches!(state, State::Hover | State::Press);
    let c = Rect::from_center_size(rect.center(), vec2(7.0, 7.0));
    let stroke = Stroke::new(1.2, if lit { t.armed } else { t.faint });
    painter.line_segment([c.left_top(), c.right_bottom()], stroke);
    painter.line_segment([c.right_top(), c.left_bottom()], stroke);
}

/// The small filled triangle after an automation row's name (`.tpar .ti.s`): a list opens there.
pub(crate) fn row_mark(painter: &Painter, centre: egui::Pos2, ink: Color32) {
    let (w, h) = (3.5, 2.0);
    let points = vec![centre + vec2(-w, -h), centre + vec2(w, -h), centre + vec2(0.0, h + 0.5)];
    painter.add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
}

/// Words that are a button, with no ground (`.tadd2`: "+ Add automation", "Show all"):
/// how wide they are, and the words, faint, in the accent under the pointer, and at less
/// than half strength while there is nothing for them to do (`NotNow`).
pub(crate) const WORDS_FONT: f32 = 11.5;

pub(crate) fn words_width(painter: &Painter, text: &str) -> f32 {
    painter.layout_no_wrap(text.to_string(), FontId::proportional(WORDS_FONT), Color32::WHITE).size().x.ceil()
}

pub(crate) fn words(painter: &Painter, t: &Theme, rect: Rect, text: &str, state: State) {
    let ink = match state {
        State::Hover | State::Press => t.accent,
        State::Rest => t.faint,
        State::NotNow => t.faint.gamma_multiply(0.45),
    };
    painter.text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(WORDS_FONT), ink);
}
