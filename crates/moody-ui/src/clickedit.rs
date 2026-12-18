//! The click's bars (M-5), a view of the Editor (the design page's `lower`): the bars of the
//! click region the Editor shows side by side, each with its clicks drawn as bars of their
//! level, as a step sequencer draws them. A drag in a bar sets the levels under it (snapped
//! to accent, beat, between and silent; `⌘` sets any level), one undo step a drag; the
//! buttons under a bar split its beats; a double click on its number gives it back the
//! region's pattern. The Editor's first line sets the region's own sound and split.
//! Everything is an action (`click.set_bar`, `click.reset_bar`, `click.set_pattern`), so the
//! palette and scripts can do the same.

use crate::app::App;
use crate::editor::Target;
use crate::gestures::CMD;
use crate::gestures::Kind;
use crate::gestures::panels as places;
use crate::panel::{self, DoubleClick, Lower};
use crate::scroll::Spans;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_model::{CLICK_LEVELS, ClickPattern, ClickSound, Item, ItemId, TempoMap};
use serde_json::json;

const HEAD_H: f32 = 18.0;
const BUTTON_H: f32 = panel::BUTTON_H;
const BAR_GAP: f32 = 6.0;
const BEAT_GAP: f32 = 4.0;
const MIN_BAR_W: f32 = 76.0;
/// The splits of a beat the buttons offer; any other is set from the palette.
const SPLITS: [u32; 4] = [1, 2, 3, 4];

/// A drag that sets the levels of one bar: where it began, and the levels so far.
#[derive(Clone, Debug)]
struct Paint {
    bar: u32,
    sub: u32,
    levels: Vec<f64>,
}

pub(crate) struct ClickPanel {
    /// How far the bars are scrolled, points.
    scroll: f32,
    paint: Option<Paint>,
    /// The bar whose number was last clicked, and when: a second click soon after resets it.
    head_click: DoubleClick<u32>,
}

impl Default for ClickPanel {
    fn default() -> Self {
        ClickPanel { scroll: 0.0, paint: None, head_click: DoubleClick::default() }
    }
}

/// One bar as the panel shows it.
#[derive(Clone, Debug)]
pub struct BarView {
    /// The song's bar, counted from 0.
    pub bar: u32,
    pub rect: Rect,
    pub head: Rect,
    /// Where its clicks are drawn and dragged, one rect each.
    pub cells: Vec<Rect>,
    pub splits: Vec<(u32, Rect)>,
    pub sub: u32,
    pub levels: Vec<f64>,
    /// It has a pattern of its own.
    pub own: bool,
    /// A signature starts here, or it is the first bar shown: "7/8".
    pub signature: Option<String>,
}

/// Where the panel's parts are, for drawing, the pointer, and tests.
#[derive(Clone, Debug)]
pub struct ClickLayout {
    pub zone: Rect,
    pub grip: Rect,
    /// The cross at the end of the Editor's first line.
    pub close: Rect,
    pub window: Rect,
    pub sounds: Vec<(ClickSound, Rect)>,
    /// The region's own split of a beat.
    pub splits: Vec<(u32, Rect)>,
    /// Where the bars are, scrolled within it.
    pub strip: Rect,
    pub bars: Vec<BarView>,
    /// The region shown, if a click region is selected.
    pub region: Option<ItemId>,
}

impl ClickLayout {
    pub fn bar(&self, bar: u32) -> Option<&BarView> {
        self.bars.iter().find(|b| b.bar == bar)
    }
}

/// The level a point `frac` of the way up a cell sets: the nearest of the four steps, or
/// with `exact` any level, in twentieths.
fn level_at(frac: f32, exact: bool) -> f64 {
    let frac = frac.clamp(0.0, 1.0) as f64;
    if exact {
        return (frac * 20.0).round() / 20.0;
    }
    CLICK_LEVELS.into_iter().min_by(|a, b| (a - frac).abs().total_cmp(&(b - frac).abs())).unwrap_or(0.0)
}

