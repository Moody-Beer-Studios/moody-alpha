//! Drawing the Editor. Nothing here changes any state. Text is placed only where it fits
//! whole: what would cross an edge is cut with "…" or left out (DESIGN §3).

use super::press::EdPress;
use super::{EditorLayout, Target};
use crate::app::App;
use crate::kit::State;
use crate::panel;
use crate::theme::{Theme, tint};
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// How strong the finest grid line drawn is, of a beat line's; the levels between the beat
/// and it are spread evenly between the two, and how far apart lines must be to be drawn,
/// points.
const FAINTEST: f32 = 0.3;
const MIN_APART: f64 = 4.0;
/// How much stronger the Editor draws the theme's bar and beat lines than the timeline does:
/// on the narrow rows of a piano roll or a drum grid the timeline's faint lines are lost.
const BAR_INK: f32 = 2.5;
const BEAT_INK: f32 = 3.0;

/// `c` with its opacity times `k`.
fn stronger(c: Color32, k: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * k).round().min(255.0) as u8)
}

/// How deep a grid line `k` beats into a bar of `len` beats lies, so that it is drawn fainter
/// the deeper it is: 0 the bar line, then the halves of the bar that fall on beats (a half
/// bar in 4/4), then the beat (returned as the second number), then halves of the beat. A
/// step of a tuplet, on none of these, is one deeper than the finest straight step.
pub(super) fn grid_depth(k: f64, len: f64, beat: f64) -> (u32, u32) {
    let on = |unit: f64| ((k / unit) - (k / unit).round()).abs() < 1e-6;
    let whole = |x: f64| (x - x.round()).abs() < 1e-6;
    if on(len) {
        return (0, 0);
    }
    let (mut depth, mut unit) = (0, len);
    let mut found = None;
    while unit / 2.0 >= beat - 1e-9 && whole(unit / 2.0 / beat) {
        unit /= 2.0;
        depth += 1;
        if found.is_none() && on(unit) {
            found = Some(depth);
        }
    }
    if unit > beat + 1e-9 {
        unit = beat;
        depth += 1;
        if found.is_none() && on(unit) {
            found = Some(depth);
        }
    }
    let beat_depth = depth;
    for _ in 0..6 {
        if found.is_some() {
            break;
        }
        unit /= 2.0;
        depth += 1;
        if on(unit) {
            found = Some(depth);
        }
    }
    (found.unwrap_or(depth + 1), beat_depth)
}

/// The ink of a grid line `depth` deep, the beat `beat` deep and the finest line drawn
/// `finest` deep: from the bar's to the beat's above the beat, from the beat's to
/// `FAINTEST` of it below.
fn grid_ink(bar: Color32, beat: Color32, depth: u32, beat_depth: u32, finest: u32) -> Color32 {
    let [r, g, b, a0] = bar.to_srgba_unmultiplied().map(f32::from);
    let a1 = beat.to_srgba_unmultiplied()[3] as f32;
    let a = if depth == 0 {
        a0
    } else if depth <= beat_depth {
        a1 + (a0 - a1) * (beat_depth - depth) as f32 / beat_depth as f32
    } else {
        let below = (depth - beat_depth) as f32 / finest.saturating_sub(beat_depth).max(1) as f32;
        a1 * (1.0 - (1.0 - FAINTEST) * below.min(1.0))
    };
    Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, a.round() as u8)
}

/// `text` at `at` (placed by `align`) when it fits wholly inside `room`; else nothing.
pub(super) fn text_in(painter: &Painter, room: Rect, at: Pos2, align: Align2, text: &str, font: FontId, ink: Color32) {
    let galley = painter.layout_no_wrap(text.to_string(), font, ink);
    let rect = align.anchor_size(at, galley.size());
    if room.contains_rect(rect) {
        painter.galley(rect.min, galley, ink);
    }
}

/// The ink of a note played at `vel`: the accent, fainter the softer it is played; one
/// outside the key has the colour of a warning.
fn note_ink(t: &Theme, vel: u8, in_key: bool) -> Color32 {
    let a = if in_key { t.accent } else { t.armed };
    tint([a.r(), a.g(), a.b()], 0.3 + 0.7 * vel as f32 / 127.0, t.lane)
}

/// The diamond of a hit of the drum grid in `r`: taller the harder it is played.
fn hit_points(r: Rect, vel: u8) -> Vec<Pos2> {
    let c = pos2(r.left() + r.width() * 0.5, r.center().y);
    let half = vec2(r.width() * 0.5, r.height() * 0.5 * (0.55 + 0.45 * vel as f32 / 127.0));
    vec![pos2(c.x, c.y - half.y), pos2(c.x + half.x, c.y), pos2(c.x, c.y + half.y), pos2(c.x - half.x, c.y)]
}

