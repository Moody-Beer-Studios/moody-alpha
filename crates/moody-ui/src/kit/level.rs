//! The level block (the Proposal of `docs/design/track-controls`): a track's meter and its
//! volume in one box at the right end of its header. Inside it a rail a channel, one for a
//! mono track and two for a stereo one, left above right: the fill is that channel's level
//! now and a line holds its loudest of the last seconds. The white bar is the fader, where
//! the volume stands, and the mark at the block's end stays lit once the track has clipped.
//! Under 20 points wide it is its thin form: a meter the row's height, the rails upright
//! side by side. A block of a list (`Rails::Band`) has no rails: a band in its middle and
//! the two triangles for its handle.
//!
//! As built, in a track's header (`timeline/header.rs`): the layout gives it one of the
//! three widths, a drag sets the volume with `dragged` (sideways on the block, up and down
//! on the thin form), and a press on `clip_mark` clears the mark.

use super::state::State;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// The block's height, and its widths: from a header of 300 points, from 236, and the thin
/// meter below that.
pub(crate) const H: f32 = 16.0;
pub(crate) const WIDE: f32 = 64.0;
pub(crate) const MID: f32 = 40.0;
pub(crate) const THIN: f32 = 10.0;
/// Under this width the block is drawn upright.
const UPRIGHT_UNDER: f32 = 20.0;
const R: f32 = 3.0;
/// The clip mark: the last points of the block, or the first of the thin form.
const CLIP_W: f32 = 4.0;
const CLIP_H: f32 = 3.0;
/// A rail's height alone, and of two with their gap; upright, their widths.
const RAIL: f32 = 6.0;
const RAIL_OF_TWO: f32 = 4.0;
const RAIL_GAP: f32 = 2.0;
const RAIL_UP: f32 = 5.0;
const RAIL_UP_OF_TWO: f32 = 3.0;
/// The fader's bar: 3 wide and 1 inside the block, or 2 high across the thin form.
const BAR: f32 = 3.0;
const BAR_THIN: f32 = 2.0;
/// A list's block: the triangles of its handle (half their width, and how far they reach
/// in), how much is left of them at rest and of the band's colours.
const HANDLE: f32 = 4.0;
const HANDLE_REST: f32 = 0.7;
const BAND: f32 = 0.8;
/// The least a drag takes from the foot of the law to its top: a narrow block is not twitchy.
pub(crate) const LEAST_SPAN: f32 = 60.0;
pub(crate) const LEAST_RISE: f32 = 30.0;
pub(crate) const VALUE_FONT: f32 = 10.0;
/// The value's line under the block.
pub(crate) const VALUE_H: f32 = 12.0;

/// Where a level stands along the block, dB against 0 to 1: the page's law, which gives
/// the top 24 dB nearly half the travel, where levels are set.
const LAW: [(f64, f64); 10] = [
    (-150.0, 0.0),
    (-60.0, 0.04),
    (-48.0, 0.1),
    (-36.0, 0.2),
    (-24.0, 0.34),
    (-12.0, 0.54),
    (-6.0, 0.66),
    (0.0, 0.78),
    (6.0, 0.9),
    (12.0, 1.0),
];

/// How far along the block `db` is, from 0 to 1.
pub(crate) fn pos(db: f64) -> f64 {
    for pair in LAW.windows(2) {
        let ((a, pa), (b, pb)) = (pair[0], pair[1]);
        if db <= b {
            return (pa + (pb - pa) * (db - a) / (b - a)).max(0.0);
        }
    }
    1.0
}

/// The level at `pos` along the block.
pub(crate) fn db_at(pos: f64) -> f64 {
    let pos = pos.clamp(0.0, 1.0);
    for pair in LAW.windows(2) {
        let ((a, pa), (b, pb)) = (pair[0], pair[1]);
        if pos <= pb {
            return a + (b - a) * (pos - pa) / (pb - pa);
        }
    }
    LAW[LAW.len() - 1].0
}