fn csv(levels: &[f64]) -> String {
    levels.iter().map(|l| format!("{l}")).collect::<Vec<_>>().join(",")
}

impl App {
    /// Whether the Editor is shown on a click region's bars.
    pub fn click_shown(&self) -> bool {
        self.editor_shown() && matches!(self.editor_target(), Target::Click(_))
    }

    /// Where the click's bars are, while the Editor shows them.
    pub fn click_layout(&self) -> Option<ClickLayout> {
        self.shown_zone(Lower::Editor).filter(|_| self.click_shown()).map(|zone| self.click_layout_in(zone))
    }

    /// The click region the Editor shows.
    fn click_region(&self) -> Option<Item> {
        let Target::Click(id) = self.editor_target() else { return None };
        self.session.project().item(id).map(|p| p.item.clone())
    }

    fn click_tempo(&self) -> TempoMap {
        self.session.project().props.tempo.clone()
    }

    /// `click.panel` (the click's menu, the palette): shows the Editor on a click region's
    /// bars, or hides it when it shows them. The region is the first selected one, else the
    /// one under the cursor on the first click track, or that track's first, selected alone.
    /// With no click it says how to get one.
    pub(crate) fn toggle_click_panel(&mut self) {
        if self.click_shown() {
            return self.toggle_editor();
        }
        let cursor = self.cursor();
        let project = self.session.project();
        let tracks = project.tracks_flat();
        let selection = &self.session.view().selection.items;
        let selected =
            tracks.iter().flat_map(|(t, _)| t.items()).find(|i| i.click_pattern().is_some() && selection.contains(&i.id));
        let selected = selected.map(|i| i.id);
        let region = selected.or_else(|| {
            let (track, _) = tracks.iter().find(|(t, _)| t.is_click())?;
            let regions: Vec<&Item> = track.items().collect();
            regions.iter().find(|i| i.start <= cursor && cursor < i.end()).or(regions.first()).map(|i| i.id)
        });
        let Some(id) = region else {
            self.message = "there is no click yet: C adds a click track".into();
            return;
        };
        if selected.is_none() {
            self.session.view_mut().selection.items = [id].into();
        }
        self.open_editor_on(id);
    }