/// How much of its ink a muted note keeps.
const MUTED: f32 = 0.35;
/// How much of its ink a velocity bar keeps while other notes are selected and its is not.
const UNSELECTED: f32 = 0.45;
/// How much of its ink a ghost keeps, a note of a neighbouring item: less than a muted note.
const GHOST: f32 = 0.2;
/// How much of the shade outside the item a neighbouring item's span keeps: half.
const NEIGHBOUR_SHADE: f32 = 0.3;
/// How much of the dim ink a note of a channel not shown keeps.
const CHANNEL_GHOST: f32 = 0.35;

impl App {
    pub(super) fn draw_editor(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        let zone = layout.zone;
        panel::draw_ground(painter, t, zone, self.zone.grip.held());
        let inner = panel::inner(zone);
        let head = panel::line(zone);
        panel::draw_line_ground(painter, t, zone, head);
        let head_y = head.center().y;
        let body = FontId::proportional(11.0);
        panel::draw_line_ends(
            painter,
            t,
            layout.close,
            hover,
            self.out.of(crate::panel::Lower::Editor).is_some(),
            self.cross_shown(crate::panel::Lower::Editor),
        );
        let Some(id) = layout.item else {
            let hint = match self.editor_target() {
                Target::Other => "The Editor edits MIDI and audio items and click regions: the selected item is none",
                _ => "Select an item to edit it, or double-click one",
            };
            // Nothing to show: the line says what to do.
            let galley = crate::scroll::fitted(painter, hint, body, t.dim, layout.window.left() - 8.0 - inner.left());
            painter.galley(pos2(inner.left(), head_y - galley.size().y * 0.5), galley, t.dim);
            return;
        };
        if layout.audio.is_some() {
            return self.draw_wave_editor(painter, layout, hover);
        }
        let Some(placed) = self.session.project().item(id) else { return };
        let item = placed.item.clone();
        // What it is: the item's name and track, and the drum map when one is missing.
        let name = item.name.clone().unwrap_or_else(|| placed.track.props.name.clone());
        let mut what = match &layout.drums {
            true => format!("{name} · drum grid"),
            false => format!("{name} · piano roll"),
        };
        if let Some((label, true)) = self.map_label(id) {
            what = format!("{what} · {label}");
        }
        // A muted item plays none of its notes: said here, where they are drawn and edited.
        let ink = if item.mute { t.text } else { t.dim };
        if item.mute {
            what = format!("{what} · muted: M unmutes");
        }
        let first = [layout.follow_view, layout.piano, layout.grid]
            .into_iter()
            .flatten()
            .next()
            .map_or(inner.right(), |r| r.left() - 8.0);
        let room = first.min(layout.window.left() - 8.0) - inner.left();
        if room > 20.0 {
            let galley = crate::scroll::fitted(painter, what, body.clone(), ink, room);
            painter.galley(pos2(inner.left(), head_y - galley.size().y * 0.5), galley, ink);
        }
        let current = self.editor.maps.of_track(placed.track).map(|m| m.name.clone());
        let button = |r: Rect, text: &str, on: bool| crate::kit::button::text(painter, t, r, text, State::hovered(r, hover), on);
        let grouped =
            |r: Rect, text: &str, on: bool| crate::kit::button::grouped(painter, t, r, text, State::hovered(r, hover), on);
        if let (Some(piano), Some(grid)) = (layout.piano, layout.grid) {
            // A part that follows has its Follow view first in the same group.
            crate::kit::button::group(painter, t, layout.follow_view.unwrap_or(piano), grid);
            if let Some(follow) = layout.follow_view {
                grouped(follow, "Follow", false);
            }
            grouped(piano, "Piano roll", !layout.drums);
            grouped(grid, "Drum grid", layout.drums);
        }
        if let (Some(r), Some(map)) = (layout.map_button, &current) {
            button(r, &format!("{map} ▾"), false);
        }
        if let Some(r) = layout.key_button {
            let label = layout.key.map_or("Key: none".to_string(), |k| format!("Key: {}", k.name()));
            button(r, &label, layout.key.is_some());
        }
        if let Some(r) = layout.channel_button {
            button(r, &self.channel_text(id), layout.channel.is_some());
        }
        if let Some(r) = layout.grid_choice {
            button(r, &format!("Grid: {}", self.editor_grid_text()), self.editor.grid.chosen());
        }
        if let Some(r) = layout.quantize {
            button(r, "Quantize", false);
        }
        if let (Some((_, first)), Some((_, last))) = (layout.strengths.first(), layout.strengths.last()) {
            crate::kit::button::group(painter, t, *first, *last);
        }
        for (s, r) in &layout.strengths {
            grouped(*r, &format!("{s}%"), self.editor.strength == *s);
        }
        if let Some(r) = layout.step {
            button(r, "Step", self.stepping());
        }
        if let Some(r) = layout.trackpad_button {
            button(r, "Trackpad", self.editor.trackpad.on);
        }
        if let (Some(play), Some(set)) = (layout.trackpad_play, layout.trackpad_set) {
            crate::kit::button::group(painter, t, play, set);
            grouped(play, "Fingers play", !self.editor.trackpad.setting);
            grouped(set, if layout.drums { "Set pads" } else { "Pointer" }, self.editor.trackpad.setting);
        }
        self.draw_trackpad(painter, layout, hover);

        self.draw_editor_ruler(painter, layout);
        self.draw_item_ends(painter, layout, &item, hover);
        self.draw_editor_rows(painter, layout, &item);
        self.draw_editor_notes(painter, layout, &item);
        // Where a dragged drum's row will go: a line between the names and across the grid.
        if let EdPress::DrumRow { pitch, moved: true, to: Some(to), .. } = self.editor.press {
            let from = layout.rows.iter().position(|r| r.pitch == pitch).map(|n| n as f32 + layout.top.floor());
            let below = from.is_some_and(|from| to as f32 > from);
            let y = layout.notes.top() + (to as f32 + if below { 1.0 } else { 0.0 } - layout.top) * layout.row_h;
            if (layout.notes.top()..=layout.notes.bottom()).contains(&y) {
                let line = [pos2(layout.keys.left(), y), pos2(layout.notes.right(), y)];
                painter.line_segment(line, Stroke::new(2.0, t.accent));
            }
        }
        // A stretch's anchor: the end of the selection that stays.
        if let Some(x) = self.editor.anchor.map(|at| layout.x_of(at).round()).filter(|x| layout.notes.x_range().contains(*x)) {
            painter.line_segment([pos2(x, layout.notes.top()), pos2(x, layout.notes.bottom())], Stroke::new(1.0, t.text));
        }
        for lane in &layout.lanes {
            self.draw_editor_lane(painter, layout, lane, &item);
        }
        // The playhead, through the ruler, the notes and the velocity lane.
        let x = layout.x_of(self.cursor()).round();
        if x >= layout.notes.left() && x <= layout.notes.right() {
            let stroke = Stroke::new(1.0, t.accent);
            painter.line_segment([pos2(x, layout.ruler.top()), pos2(x, layout.notes.bottom())], stroke);
            for lane in &layout.lanes {
                painter.line_segment([pos2(x, lane.rect.top()), pos2(x, lane.rect.bottom())], stroke);
            }
        }
        self.draw_drag_label(painter, layout, hover);
        self.draw_value_typing(painter, layout);
        self.draw_name_typing(painter, layout);
        self.draw_key_menu(painter, layout, hover);
        // A band over the notes, or over the controller lane it started in, held to that place.
        let within = match self.editor.press {
            EdPress::Band { at, moved: true, .. } => Some((at, layout.notes)),
            EdPress::ControlBand { lane, at, moved: true, .. } => layout.lanes.get(lane).map(|l| (at, l.rect)),
            _ => None,
        };
        if let (Some((at, room)), Some(p)) = (within, hover) {
            let band = Rect::from_two_pos(at, p).intersect(room);
            painter.rect_filled(band, 0.0, t.accent.gamma_multiply(0.12));
            painter.rect_stroke(band, 0.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
    }

    /// What a drag says, by the pointer and inside the notes.
    pub(super) fn draw_drag_label(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let t = &self.theme;
        let (Some(label), Some(p)) = (&self.editor.label, hover) else { return };
        pointer_label(painter, t, layout.notes, p, label);
    }

    /// The key's chooser: what is set is lit.
    fn draw_key_menu(&self, painter: &Painter, layout: &EditorLayout, hover: Option<Pos2>) {
        let Some(menu) = &layout.key_menu else { return };
        let t = &self.theme;
        let button = |r: Rect, text: &str, on: bool| crate::kit::button::text(painter, t, r, text, State::hovered(r, hover), on);
        crate::kit::menu::frame(painter, t, menu.frame);
        button(menu.none, "No key", layout.key.is_none());
        for (root, r) in &menu.roots {
            let on = layout.key.is_some_and(|k| k.root == *root);
            button(*r, moody_model::Key::root_name(*root), on);
        }
        for (scale, r) in &menu.scales {
            button(*r, scale.name(), layout.key.is_some_and(|k| k.scale == *scale));
        }
    }

    /// Bars numbered and beats ticked along the ruler, on the project's tempo.
    pub(super) fn draw_editor_ruler(&self, painter: &Painter, layout: &EditorLayout) {
        let t = &self.theme;
        let ruler = layout.ruler;
        painter.rect_filled(ruler, 0.0, t.panel);
        let clip = painter.with_clip_rect(ruler);
        let tempo = self.tempo();
        let (from, to) = (layout.time_at(ruler.left()).max(0.0), layout.time_at(ruler.right()));
        let first = tempo.bar_at_secs(from).floor().max(0.0) as u32;
        let bar = tempo.bar_start_secs(first + 1) - tempo.bar_start_secs(first);
        let mut step = 1;
        while step as f64 * bar * layout.pps < 40.0 {
            step *= 2;
        }
        let font = FontId::monospace(9.0);
        let mut n = first / step * step;
        while tempo.bar_start_secs(n) < to {
            let x = layout.x_of(tempo.bar_start_secs(n)).round();
            clip.line_segment([pos2(x, ruler.top()), pos2(x, ruler.bottom())], Stroke::new(1.0, t.bar_line));
            text_in(
                &clip,
                ruler,
                pos2(x + 3.0, ruler.center().y),
                Align2::LEFT_CENTER,
                &(n + 1).to_string(),
                font.clone(),
                t.dim,
            );
            n += step;
        }
        // Beats, when they are far enough apart.
        let beat = 60.0 / tempo.bpm_at(tempo.beat_at(from));
        if beat * layout.pps >= 10.0 {
            let mut b = tempo.beat_at(from).floor();
            while tempo.secs_at(b) < to {
                let x = layout.x_of(tempo.secs_at(b)).round();
                clip.line_segment([pos2(x, ruler.bottom() - 4.0), pos2(x, ruler.bottom())], Stroke::new(1.0, t.faint));
                b += 1.0;
            }
        }
    }

    /// The item's ends in the ruler, where they are taken to trim it: a line with a tab
    /// that points into the item, lit while the pointer is on it or it is dragged.
    pub(super) fn draw_item_ends(&self, painter: &Painter, layout: &EditorLayout, item: &moody_model::Item, hover: Option<Pos2>) {
        let t = &self.theme;
        let ruler = layout.ruler;
        let clip = painter.with_clip_rect(ruler);
        let held = match self.editor.press {
            EdPress::ItemEnd { right, .. } => Some(right),
            EdPress::None => hover.and_then(|p| self.item_end_at(layout, item, p)),
            _ => None,
        };
        for (right, at) in [(false, item.start), (true, item.end())] {
            let x = layout.x_of(at).round();
            let ink = if held == Some(right) { t.text } else { t.dim };
            clip.line_segment([pos2(x, ruler.top()), pos2(x, ruler.bottom())], Stroke::new(1.0, ink));
            let into = if right { -5.0 } else { 5.0 };
            let tab = vec![pos2(x, ruler.top()), pos2(x + into, ruler.top()), pos2(x, ruler.top() + 7.0)];
            clip.add(Shape::convex_polygon(tab, ink, Stroke::NONE));
        }
    }

    /// The keyboard or the drums' names, and the rows' grounds across the notes, with the
    /// grid of bars and of the snap.
    pub(super) fn draw_editor_rows(&self, painter: &Painter, layout: &EditorLayout, item: &moody_model::Item) {
        let t = &self.theme;
        let notes = layout.notes;
        let label = FontId::proportional(if layout.drums { 10.0 } else { 9.0 });
        // Both scroll down with the rows, and cut those at their edges.
        let keys = crate::scroll::view(painter, layout.keys, crate::scroll::Axis::Down);
        let lanes = crate::scroll::view(painter, notes, crate::scroll::Axis::Down);
        lanes.rect_filled(notes, 0.0, t.bg);
        let (white, black) = (t.piano_white, t.piano_black);
        // The stretches of the notes' width by the key in force: none before the first.
        let mut spans: Vec<(f32, f32, Option<moody_model::Key>)> = vec![(notes.left(), notes.right(), None)];
        for (from, key) in &layout.key_changes {
            let x = layout.x_of(*from).clamp(notes.left(), notes.right());
            if let Some(last) = spans.last_mut() {
                last.1 = x;
            }
            spans.push((x, notes.right(), Some(*key)));
        }
        spans.retain(|(x0, x1, _)| x1 > x0);
        for (n, row) in layout.rows.iter().enumerate() {
            // With a key, the rows of its pitches are the light ones, whatever their keys:
            // each stretch of time by the key in force there.
            for (x0, x1, key) in &spans {
                let part = Rect::from_min_max(pos2(*x0, row.lane.top() + 0.5), pos2(*x1, row.lane.bottom() - 0.5));
                let dark = key.map_or(row.black, |key| !key.has(row.pitch));
                let ground = match (layout.drums, dark) {
                    (false, true) => t.bg,
                    (true, _) if n % 2 == 1 => t.bg,
                    // Lighter than without a key, so that in and out are told apart at a glance.
                    (false, false) if key.is_some() => tint([t.text.r(), t.text.g(), t.text.b()], 0.07, t.lane),
                    _ => t.lane,
                };
                lanes.rect_filled(part, 0.0, ground);
                if key.is_some_and(|key| key.is_root(row.pitch)) {
                    lanes.rect_filled(part, 0.0, t.accent.gamma_multiply(0.13));
                }
            }
            let root = layout.key.is_some_and(|key| key.is_root(row.pitch));
            if layout.drums {
                keys.rect_filled(row.key.shrink2(vec2(0.0, 0.5)), 0.0, if n % 2 == 1 { t.bg } else { t.lane });
                let galley = crate::scroll::fitted(painter, row.name.clone(), label.clone(), t.text, row.key.width() - 8.0);
                if galley.size().y <= row.key.height() + 1.0 {
                    keys.galley(pos2(row.key.left() + 4.0, row.key.center().y - galley.size().y * 0.5), galley, t.text);
                }
                continue;
            }
            let key =
                if row.black { Rect::from_min_max(row.key.min, pos2(row.key.right() - 14.0, row.key.max.y)) } else { row.key };
            if !row.black {
                keys.rect_filled(row.key, 0.0, white);
            } else {
                keys.rect_filled(row.key, 0.0, white);
                keys.rect_filled(key, 0.0, black);
            }
            // A line between white keys; at each C an octave line across the notes too.
            if row.pitch % 12 == 0 || row.pitch % 12 == 5 {
                keys.line_segment(
                    [pos2(row.key.left(), row.key.bottom()), pos2(row.key.right(), row.key.bottom())],
                    Stroke::new(1.0, black),
                );
            }
            if row.pitch % 12 == 0 {
                lanes.line_segment(
                    [pos2(notes.left(), row.lane.bottom()), pos2(notes.right(), row.lane.bottom())],
                    Stroke::new(1.0, stronger(t.bar_line, BAR_INK)),
                );
            }
            // Each C is named, and with a key its roots; its other pitches have a dot.
            let named = row.pitch % 12 == 0 || (root && !row.black);
            if named && row.key.height() >= 7.0 {
                let at = pos2(row.key.right() - 3.0, row.key.center().y);
                let ink = if root { t.piano_root } else { t.piano_ink };
                text_in(&keys, layout.keys, at, Align2::RIGHT_CENTER, &row.name, label.clone(), ink);
            } else if layout.key.is_some_and(|key| key.has(row.pitch)) {
                let r = (row.key.height() * 0.22).clamp(1.2, 2.5);
                keys.circle_filled(pos2(row.key.right() - 6.0, row.key.center().y), r, t.accent);
            }
        }
        // The grid: bar lines brightest, then half bars, beats, and each halving of the beat
        // fainter (`grid_depth`), so that the count reads at a glance; a tuplet's steps are
        // fainter still, so that a quintuplet grid reads as five between two beats. Steps under
        // 4 points apart are left out, beats too; the grid starts again at every bar line.
        let tempo = self.tempo();
        let (from, to) = (layout.time_at(notes.left()).max(0.0), layout.time_at(notes.right()));
        let grid = self.editor_grid();
        let mut bar = tempo.bar_at_secs(from).floor().max(0.0) as u32;
        let bottom = layout.rows.last().map_or(notes.bottom(), |r| r.lane.bottom()).min(notes.bottom());
        let (bar_ink, beat_ink) = (stronger(t.bar_line, BAR_INK), stronger(t.beat_line, BEAT_INK));
        while tempo.bar_start_secs(bar) < to {
            let signature = tempo.signature_at_bar(bar);
            let (start, len, beat) = (tempo.beat_of_bar(bar), signature.bar_beats(), 4.0 / signature.beat_unit as f64);
            let apart = |beats: f64| (layout.x_of(tempo.secs_at(start + beats)) - layout.x_of(tempo.secs_at(start))) as f64;
            let step = [grid, beat].into_iter().find(|s| *s < len && apart(*s) >= MIN_APART).unwrap_or(len);
            let finest = grid_depth(step, len, beat).0;
            let mut n = 0u32;
            loop {
                let k = n as f64 * step;
                if k >= len - 1e-9 {
                    break;
                }
                let (depth, beat_depth) = grid_depth(k, len, beat);
                let ink = grid_ink(bar_ink, beat_ink, depth, beat_depth, finest);
                let x = layout.x_of(tempo.secs_at(start + k)).round();
                if x >= notes.left() {
                    lanes.line_segment([pos2(x, notes.top()), pos2(x, bottom)], Stroke::new(1.0, ink));
                }
                n += 1;
            }
            bar += 1;
        }
        // What is outside the item is shaded, and its edges are lines. A neighbouring item's
        // span, where a draw goes over to it (#editor-neighbours), half as much, its edges
        // fainter lines and its name, if it has one, dim at its top.
        let (x0, x1) = (layout.x_of(item.start), layout.x_of(item.end()));
        let (shade, half) = (t.bg.gamma_multiply(0.6), t.bg.gamma_multiply(NEIGHBOUR_SHADE));
        let mut spans: Vec<(f32, f32)> = self
            .editor_neighbours(item.id)
            .iter()
            .map(|o| (layout.x_of(o.start).max(notes.left()), layout.x_of(o.end()).min(notes.right())))
            .filter(|(a, b)| b > a)
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let fill = |from: f32, to: f32| {
            // The gaps between the neighbours in [from, to] get the full shade, the neighbours half.
            let mut x = from;
            for &(a, b) in &spans {
                let (a, b) = (a.max(from), b.min(to));
                if b <= a || b <= x {
                    continue;
                }
                if a > x {
                    lanes.rect_filled(Rect::from_min_max(pos2(x, notes.top()), pos2(a, bottom)), 0.0, shade);
                }
                lanes.rect_filled(Rect::from_min_max(pos2(a.max(x), notes.top()), pos2(b, bottom)), 0.0, half);
                x = b;
            }
            if to > x {
                lanes.rect_filled(Rect::from_min_max(pos2(x, notes.top()), pos2(to, bottom)), 0.0, shade);
            }
        };
        if x0 > notes.left() {
            fill(notes.left(), x0.min(notes.right()));
        }
        if x1 < notes.right() {
            fill(x1.max(notes.left()), notes.right());
        }
        let font = FontId::proportional(10.0);
        for other in self.editor_neighbours(item.id) {
            let (a, b) = (layout.x_of(other.start), layout.x_of(other.end()));
            if b < notes.left() || a > notes.right() {
                continue;
            }
            for x in [a, b].into_iter().filter(|x| *x > notes.left() && *x < notes.right()) {
                lanes.line_segment([pos2(x.round(), notes.top()), pos2(x.round(), bottom)], Stroke::new(1.0, t.faint));
            }
            if let Some(name) = other.name.as_deref().filter(|n| !n.is_empty()) {
                let left = a.max(notes.left()) + 4.0;
                let width = b.min(notes.right()) - left - 4.0;
                if width > 12.0 {
                    let galley = crate::scroll::fitted(painter, name.to_string(), font.clone(), t.dim, width);
                    lanes.galley(pos2(left, notes.top() + 2.0), galley, t.dim);
                }
            }
        }
        for x in [x0, x1] {
            lanes.line_segment([pos2(x.round(), notes.top()), pos2(x.round(), bottom)], Stroke::new(1.0, t.dim));
        }
        // How far down the rows are, when they do not all fit.
        let bar = Rect::from_min_max(pos2(notes.right() - 3.0, notes.top()), pos2(notes.right() - 1.0, bottom));
        let total = layout.total_rows as f32 * layout.row_h;
        crate::scroll::draw_bar(painter, t, bar, notes.height(), total, layout.top * layout.row_h);
    }

    /// The notes: bars along their rows, or the drum grid's hits; those the item does not
    /// play (outside its window) faint, muted ones dimmed, the selected ones outlined.
    fn draw_editor_notes(&self, painter: &Painter, layout: &EditorLayout, item: &moody_model::Item) {
        let t = &self.theme;
        let clip = painter.with_clip_rect(layout.notes);
        let selection = &self.session.view().selection.notes;
        // The neighbours' notes first, under the item's own: no outline, nothing to take.
        for (_, r, vel) in &layout.ghosts {
            let ink = note_ink(t, *vel, true).gamma_multiply(GHOST);
            match layout.drums {
                true => _ = clip.add(Shape::convex_polygon(hit_points(*r, *vel), ink, Stroke::NONE)),
                false => _ = clip.rect_filled(*r, 2.0, ink),
            }
        }
        // The other channels' notes, grey and fainter still: nothing takes them but ⌥.
        for (_, r, _) in &layout.others {
            let ink = t.dim.gamma_multiply(CHANNEL_GHOST);
            match layout.drums {
                true => _ = clip.add(Shape::convex_polygon(hit_points(*r, 100), ink, Stroke::NONE)),
                false => _ = clip.rect_filled(*r, 2.0, ink),
            }
        }
        let shown = layout.channel;
        for p in self.placed_notes(item).into_iter().filter(|p| shown.is_none_or(|ch| p.note.ch == ch)) {
            let Some(r) = super::note_rect(layout, &p) else { continue };
            if !r.intersects(layout.notes) {
                continue;
            }
            let selected = p.heard && selection.contains(&(item.id, p.index));
            let in_key = layout.key_at(p.on).is_none_or(|key| key.has(p.note.pitch));
            let ink = if p.heard || p.picked { note_ink(t, p.note.vel, in_key) } else { t.faint.gamma_multiply(0.5) };
            // Quiet, as a muted item is in the timeline; a muted note in the same way.
            let ink = if item.mute || p.note.mute { ink.gamma_multiply(MUTED) } else { ink };
            if layout.drums {
                let stroke = if selected { Stroke::new(1.5, t.text) } else { Stroke::NONE };
                clip.add(Shape::convex_polygon(hit_points(r, p.note.vel), ink, stroke));
                continue;
            }
            clip.rect_filled(r, 2.0, ink);
            if selected {
                clip.rect_stroke(r, 2.0, Stroke::new(1.5, t.text), StrokeKind::Inside);
            } else if p.heard {
                clip.rect_stroke(r, 2.0, Stroke::new(1.0, t.bg.gamma_multiply(0.6)), StrokeKind::Inside);
            }
        }
    }

    /// The field a lane's name is typed in, over the lanes and the playhead.
    fn draw_name_typing(&self, painter: &Painter, layout: &EditorLayout) {
        let Some(rename) = self.rename.as_ref() else { return };
        if let Some(field) = self.row_field(layout) {
            let at = pos2(field.left() + 3.0, field.center().y);
            return crate::kit::value::typing(painter, &self.theme, field, &rename.text, at, FontId::proportional(10.0));
        }
        let Some(lane) = rename.control.and_then(|kind| layout.lane_of(kind)) else { return };
        let field = lane.name_field();
        let at = pos2(field.left() + 3.0, field.center().y);
        crate::kit::value::typing(painter, &self.theme, field, &rename.text, at, FontId::proportional(10.0));
    }

    /// The lane's name, a menu: what it shows, the controller's number under it, and the
    /// menu's mark.
    fn draw_lane_name(&self, painter: &Painter, lane: &super::EditorLane) {
        let t = &self.theme;
        let label = lane.label;
        let font = FontId::proportional(10.0);
        // Its name being typed: the field is drawn over the lanes (`draw_name_typing`).
        if lane.control.kind.is_some() && self.rename.as_ref().is_some_and(|r| r.control == lane.control.kind) {
            return;
        }
        let (name, number) = match lane.control.kind {
            Some(_) => (lane.control.name.as_str(), lane.control.number.as_str()),
            None => ("Velocity", ""),
        };
        // The keys leave 42 points, the name all but 2 of them up to the lane's gap: a name
        // such as Mod wheel takes two lines, and one that would take more is cut.
        let width = label.width() - 2.0;
        let wrapped = painter.layout(name.to_string(), font.clone(), t.dim, width);
        // Wrapped at words only: a word wider than the room is cut instead of broken.
        let words_fit = name.split(' ').all(|w| painter.layout_no_wrap(w.to_string(), font.clone(), t.dim).size().x <= width);
        let galley = match wrapped.rows.len() <= 2 && words_fit {
            true => wrapped,
            false => crate::scroll::fitted(painter, name, font.clone(), t.dim, width),
        };
        let (name_h, line) = (galley.size().y, galley.rows.first().map_or(12.0, |r| r.height()));
        if name_h + line + 4.0 > label.height() {
            return;
        }
        painter.galley(pos2(label.left() + 2.0, label.top() + 2.0), galley, t.dim);
        let mark = painter.layout_no_wrap("▾".into(), font.clone(), t.dim);
        let mark_x = label.right() - mark.size().x - 2.0;
        let below = label.top() + 4.0 + name_h;
        painter.galley(pos2(mark_x, below), mark, t.dim);
        if !number.is_empty() {
            let galley = crate::scroll::fitted(painter, number, font, t.faint, mark_x - label.left() - 4.0);
            painter.galley(pos2(label.left() + 2.0, below), galley, t.faint);
        }
    }

    /// A lane under the notes: its name, and a controller's events or the velocity's bars,
    /// a bar a note, as tall as it is played hard.
    fn draw_editor_lane(&self, painter: &Painter, layout: &EditorLayout, laid: &super::EditorLane, item: &moody_model::Item) {
        let t = &self.theme;
        let lane = laid.rect;
        painter.rect_filled(lane, 2.0, t.groove);
        self.draw_lane_name(painter, laid);
        if laid.control.kind.is_some() {
            return self.draw_control_lane(painter, laid, item);
        }
        let clip = painter.with_clip_rect(lane);
        let selection = &self.session.view().selection.notes;
        let selected = |n: &usize| selection.contains(&(item.id, *n));
        let any = layout.bars.iter().any(|(n, _)| selected(n));
        // The layout has the selected bars last, so they are over those of the notes that
        // start with them (a chord, several hits on a beat); the others step back while
        // there is a selection.
        for (n, r) in &layout.bars {
            let chosen = selected(n);
            let note = item.midi().and_then(|m| m.clip.notes.get(*n));
            let ink = if chosen { t.accent } else { note_ink(t, note.map_or(100, |note| note.vel), true) };
            let ink = if any && !chosen { ink.gamma_multiply(UNSELECTED) } else { ink };
            let muted = note.is_some_and(|note| note.mute);
            let ink = if muted { ink.gamma_multiply(MUTED) } else { ink };
            clip.rect_filled(*r, 1.0, ink);
            if chosen {
                // A cap in the ink of a selected note's outline.
                let cap = Rect::from_center_size(pos2(r.center().x, r.top()), vec2(8.0, 3.0));
                clip.rect_filled(cap, 1.0, if muted { t.text.gamma_multiply(0.6) } else { t.text });
            } else {
                clip.circle_filled(pos2(r.center().x, r.top()), 2.0, ink);
            }
        }
    }
}

/// `label` beside the pointer at `p`, kept inside `room`: what a drag has made of it.
pub(crate) fn pointer_label(painter: &Painter, t: &crate::theme::Theme, room: Rect, p: Pos2, label: &str) {
    let small = FontId::proportional(10.0);
    let galley = crate::scroll::fitted(painter, label, small, t.text, room.width() - 8.0);
    let size = galley.size() + vec2(8.0, 4.0);
    let x = (p.x + 12.0).min(room.right() - size.x - 2.0).max(room.left() + 2.0);
    let y = (p.y - size.y - 6.0).max(room.top() + 2.0).min(room.bottom() - size.y - 2.0);
    let back = Rect::from_min_size(pos2(x, y), size);
    painter.rect_filled(back, 3.0, t.panel);
    painter.rect_stroke(back, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    painter.galley(back.min + vec2(4.0, 2.0), galley, t.text);
}

#[cfg(test)]
mod tests {
    use super::grid_depth;

    #[test]
    fn grid_lines_are_deeper_the_finer_the_step_they_start() {
        // 4/4 in quarters: bar, half bar, beat, eighth, sixteenth.
        let d = |k| grid_depth(k, 4.0, 1.0);
        assert_eq!([d(0.0), d(2.0), d(1.0), d(0.5), d(0.25)], [(0, 0), (1, 2), (2, 2), (3, 2), (4, 2)]);
        // 3/4 has no half bar: the beat comes straight after the bar.
        assert_eq!([grid_depth(1.0, 3.0, 1.0), grid_depth(1.5, 3.0, 1.0)], [(1, 1), (2, 1)]);
        // A quintuplet's step lies on no halving: deeper than the finest.
        assert!(grid_depth(0.2, 4.0, 1.0).0 > grid_depth(1.0 / 64.0, 4.0, 1.0).0);
    }
}