/// The volume a drag has come to: begun at `orig`, gone `along` points (what ⇧ made of
/// them) of the `span` the whole law takes, to a tenth of a dB. Back where it began is
/// `orig` itself.
pub(crate) fn dragged(orig: f64, along: f32, span: f32) -> f64 {
    if along == 0.0 {
        return orig;
    }
    (db_at(pos(orig) + (along / span) as f64) * 10.0).round() / 10.0
}

/// The volume as the header writes it under the block.
pub(crate) fn value_text(db: f64) -> String {
    format!("{} dB", crate::mixer::db_text(db))
}

/// What a block has inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rails {
    /// A mono track's one rail.
    One,
    /// A stereo track's two, left above right.
    Two,
    /// A list's block: a band in the middle, no rail under it.
    Band,
}

impl Rails {
    pub(crate) fn of(stereo: bool) -> Self {
        if stereo { Rails::Two } else { Rails::One }
    }

    fn count(self) -> usize {
        if self == Rails::Two { 2 } else { 1 }
    }
}

/// What a block shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Level {
    /// Each channel's level now and its loudest of the last seconds, in dB; `meter::FLOOR`
    /// is silence. One rail shows the louder of the two.
    pub now: [f32; 2],
    pub hold: [f32; 2],
    pub rails: Rails,
    /// The track has clipped since the mark was last cleared.
    pub clip: bool,
    /// Where the volume stands, in dB.
    pub volume: f64,
}

impl Level {
    /// What `rail` of the block shows: its level and its hold, along the law.
    fn channel(&self, rail: usize) -> (f32, f32) {
        let of = |db: [f32; 2]| meter_pos(if self.rails == Rails::Two { db[rail] } else { db[0].max(db[1]) });
        (of(self.now), of(self.hold))
    }
}

fn upright(rect: Rect) -> bool {
    rect.width() < UPRIGHT_UNDER
}

/// Where the clip mark is in a block's `rect`, drawn and pressed.
pub(crate) fn clip_mark(rect: Rect) -> Rect {
    match upright(rect) {
        true => Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(rect.width() - 2.0, CLIP_H)),
        false => Rect::from_min_max(pos2(rect.right() - CLIP_W, rect.top()), rect.max),
    }
}

/// Where the rails of a block in `rect` are, the left channel's first: across the block to
/// where the clip mark begins, in the middle of its height; in the thin form upright side
/// by side, under the clip mark. The second is none unless there are two.
pub(crate) fn rails(rect: Rect, rails: Rails) -> [Option<Rect>; 2] {
    let two = rails == Rails::Two;
    if upright(rect) {
        let inner = rect.shrink(1.0);
        let (top, bottom) = (inner.top() + CLIP_H, inner.bottom());
        let w = if two { RAIL_UP_OF_TWO } else { RAIL_UP };
        let all = rails.count() as f32 * w + if two { RAIL_GAP } else { 0.0 };
        let left = inner.left() + (inner.width() - all) * 0.5;
        let rail = |n: usize| {
            let x = left + n as f32 * (w + RAIL_GAP);
            Rect::from_min_max(pos2(x, top), pos2(x + w, bottom))
        };
        return [Some(rail(0)), two.then(|| rail(1))];
    }
    let h = if two { RAIL_OF_TWO } else { RAIL };
    let all = rails.count() as f32 * h + if two { RAIL_GAP } else { 0.0 };
    let top = rect.top() + ((rect.height() - all) * 0.5).floor();
    // A list's band runs under its figure to the block's end: it has no clip mark of its own.
    let right = if rails == Rails::Band { rect.right() } else { rect.right() - CLIP_W };
    let rail = |n: usize| {
        let y = top + n as f32 * (h + RAIL_GAP);
        Rect::from_min_max(pos2(rect.left(), y), pos2(right, y + h))
    };
    [Some(rail(0)), two.then(|| rail(1))]
}