    fn click_layout_in(&self, zone: Rect) -> ClickLayout {
        let inner = panel::inner(zone);
        let line = panel::line(zone);
        let mut out = ClickLayout {
            zone,
            grip: self.grip_of(Lower::Editor, zone),
            close: panel::close_rect(line),
            window: panel::window_rect(line),
            sounds: Vec::new(),
            splits: Vec::new(),
            strip: Rect::from_min_max(pos2(inner.left(), panel::bar_bottom(line) + 8.0), inner.max),
            bars: Vec::new(),
            region: None,
        };
        let Some(region) = self.click_region() else { return out };
        let Some(pattern) = region.click_pattern() else { return out };
        out.region = Some(region.id);
        // The first line, after what it shows: the region's sound, then its split of a beat.
        let top = line.top() + 1.0;
        let mut x = line.left() + 236.0;
        for sound in ClickSound::ALL {
            out.sounds.push((sound, Rect::from_min_size(pos2(x, top), vec2(48.0, BUTTON_H))));
            x += 51.0;
        }
        x += 64.0;
        for split in SPLITS {
            out.splits.push((split, Rect::from_min_size(pos2(x, top), vec2(24.0, BUTTON_H))));
            x += 27.0;
        }

        // The bars the region plays, side by side.
        let tempo = self.click_tempo();
        let first = tempo.bar_at_secs(region.start).floor().max(0.0) as u32;
        let end = tempo.bar_at_secs(region.end()).ceil().max(first as f64 + 1.0) as u32;
        let strip = out.strip;
        // The bars in sight, those at an edge cut by it.
        let widths = self.click_bar_widths();
        let spans = Spans::stacked(widths.iter().copied(), 0.0, BAR_GAP);
        let places = spans.place(strip.width(), self.click.scroll);
        for (bar, at) in (first..end).zip(places) {
            let Some(at) = at else { continue };
            let signature = tempo.signature_at_bar(bar);
            let (sub, levels) = pattern.bar_levels(bar, signature.beats_per_bar);
            let cell = bar_cell(sub);
            let beats = signature.beats_per_bar as f32;
            let w = widths[(bar - first) as usize];
            let rect = Rect::from_min_size(pos2(strip.left() + at, strip.top()), vec2(w, strip.height()));
            let head = Rect::from_min_size(rect.min, vec2(w, HEAD_H));
            let buttons_top = rect.bottom() - BUTTON_H - 4.0;
            let body =
                Rect::from_min_max(pos2(rect.left() + 6.0, head.bottom() + 4.0), pos2(rect.right() - 6.0, buttons_top - 6.0));
            let spare = body.width() - (levels.len() as f32 * cell + (beats - 1.0) * BEAT_GAP);
            let cells = (0..levels.len())
                .map(|n| {
                    let beat = (n as u32 / sub) as f32;
                    let left = body.left() + spare * 0.5 + n as f32 * cell + beat * BEAT_GAP;
                    Rect::from_min_max(pos2(left, body.top()), pos2(left + cell, body.bottom()))
                })
                .collect();
            let bw = (w - 12.0 - 3.0 * (SPLITS.len() as f32 - 1.0)) / SPLITS.len() as f32;
            let splits = SPLITS
                .iter()
                .enumerate()
                .map(|(n, s)| {
                    (*s, Rect::from_min_size(pos2(rect.left() + 6.0 + n as f32 * (bw + 3.0), buttons_top), vec2(bw, BUTTON_H)))
                })
                .collect();
            let starts = bar == first || tempo.signatures().iter().any(|s| s.bar == bar);
            out.bars.push(BarView {
                bar,
                rect,
                head,
                cells,
                splits,
                sub,
                levels,
                own: pattern.bar(bar).is_some(),
                signature: starts.then(|| format!("{}/{}", signature.beats_per_bar, signature.beat_unit)),
            });
        }
        out
    }

    /// The Editor, when it shows a click region: takes the pointer, then draws.
    pub(crate) fn click_bars(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        let over = self.click_pointer(ui, zone);
        let layout = self.click_layout_in(zone);
        self.draw_click(painter, &layout, over);
        // Asked again for the tooltips of the line's ends: the press was given out above.
        let pointer = self.pointer_in(crate::pointer::Part::Lower, zone);
        self.line_end_tips(&pointer, Lower::Editor, layout.close);
    }

    fn click_pointer(&mut self, ui: &mut egui::Ui, zone: Rect) -> Option<Pos2> {
        let pointer = self.pointer_in(crate::pointer::Part::Lower, zone);
        let (hover, over, down, released, now) = (pointer.hover, pointer.over, pointer.down, pointer.released, pointer.now);
        let (command, events) = (pointer.mods.command, self.turned(&pointer));
        // A press elsewhere gives the keys back to the timeline, as in the rest of the Editor.
        if pointer.pressed {
            self.editor.focused = over.is_some();
        }
        // A drag that Escape took back is over.
        if self.click.paint.is_some() && !self.session.previewing() {
            self.click.paint = None;
        }
        let layout = self.click_layout_in(zone);
        if let Some(p) = pointer.press()
            && !self.press_zone_grip(layout.grip, p, now)
            && !self.press_panel_close(Lower::Editor, layout.close, p)
        {
            self.click_press(p, &layout, now, command);
        }
        self.follow_zone_grip(pointer);
        if let (true, Some(p), Some(paint)) = (down, hover, self.click.paint.clone()) {
            // The press has set its click already: from the first move on it is a drag.
            if pointer.press().is_none() && pointer.delta != egui::Vec2::ZERO {
                self.does_live(Kind::Drag, CMD);
            }
            self.click_paint(p, &layout, paint, command);
        }
        if released && self.click.paint.take().is_some() {
            self.session.commit_preview();
        }
        if over.is_some() {
            let d = crate::scroll::wheel(&events);
            if d != egui::Vec2::ZERO {
                self.did(places::CLICK_PANEL, Kind::Wheel);
            }
            // Across, or down as across: the bars run one way only.
            self.click.scroll -= if d.x.abs() > d.y.abs() { d.x } else { d.y };
        }
        let spans = Spans::stacked(self.click_bar_widths(), 0.0, BAR_GAP);
        self.click.scroll = self.click.scroll.clamp(0.0, spans.most(layout.strip.width()));
        let icon = if self.zone.grip.held() || over.is_some_and(|p| layout.grip.contains(p)) {
            Some(CursorIcon::ResizeVertical)
        } else if self.click.paint.is_some()
            || over.is_some_and(|p| layout.strip.contains(p) && layout.bars.iter().any(|b| b.cells.iter().any(|c| c.contains(p))))
        {
            Some(CursorIcon::PointingHand)
        } else {
            None
        };
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }
        over
    }

    /// How wide each bar of the region is, side by side.
    fn click_bar_widths(&self) -> Vec<f32> {
        let Some(region) = self.click_region() else { return Vec::new() };
        let Some(pattern) = region.click_pattern() else { return Vec::new() };
        let tempo = self.click_tempo();
        let first = tempo.bar_at_secs(region.start).floor().max(0.0) as u32;
        let end = tempo.bar_at_secs(region.end()).ceil().max(first as f64 + 1.0) as u32;
        (first..end)
            .map(|bar| {
                let beats = tempo.signature_at_bar(bar).beats_per_bar;
                let (sub, levels) = pattern.bar_levels(bar, beats);
                (levels.len() as f32 * bar_cell(sub) + (beats as f32 - 1.0) * BEAT_GAP + 12.0).max(MIN_BAR_W)
            })
            .collect()
    }

    fn click_press(&mut self, p: Pos2, layout: &ClickLayout, now: f64, command: bool) {
        let Some(pattern) = self.click_region().and_then(|r| r.click_pattern().cloned()) else {
            return self.press_on(places::CLICK_REST);
        };
        let region_args = |pattern: &ClickPattern| json!({ "subdivision": pattern.subdivision, "sound": pattern.sound.name(), "accents": csv(&pattern.accents) });
        if let Some((sound, _)) = layout.sounds.iter().find(|(_, r)| r.contains(p)) {
            let changed = ClickPattern { sound: *sound, ..pattern.clone() };
            self.did(places::CLICK_SOUND, Kind::Click);
            return self.act("click.set_pattern", region_args(&changed));
        }
        if let Some((split, _)) = layout.splits.iter().find(|(_, r)| r.contains(p)) {
            // Accents written for another split would land on the wrong clicks.
            let accents = if *split == pattern.subdivision { pattern.accents.clone() } else { Vec::new() };
            let changed = ClickPattern { subdivision: *split, accents, ..pattern.clone() };
            self.did(places::CLICK_SPLIT, Kind::Click);
            return self.act("click.set_pattern", region_args(&changed));
        }
        let Some(bar) = layout.bars.iter().find(|b| b.rect.intersect(layout.strip).contains(p)) else {
            return self.press_on(places::CLICK_REST);
        };
        let at_bar = bar.bar + 1;
        if bar.head.contains(p) {
            self.press_on(places::CLICK_BAR_NUMBER);
            if self.click.head_click.second(bar.bar, now) {
                self.does(Kind::Double);
                self.act("click.reset_bar", json!({ "at_bar": at_bar }));
            } else {
                let secs = self.click_tempo().bar_start_secs(bar.bar);
                self.does(Kind::Click);
                self.act("cursor.set", json!({ "seconds": secs }));
            }
            return;
        }
        if let Some((split, _)) = bar.splits.iter().find(|(_, r)| r.contains(p)) {
            self.did(places::CLICK_BAR_SPLIT, Kind::Click);
            return self.act("click.set_bar", json!({ "at_bar": at_bar, "subdivision": split }));
        }
        if bar.cells.iter().any(|c| c.contains(p)) {
            let paint = Paint { bar: bar.bar, sub: bar.sub, levels: bar.levels.clone() };
            self.did(places::CLICK_CELL, Kind::Click);
            return self.click_paint(p, layout, paint, command);
        }
        self.press_on(places::CLICK_REST);
    }

    /// Sets the level of the click under the pointer in the bar being painted, and shows
    /// the whole drag so far as one previewed step.
    fn click_paint(&mut self, p: Pos2, layout: &ClickLayout, mut paint: Paint, exact: bool) {
        let Some(bar) = layout.bar(paint.bar) else { return };
        let Some(n) = bar.cells.iter().position(|c| c.left() <= p.x && p.x < c.right()) else {
            self.click.paint = Some(paint);
            return;
        };
        let cell = bar.cells[n];
        let level = level_at((cell.bottom() - p.y) / cell.height(), exact);
        let first = self.click.paint.is_none();
        if !first && paint.levels.get(n) == Some(&level) {
            return;
        }
        if let Some(l) = paint.levels.get_mut(n) {
            *l = level;
        }
        let args = json!({ "at_bar": paint.bar + 1, "subdivision": paint.sub, "levels": csv(&paint.levels) });
        if let Err(e) = self.session.preview("click.set_bar", args) {
            self.message = e.to_string();
            self.session.cancel_preview();
            return;
        }
        self.click.paint = Some(paint);
    }

    fn draw_click(&self, painter: &Painter, layout: &ClickLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        let zone = layout.zone;
        panel::draw_ground(painter, t, zone, self.zone.grip.held());
        let line = panel::line(zone);
        panel::draw_line_ground(painter, t, zone, line);
        panel::draw_line_ends(
            painter,
            t,
            layout.close,
            hover,
            self.out.of(Lower::Editor).is_some(),
            self.cross_shown(Lower::Editor),
        );
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);
        let top = line.center().y;
        let left = line.left();
        let Some(region) = self.click_region() else { return };
        let Some(pattern) = region.click_pattern() else { return };
        let tempo = self.click_tempo();
        let first = tempo.bar_at_secs(region.start).floor().max(0.0) as u32 + 1;
        let last = tempo.bar_at_secs(region.end()).ceil().max(first as f64) as u32;
        // What it is, as the Editor says it of a MIDI item: the region's name or track's, and its bars.
        let track = self.session.project().item(region.id).map(|p| p.track.props.name.clone());
        let name = region.name.clone().or(track).unwrap_or_else(|| "Click".into());
        let what = format!("{name} · bars {first}–{last}");
        let room = layout.sounds.first().map_or(layout.window.left(), |(_, r)| r.left() - 40.0) - left;
        if room > 20.0 {
            let galley = crate::scroll::fitted(painter, &what, body.clone(), t.text, room);
            painter.galley(pos2(left, top - galley.size().y * 0.5), galley, t.text);
        }
        if let Some((_, r)) = layout.sounds.first() {
            painter.text(pos2(r.left() - 6.0, r.center().y), Align2::RIGHT_CENTER, "Sound", small.clone(), t.dim);
        }
        let grouped =
            |r: Rect, text: &str, on: bool| crate::kit::button::grouped(painter, t, r, text, crate::kit::State::Rest, on);
        if let (Some((_, first)), Some((_, last))) = (layout.sounds.first(), layout.sounds.last()) {
            crate::kit::button::group(painter, t, *first, *last);
        }
        for (sound, r) in &layout.sounds {
            grouped(*r, sound.name(), pattern.sound == *sound);
        }
        if let Some((_, r)) = layout.splits.first() {
            painter.text(pos2(r.left() - 6.0, r.center().y), Align2::RIGHT_CENTER, "Per beat", small.clone(), t.dim);
        }
        if let (Some((_, first)), Some((_, last))) = (layout.splits.first(), layout.splits.last()) {
            crate::kit::button::group(painter, t, *first, *last);
        }
        for (split, r) in &layout.splits {
            grouped(*r, &split.to_string(), pattern.subdivision == *split);
        }
        if let Some((_, r)) = layout.splits.last() {
            let hint = "Drag in a bar to set its clicks (⌘ any level) · double-click its number for the region's";
            let end = layout.window.left() - 10.0;
            let room = end - r.right() - 16.0;
            if room > 120.0 {
                // Placed by its own width from the line's end: cut with "…", never by its buttons.
                let galley = crate::scroll::fitted(painter, hint, small.clone(), t.faint, room);
                let at = pos2(end - galley.size().x, r.center().y - galley.size().y * 0.5);
                painter.galley(at, galley, t.faint);
            }
        }
        // How far along the bars are, when they do not all fit.
        let spans = Spans::stacked(self.click_bar_widths(), 0.0, BAR_GAP);
        let s = layout.strip;
        let bar = Rect::from_min_max(pos2(s.left() + 4.0, s.bottom() + 3.0), pos2(s.right() - 4.0, s.bottom() + 5.0));
        crate::scroll::draw_bar(painter, t, bar, s.width(), spans.total, self.click.scroll);

        let strip = crate::scroll::view(painter, layout.strip, crate::scroll::Axis::Across);
        let cursor_bar = tempo.bar_at_secs(self.cursor()).floor().max(0.0) as u32;
        for bar in &layout.bars {
            let here = bar.bar == cursor_bar;
            strip.rect_filled(bar.rect, 4.0, if here { t.line } else { t.strip });
            if bar.own {
                strip.rect_stroke(bar.rect, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            }
            let number = (bar.bar + 1).to_string();
            let ink = if bar.own { t.accent } else { t.text };
            let at = pos2(bar.head.left() + 7.0, bar.head.center().y + 1.0);
            strip.text(at, Align2::LEFT_CENTER, number, body.clone(), ink);
            if let Some(signature) = &bar.signature {
                let at = pos2(bar.head.right() - 7.0, bar.head.center().y + 1.0);
                strip.text(at, Align2::RIGHT_CENTER, signature, small.clone(), t.dim);
            }
            // The clicks: a column each, as tall as it is loud; an accent in the accent.
            for (n, (cell, level)) in bar.cells.iter().zip(&bar.levels).enumerate() {
                let column = cell.shrink2(vec2(1.0, 0.0));
                strip.rect_filled(column, 1.5, t.groove);
                if *level <= 0.0 {
                    let dot = Rect::from_center_size(pos2(column.center().x, column.bottom() - 3.0), vec2(3.0, 3.0));
                    strip.rect_filled(dot, 1.5, t.faint);
                    continue;
                }
                let h = (column.height() * *level as f32).max(2.0);
                let fill = Rect::from_min_max(pos2(column.left(), column.bottom() - h), column.max);
                let ink = match *level >= 1.0 {
                    true => t.accent,
                    false => tint_of(t.text, if (n as u32).is_multiple_of(bar.sub) { 0.75 } else { 0.5 }),
                };
                strip.rect_filled(fill, 1.5, ink);
            }
            for (split, r) in &bar.splits {
                crate::kit::button::count(&strip, t, *r, &split.to_string(), bar.sub == *split);
            }
        }
    }
}

/// How wide a click is drawn in a bar split `sub` ways.
fn bar_cell(sub: u32) -> f32 {
    match sub {
        1..=4 => 12.0,
        5..=8 => 8.0,
        _ => 5.0,
    }
}

/// `colour` at `strength`, over nothing: for ink on the panel's own colours.
fn tint_of(colour: Color32, strength: f32) -> Color32 {
    colour.gamma_multiply(strength)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_snaps_to_the_four_levels_unless_exact() {
        assert_eq!(level_at(0.95, false), 1.0);
        assert_eq!(level_at(0.7, false), 0.6);
        assert_eq!(level_at(0.4, false), 0.3);
        assert_eq!(level_at(0.1, false), 0.0);
        assert_eq!(level_at(0.42, true), 0.4);
        assert_eq!(level_at(1.4, true), 1.0);
    }
}