/// Where the fader's bar is in a block of `rect` with the volume `at` along the law.
pub(crate) fn bar(rect: Rect, at: f32) -> Rect {
    if upright(rect) {
        let inner = rect.shrink(1.0);
        // Its travel ends under the clip mark.
        let bottom = inner.bottom() - ((inner.height() - CLIP_H - BAR_THIN) * at).round();
        return Rect::from_min_max(pos2(inner.left(), bottom - BAR_THIN), pos2(inner.right(), bottom));
    }
    let x = rect.left() + ((rect.width() - CLIP_W - BAR) * at).round();
    Rect::from_min_max(pos2(x, rect.top() + 1.0), pos2(x + BAR, rect.bottom() - 1.0))
}

/// How far along a meter of `db` reaches, 0 while it is silent.
fn meter_pos(db: f32) -> f32 {
    if db <= crate::meter::FLOOR { 0.0 } else { pos(db as f64) as f32 }
}

/// The fill's colours along a rail: green to past the half, then through yellow and
/// orange to red near the top.
fn stops(t: &Theme) -> [(f32, Color32); 6] {
    let orange = t.solo.lerp_to_gamma(t.clip, 0.5);
    [(0.0, t.meter), (0.52, t.meter), (0.64, t.solo), (0.76, orange), (0.92, t.clip), (1.0, t.clip)]
}

fn colour_at(stops: &[(f32, Color32)], at: f32) -> Color32 {
    for pair in stops.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if at <= b {
            return ca.lerp_to_gamma(cb, ((at - a) / (b - a)).clamp(0.0, 1.0));
        }
    }
    stops[stops.len() - 1].1
}

/// The level block in `rect`: its thin form where `rect` is under 20 points wide.
pub(crate) fn draw(painter: &Painter, t: &Theme, rect: Rect, level: &Level, state: State) {
    let band = level.rails == Rails::Band;
    let off = t.faint.gamma_multiply(0.3);
    let at = pos(level.volume) as f32;
    let stops = stops(t).map(|(at, colour)| (at, if band { colour.gamma_multiply(BAND) } else { colour }));
    let thin = upright(rect);
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    // Its own ground, darker than a button's, and a line around it: a control, not a button.
    painter.rect_filled(rect, R, t.level_back);
    for (n, rail) in rails(rect, level.rails).into_iter().enumerate() {
        let Some(rail) = rail else { continue };
        let (now, hold) = level.channel(n);
        if !band {
            painter.rect_filled(rail, 0.0, t.meter_back);
        }
        if now > 0.0 {
            painter.add(Shape::mesh(fill(rail, now, &stops, thin)));
        }
        if hold > 0.0 {
            let line = match thin {
                true => {
                    let y = (rail.bottom() - hold * rail.height()).clamp(rail.top(), rail.bottom() - 1.0).round();
                    Rect::from_min_max(pos2(rail.left(), y), pos2(rail.right(), y + 1.0))
                }
                false => {
                    let x = (rail.left() + hold * rail.width() - 1.0).clamp(rail.left(), rail.right() - 1.0).round();
                    Rect::from_min_max(pos2(x, rail.top()), pos2(x + 1.0, rail.bottom()))
                }
            };
            painter.rect_filled(line, 0.0, t.level_peak);
        }
    }
    if !band {
        // White on every ground the fill gives it, by its halo.
        let ink = match state {
            State::Press | State::Hover => t.level_handle_lit,
            State::NotNow => t.level_handle.gamma_multiply(super::state::NOT_NOW),
            State::Rest => t.level_handle,
        };
        let bar = bar(rect, at);
        painter.rect_filled(bar.expand(1.0), 2.0, t.level_halo);
        painter.rect_filled(bar, 1.0, ink);
    }
    let clip = clip_mark(rect);
    let corners = if thin { CornerRadius::ZERO } else { CornerRadius { nw: 0, sw: 0, ne: R as u8, se: R as u8 } };
    if !band || level.clip {
        painter.rect_filled(clip, corners, if level.clip { t.clip } else { off });
    }
    let edge = match (state, thin) {
        (State::Hover, _) => t.dim,
        (_, true) => t.line,
        (_, false) => t.level_edge,
    };
    painter.rect_stroke(rect, R, Stroke::new(1.0, edge), StrokeKind::Inside);
    if band {
        let handle = match state {
            State::Press => t.accent,
            State::NotNow => t.text.gamma_multiply(super::state::NOT_NOW),
            State::Rest | State::Hover => t.text.gamma_multiply(HANDLE_REST),
        };
        let x = rect.left() + (at * rect.width()).round();
        let tip = |from: f32, to: f32| vec![pos2(x - HANDLE, from), pos2(x + HANDLE, from), pos2(x, to)];
        painter.add(Shape::convex_polygon(tip(rect.top(), rect.top() + HANDLE), handle, Stroke::NONE));
        painter.add(Shape::convex_polygon(tip(rect.bottom(), rect.bottom() - HANDLE), handle, Stroke::NONE));
    }
}

/// Joins a mesh's pairs of vertices, one pair after the other, into strips.
fn strips(mesh: &mut Mesh) {
    for n in (0..mesh.vertices.len() as u32).step_by(2).skip(1) {
        mesh.add_triangle(n - 2, n - 1, n);
        mesh.add_triangle(n - 1, n, n + 1);
    }
}

/// The fill of `rail` to `now` along it, from its left or, `up`, from its foot: the colours
/// run over the whole rail and the fill uncovers them.
fn fill(rail: Rect, now: f32, stops: &[(f32, Color32)], up: bool) -> Mesh {
    let mut mesh = Mesh::default();
    for at in stops.iter().map(|(at, _)| *at).filter(|at| *at < now).chain([now]) {
        let colour = colour_at(stops, at);
        let (a, b) = match up {
            true => {
                let y = rail.bottom() - at * rail.height();
                (pos2(rail.left(), y), pos2(rail.right(), y))
            }
            false => {
                let x = rail.left() + at * rail.width();
                (pos2(x, rail.top()), pos2(x, rail.bottom()))
            }
        };
        mesh.colored_vertex(a, colour);
        mesh.colored_vertex(b, colour);
    }
    strips(&mut mesh);
    mesh
}

/// The volume under the block, its right end at `right_top`: dim while the pointer is on
/// the block, the text's colour while it is held.
pub(crate) fn value(painter: &Painter, t: &Theme, right_top: Pos2, db: f64, held: bool) {
    let ink = if held { t.text } else { t.dim };
    painter.text(right_top, Align2::RIGHT_TOP, value_text(db), FontId::monospace(VALUE_FONT), ink);
}

/// The figure alone, written in the block at its right end: a block of a list, which has
/// no line under it.
pub(crate) fn value_in(painter: &Painter, t: &Theme, rect: Rect, db: f64, held: bool) {
    let ink = if held { t.text } else { t.dim };
    let at = pos2(rect.right() - 7.0, rect.center().y);
    painter.text(at, Align2::RIGHT_CENTER, crate::mixer::db_text(db), FontId::monospace(9.5), ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_law_goes_both_ways_and_ends_where_the_fader_does() {
        for db in [-150.0, -60.0, -30.0, -12.0, -4.0, 0.0, 3.5, 12.0] {
            assert!((db_at(pos(db)) - db).abs() < 1e-9, "{db}");
        }
        assert_eq!((pos(-200.0), pos(0.0), pos(12.0), pos(24.0)), (0.0, 0.78, 1.0, 1.0));
        assert_eq!((db_at(-1.0), db_at(2.0)), (-150.0, 12.0));
    }

    #[test]
    fn a_drag_goes_by_the_law_to_a_tenth_and_back_where_it_began_changes_nothing() {
        // 0 dB is at 0.78: 12 hundredths of a 100-point span further is +6.
        assert_eq!(dragged(0.0, 12.0, 100.0), 6.0);
        assert_eq!(dragged(0.0, -12.0, 100.0), -6.0);
        assert_eq!(dragged(-4.03, 0.0, 100.0), -4.03);
        assert_eq!(dragged(0.0, 500.0, 100.0), 12.0);
        assert_eq!(dragged(0.0, -500.0, 100.0), -150.0);
    }

    #[test]
    fn the_clip_mark_is_at_the_end_of_the_block_and_at_the_top_of_the_thin_form() {
        let block = Rect::from_min_size(pos2(100.0, 4.0), vec2(MID, H));
        assert_eq!(clip_mark(block), Rect::from_min_max(pos2(136.0, 4.0), pos2(140.0, 20.0)));
        let thin = Rect::from_min_size(pos2(100.0, 4.0), vec2(THIN, 40.0));
        assert_eq!(clip_mark(thin), Rect::from_min_max(pos2(101.0, 5.0), pos2(109.0, 8.0)));
    }

    fn span(x: (f32, f32), y: (f32, f32)) -> Option<Rect> {
        Some(Rect::from_min_max(pos2(x.0, y.0), pos2(x.1, y.1)))
    }

    #[test]
    fn a_mono_block_has_one_rail_of_6_and_a_stereo_one_two_of_4_ending_at_the_clip_mark() {
        let block = Rect::from_min_size(pos2(100.0, 4.0), vec2(WIDE, H));
        assert_eq!(rails(block, Rails::One), [span((100.0, 160.0), (9.0, 15.0)), None]);
        assert_eq!(rails(block, Rails::Two), [span((100.0, 160.0), (7.0, 11.0)), span((100.0, 160.0), (13.0, 17.0))]);
        // A list's band is a mono rail that runs to the block's end.
        assert_eq!(rails(block, Rails::Band), [span((100.0, 164.0), (9.0, 15.0)), None]);
    }

    #[test]
    fn the_thin_form_s_rails_stand_upright_side_by_side_under_the_clip_mark() {
        let thin = Rect::from_min_size(pos2(100.0, 4.0), vec2(THIN, 40.0));
        assert_eq!(rails(thin, Rails::One), [span((102.5, 107.5), (8.0, 43.0)), None]);
        assert_eq!(rails(thin, Rails::Two), [span((101.0, 104.0), (8.0, 43.0)), span((106.0, 109.0), (8.0, 43.0))]);
    }

    #[test]
    fn the_fader_s_bar_travels_to_the_clip_mark_and_across_the_thin_form() {
        let block = Rect::from_min_size(pos2(100.0, 4.0), vec2(WIDE, H));
        assert_eq!(bar(block, 0.0), Rect::from_min_max(pos2(100.0, 5.0), pos2(103.0, 19.0)));
        assert_eq!(bar(block, 1.0), Rect::from_min_max(pos2(157.0, 5.0), pos2(160.0, 19.0)));
        let thin = Rect::from_min_size(pos2(100.0, 4.0), vec2(THIN, 40.0));
        assert_eq!(bar(thin, 0.0), Rect::from_min_max(pos2(101.0, 41.0), pos2(109.0, 43.0)));
        assert_eq!(bar(thin, 1.0), Rect::from_min_max(pos2(101.0, 8.0), pos2(109.0, 10.0)));
    }

    #[test]
    fn one_rail_shows_the_louder_channel_and_two_show_each_its_own() {
        let level = |rails| Level { now: [-12.0, -24.0], hold: [-6.0, -24.0], rails, clip: false, volume: 0.0 };
        assert_eq!(level(Rails::One).channel(0), (0.54, 0.66));
        assert_eq!(level(Rails::Two).channel(0), (0.54, 0.66));
        assert_eq!(level(Rails::Two).channel(1), (0.34, 0.34));
    }
}
