//! Drawing the timeline, one layer at a time and bottom to top: `App::draw` is the order.
//! Nothing here changes any state.

use super::wave::thin_clicks;
use super::{Frame, Pointed, Press, Zone, zone_rect};
use crate::app::App;
use crate::kit::font;
use crate::takes::{Canvas, Row};
use crate::theme::{ITEM_R, ITEM_STRIP, ITEM_STRIP_FROM, tint};
use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Rect, Shape, Stroke, pos2};
use moody_model::{Content, Cut, Fade, Item, TempoMap, Track};
use std::path::Path;

/// The middle of the bar numbers in the ruler, from its top: clear of the range's band.
const NUMBERS_Y: f32 = 5.5;
/// The least room between two short marks in the ruler, in points.
const MARKS_APART: f64 = 8.0;

/// A click region's body, at rest and selected: a breath of the track's colour.
const CLICK_BODY: f32 = 0.08;
const CLICK_BODY_SELECTED: f32 = 0.2;
/// A click's tick: its height as a share of the item's, and how strong it is drawn. An
/// accent's is the design mock's bar tick, a beat's its quieter one (`#items`).
const CLICK_ACCENT: (f32, f32) = (0.44, 0.8);
const CLICK_BEAT: (f32, f32) = (0.24, 0.35);
const CLICK_TICK_W: f32 = 1.5;
/// A frozen item's stripes: 2 thick, 6 apart across them (8.5 along the row).
const FROZEN_STRIPE: (f32, f32) = (2.0, 8.5);
/// The room at each end of the strip a name stands in.
const STRIP_PAD: f32 = 6.0;

/// What the layers of a frame draw with.
pub(super) struct Paint<'a> {
    pub(super) f: &'a Frame,
    pub(super) z: &'a Pointed,
    painter: &'a egui::Painter,
    pub(super) lane_clip: egui::Painter,
    ruler_clip: egui::Painter,
    pub(super) head_clip: egui::Painter,
    /// The tracks' rows, as `App::track_rows` has them.
    pub(super) geometry: Vec<Row>,
    tempo: TempoMap,
    pps: f64,
    scroll_t: f64,
    /// The times at the left and right edges of the lanes.
    t_left: f64,
    t_right: f64,
    /// What is selected, with what the edit groups reach (D-7).
    selected: moody_core::Selection,
}

impl Paint<'_> {
    /// The times at the left and right edges of the lanes.
    pub(super) fn times(&self) -> (f64, f64) {
        (self.t_left, self.t_right)
    }

    pub(super) fn selected(&self) -> &moody_core::Selection {
        &self.selected
    }

    /// The screen x of the time `t`.
    pub(super) fn to_x(&self, t: f64) -> f32 {
        self.f.lanes.left() + ((t - self.scroll_t) * self.pps) as f32
    }

    fn canvas(&self) -> Canvas<'_> {
        Canvas { lanes: self.f.lanes, lane_clip: &self.lane_clip, head_clip: &self.head_clip }
    }
}

/// A track's row as it is drawn: `y0..y1` is its own row on screen, take rows left out.
#[derive(Clone, Copy)]
pub(super) struct TrackRow<'a> {
    pub(super) track: &'a Track,
    pub(super) place: &'a Row,
    pub(super) depth: usize,
    pub(super) colour: [u8; 3],
    pub(super) y0: f32,
    pub(super) y1: f32,
}

/// What the rows leave to be drawn over all of them.
#[derive(Default)]
pub(super) struct Later {
    /// The frame's one mesh of waveforms.
    mesh: Mesh,
    /// The item under the pointer or being dragged, whose zone lights up.
    hot: Option<(Rect, Item)>,
    /// The fades to draw over the waveforms: where, what, and which handle is lit.
    fades: Vec<(Rect, [Fade; 2], [bool; 2])>,
    /// The names of items, drawn after the waveforms so that no waveform covers them:
    /// the item's rect to clip to, where the text starts, the text, its colour and the
    /// item's own colour to put behind it.
    names: Vec<(Rect, Pos2, String, Color32, Color32)>,
    /// The selected items and takes, outlined over the waveforms: the rect and
    /// the rounding of its corners.
    pub(super) outlines: Vec<(Rect, f32)>,
    /// The cut under the pointer or held, lit over the waveforms: its x, the top and
    /// bottom of the track's own row, and how far down its lane rows reach.
    cut: Option<(f32, f32, f32, f32)>,
}

impl App {
    /// The layers of the timeline, bottom to top.
    pub(super) fn draw(&self, painter: &egui::Painter, f: &Frame, z: &Pointed) {
        let (rect, lanes) = (f.rect, f.lanes);
        let d = Paint {
            f,
            z,
            painter,
            lane_clip: painter.with_clip_rect(lanes),
            ruler_clip: painter
                .with_clip_rect(Rect::from_min_max(pos2(lanes.left(), rect.top()), pos2(rect.right(), lanes.top()))),
            // The headers end with the lanes: the pinned rows are under them.
            head_clip: painter
                .with_clip_rect(Rect::from_min_max(pos2(rect.left(), lanes.top()), pos2(lanes.left(), lanes.bottom()))),
            geometry: self.track_rows(),
            tempo: self.tempo(),
            pps: self.pps,
            scroll_t: self.scroll_t,
            t_left: self.scroll_t,
            t_right: self.scroll_t + lanes.width() as f64 / self.pps,
            selected: self.session.group_selection(),
        };
        self.draw_backdrop(&d);
        self.draw_row_backs(&d);
        self.draw_grid(&d);
        let mut later = Later::default();
        self.draw_tracks(&d, &mut later);
        d.lane_clip.add(Shape::mesh(later.mesh));
        for (r, round) in later.outlines {
            d.lane_clip.rect_stroke(r, round, Stroke::new(1.0, self.theme.accent), egui::StrokeKind::Inside);
        }
        self.draw_names(&d, later.names);
        self.draw_item_fades(&d, later.fades);
        self.draw_lit_cut(&d, later.cut);
        self.draw_split_line(&d);
        // The range: a quiet band over the lanes, and in the ruler a band between two
        // markers that point inward, each with its position when there is room.
        self.draw_range(painter, &d.lane_clip, rect, lanes);
        self.draw_drop_hint(&d);
        self.draw_import_ghosts(painter, f);
        self.draw_proposal_ghost(&d);
        self.draw_hot_zone(&d, later.hot.as_ref());
        self.draw_band(&d);
        self.draw_stretch_ratio(&d);
        self.draw_comment_pins(&d.lane_clip, &d.head_clip, lanes, f.hover);
        self.draw_lanes(painter, rect, lanes, f.over);
        self.draw_comment_lane(painter, lanes, f.over);
        self.draw_header_drop(painter, lanes, &f.rows);
        self.draw_playhead(&d);
        self.draw_borders(&d);
        self.draw_pinned(painter, f);
        // The edge is the foot's last points too: the foot is not lit under it.
        self.draw_foot(painter, f.hover.filter(|p| !self.edge_at(lanes, *p)));
        self.draw_header_edge(painter, f);
        self.draw_input_menu(&d);
    }

    /// The background, and the panel behind the ruler and the global tracks.
    fn draw_backdrop(&self, d: &Paint) {
        let (rect, lanes) = (d.f.rect, d.f.lanes);
        d.painter.rect_filled(rect, 0.0, self.theme.bg);
        d.painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), lanes.top())), 0.0, self.theme.panel);
    }

    /// The rows' backgrounds go down before the grid, which would otherwise be hidden by
    /// them. The empty row under a track's takes keeps the plain background.
    fn draw_row_backs(&self, d: &Paint) {
        let lanes = d.f.lanes;
        for place in &d.geometry {
            let top = lanes.top() + place.top - self.scroll_y;
            let fill = |y0: f32, y1: f32| {
                if y1 >= lanes.top() && y0 <= lanes.bottom() {
                    let r = Rect::from_min_max(pos2(lanes.left(), y0), pos2(lanes.right(), y1 - 1.0));
                    d.lane_clip.rect_filled(r, 0.0, self.theme.lane);
                    // The line under it, as under its header.
                    let under = Rect::from_min_max(pos2(lanes.left(), y1 - 1.0), pos2(lanes.right(), y1));
                    d.lane_clip.rect_filled(under, 0.0, self.theme.line);
                }
            };
            fill(top, top + place.h);
            // A selected track's own lane is washed faintly, so that the selection is read
            // across the window; its takes and automation rows are not.
            if self.session.view().selection.tracks.contains(&place.track)
                && top + place.h >= lanes.top()
                && top <= lanes.bottom()
            {
                let r = Rect::from_min_max(pos2(lanes.left(), top), pos2(lanes.right(), top + place.h - 1.0));
                d.lane_clip.rect_filled(r, 0.0, self.theme.lane_selected);
            }
            for n in 0..place.lanes.len() {
                let y = top + place.lane_top(n) - place.top;
                fill(y, y + place.lane_h(n));
            }
            for n in 0..place.autos.len() {
                let y = top + place.auto_top(n) - place.top;
                fill(y, y + place.auto_h(n));
            }
        }
    }

    /// The bar lines with their numbers and marks in the ruler, and the snap grid's lines between.
    fn draw_grid(&self, d: &Paint) {
        let (rect, lanes, tempo, pps) = (d.f.rect, d.f.lanes, &d.tempo, d.pps);
        let first_bar = tempo.bar_at_secs(d.t_left.max(0.0)) as u32;
        let bar = tempo.bar_start_secs(first_bar + 1) - tempo.bar_start_secs(first_bar);
        // Bars per numbered line.
        let mut step = 1;
        while step as f64 * bar * pps < 70.0 {
            step *= 2;
        }
        let font = FontId::monospace(10.0);
        let mut n = first_bar / step * step;
        let mut t = tempo.bar_start_secs(n);
        // Where a bar's number ends, by the bar: a hidden lane's change is written after it.
        let mut numbers = Vec::new();
        while t < d.t_right {
            let x = d.to_x(t).round();
            d.lane_clip.line_segment([pos2(x, lanes.top()), pos2(x, lanes.bottom())], Stroke::new(1.0, self.theme.bar_line));
            let number = d.ruler_clip.text(
                pos2(x + 3.0, rect.top() + NUMBERS_Y),
                Align2::LEFT_CENTER,
                format!("{}", n + 1),
                font.clone(),
                self.theme.dim,
            );
            numbers.push((n, number.right()));
            self.draw_ruler_mark(d, x, 2.0);
            n += step;
            t = tempo.bar_start_secs(n);
        }
        self.draw_short_marks(d, first_bar, step, bar);
        self.draw_hidden_changes(d, &numbers);
        // The grid starts again at every bar line, as `place` does.
        let grid = self.snap_grid();
        if grid < tempo.signature_at_bar(first_bar).bar_beats() * step as f64 {
            let mut n = first_bar;
            'bars: loop {
                let (start, len) = (tempo.beat_of_bar(n), tempo.signature_at_bar(n).bar_beats());
                let mut k = 0.0;
                while k < len - 1e-9 {
                    let t = tempo.secs_at(start + k);
                    if t >= d.t_right {
                        break 'bars;
                    }
                    let x = d.to_x(t).round();
                    d.lane_clip
                        .line_segment([pos2(x, lanes.top()), pos2(x, lanes.bottom())], Stroke::new(1.0, self.theme.beat_line));
                    k += grid;
                }
                n += 1;
            }
        }
    }

    /// A mark in the ruler from `top` down to where the range's band begins.
    fn draw_ruler_mark(&self, d: &Paint, x: f32, top: f32) {
        let y = d.f.rect.top();
        let mark = Rect::from_min_max(pos2(x, y + top), pos2(x + 1.0, y + super::BAND_TOP));
        d.ruler_clip.rect_filled(mark, 0.0, self.theme.bar_line);
    }

    /// The short marks between the numbered bars: the other bars or, where every bar has
    /// its number, the beats. Marks too close to tell apart are thinned out.
    fn draw_short_marks(&self, d: &Paint, first_bar: u32, step: u32, bar_secs: f64) {
        let tempo = &d.tempo;
        if step > 1 {
            let mut every = 1;
            while every as f64 * bar_secs * d.pps < MARKS_APART {
                every *= 2;
            }
            let mut n = first_bar / every * every;
            while tempo.bar_start_secs(n) < d.t_right {
                if !n.is_multiple_of(step) {
                    self.draw_ruler_mark(d, d.to_x(tempo.bar_start_secs(n)).round(), 6.0);
                }
                n += every;
            }
            return;
        }
        let mut n = first_bar;
        while tempo.bar_start_secs(n) < d.t_right {
            let signature = tempo.signature_at_bar(n);
            let (start, beat) = (tempo.beat_of_bar(n), signature.bar_beats() / signature.beats_per_bar as f64);
            if (tempo.secs_at(start + beat) - tempo.secs_at(start)) * d.pps >= MARKS_APART {
                for k in 1..signature.beats_per_bar {
                    self.draw_ruler_mark(d, d.to_x(tempo.secs_at(start + k as f64 * beat)).round(), 6.0);
                }
            }
            n += 1;
        }
    }

    /// The signature and tempo changes of a hidden lane, small in the accent beside their
    /// bar's number in the ruler, so that a song that changes never looks as if it did not.
    /// The first of each is no change and is left out.
    fn draw_hidden_changes(&self, d: &Paint, numbers: &[(u32, f32)]) {
        let (shown, tempo) = (self.shown_lanes(), &d.tempo);
        let mut marks: Vec<(f64, String)> = Vec::new();
        if !shown.has(crate::lanes::GlobalLane::Signature) {
            let changes = tempo.signatures().iter().filter(|s| s.bar > 0);
            marks.extend(changes.map(|s| (tempo.bar_start_secs(s.bar), format!("{}/{}", s.beats_per_bar, s.beat_unit))));
        }
        if !shown.has(crate::lanes::GlobalLane::Tempo) {
            let points = tempo.points();
            for (before, point) in points.iter().zip(points.iter().skip(1)) {
                // Reached by a ramp it is the way the ramp goes; after a step a note.
                let sign = match before.ramp {
                    true if point.bpm < before.bpm => "↘",
                    true => "↗",
                    false => "♩",
                };
                marks.push((tempo.secs_at(point.beat), format!("{sign}{}", crate::lanes::bpm_text(point.bpm))));
            }
        }
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let font = FontId::monospace(9.0);
        let y = d.f.rect.top() + NUMBERS_Y;
        let mut at = 0;
        while at < marks.len() {
            // Changes at one time are written together.
            let secs = marks[at].0;
            let together: Vec<&str> =
                marks[at..].iter().take_while(|(t, _)| (t - secs).abs() < 1e-9).map(|(_, text)| text.as_str()).collect();
            at += together.len();
            let x = d.to_x(secs).round();
            let bar = tempo.bar_at_secs(secs);
            let numbered = numbers.iter().find(|(n, _)| (*n as f64 - bar).abs() < 1e-6).map(|(_, right)| *right + 5.0);
            let pos = pos2(numbered.unwrap_or(x + 4.0), y);
            d.ruler_clip.text(pos, Align2::LEFT_CENTER, together.join(" "), font.clone(), self.theme.accent);
        }
    }

    /// Each track on screen, top to bottom: its header, then what is in its rows.
    fn draw_tracks(&self, d: &Paint, later: &mut Later) {
        let (f, project) = (d.f, self.session.project());
        let flat = project.tracks_flat();
        for ((track_id, depth), place) in f.rows.iter().zip(&d.geometry) {
            let Some(track) = project.track(*track_id) else { continue };
            let colour = self.track_colour(&flat, track);
            let y0 = f.lanes.top() + place.top - self.scroll_y;
            let y1 = y0 + place.h;
            if y0 + place.total() < f.lanes.top() || y0 > f.lanes.bottom() {
                continue;
            }
            let t = TrackRow { track, place, depth: *depth, colour, y0, y1 };
            let layout = self.header_layout(f.lanes, place);
            self.draw_header(d, &t, &layout);
            self.draw_track_rows(d, &t, later);
        }
    }

    /// `track`'s colour: its own, its folder's, or else the palette's (`Theme::track_colour`).
    pub(crate) fn track_colour(&self, flat: &[(&Track, usize)], track: &Track) -> [u8; 3] {
        self.theme.track_colour_of(flat, track.id)
    }

    /// What is in a track's own row, over it, and in its take rows.
    fn draw_track_rows(&self, d: &Paint, t: &TrackRow, later: &mut Later) {
        self.draw_overview(d, t, later);
        // A folder's own items lie on the overview, a little lower.
        let whole = t;
        let t = &TrackRow { y0: t.y0 + super::overview::own_drop(t.track), ..*t };
        self.draw_items(d, t, later);
        let fades_of = |id| t.track.items().find(|i| i.id == id).map(|i| (i.fade_in, i.fade_out));
        if !t.track.has_takes() {
            for x in super::zones::shown_crossfades(t.track) {
                let (Some((_, out)), Some((into, _))) = (fades_of(x.earlier), fades_of(x.later)) else { continue };
                let held = matches!(&self.press, Press::Crossfade { x: pressed, .. } if pressed.earlier == x.earlier);
                let over = d.f.hits.crossfade.filter(|(c, _)| c.earlier == x.earlier);
                let zone = over.map(|(_, zone)| zone).or(match &self.press {
                    Press::Crossfade { zone, x: pressed, .. } if pressed.earlier == x.earlier => Some(*zone),
                    _ => None,
                });
                let span = (d.to_x(x.start), d.to_x(x.end));
                self.draw_crossfade(&d.lane_clip, [out, into], span, (t.y0 + 2.0, t.y1 - 3.0), held || over.is_some(), zone);
            }
        } else {
            self.draw_cuts(d, t, later);
        }
        self.draw_recording(d, t, &mut later.mesh);
        let zoned = d.z.lane_zone.map(|(id, _)| id);
        let t = whole;
        let takes = self.draw_take_rows(&d.canvas(), &mut later.mesh, &mut later.hot, zoned, t.track, t.place, t.y0, t.colour);
        later.outlines.extend(takes);
        self.draw_auto_rows(d, t);
    }

    /// The items of a track's own row. With takes, the row shows what plays
    /// (`Track::played`): the pieces the engine plays, each drawn as one item, in the
    /// track's colour while the lanes are hidden and in its lane's while they are shown.
    /// Where nothing plays, what lies muted beneath and could is drawn dim (`Track::beneath`).
    fn draw_items(&self, d: &Paint, t: &TrackRow, later: &mut Later) {
        let track = t.track;
        let open = !t.place.lanes.is_empty();
        let colour_of = |lane| if open { self.lane_colour(track, t.colour, lane) } else { t.colour };
        // Each with its colour, and whether it is one of the dim ones.
        // A lane of the track that is heard alone is what the row shows: all of it (C-6).
        let alone = self.alone_on(track);
        let shown: Vec<(Item, [u8; 3], bool)> = match track.has_takes() {
            true => {
                let plays = track.played(alone).into_iter().map(|piece| (piece.item, colour_of(piece.lane), false));
                plays.chain(track.beneath(alone).into_iter().map(|piece| (piece.item, colour_of(piece.lane), true))).collect()
            }
            // A drag that has left it one lane leaves its rows shown, and their colours, until it is let go.
            false => track.items().map(|item| (item.clone(), colour_of(track.lanes[0].id), false)).collect(),
        };
        // In its own file, or in that of the frozen folder it is inside, while that plays.
        let above = self.session.project().frozen_above(track.id).map(|folder| folder.id);
        let frozen = match above {
            Some(folder) => !self.freezes.live.contains_key(&folder),
            None => track.props.freeze.is_some() && !self.freezes.live.contains_key(&track.id),
        };
        // MIDI among takes is drawn as it plays: a note a cut ended is drawn cut (C-7).
        let played = self.played_for_drawing(track, alone);
        for (item, colour, dim) in &shown {
            if item.end() <= d.t_left || item.start >= d.t_right {
                continue;
            }
            self.draw_item(d, t, item, (*colour, *dim), frozen, played.as_ref().filter(|_| !item.mute), later);
        }
        if track.has_takes() {
            self.draw_stacked(d, t);
        }
    }

    /// Slanted lines over the row wherever the lanes hold more than one piece, also while
    /// they are hidden (DESIGN §7): there is something to choose there. Faint, and under
    /// the waveforms, which are drawn after all rows.
    fn draw_stacked(&self, d: &Paint, t: &TrackRow) {
        const STEP: f32 = 9.0;
        let ink = self.theme.text.gamma_multiply(0.09);
        let (y0, y1) = (t.y0 + 3.0, t.y1 - 4.0);
        let h = y1 - y0;
        for (a, b) in t.track.stacked() {
            if b <= d.t_left || a >= d.t_right {
                continue;
            }
            let (x0, x1) = (d.to_x(a).max(d.f.lanes.left()), (d.to_x(b) - 1.0).min(d.f.lanes.right()));
            let clip = d.lane_clip.with_clip_rect(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)).intersect(d.f.lanes));
            // Counted from the start of the song, so that the lines do not swim when the view scrolls.
            let phase = ((x0 as f64 - d.to_x(0.0) as f64) / STEP as f64).floor() as f32 * STEP + d.to_x(0.0);
            let mut x = phase - h;
            while x < x1 {
                clip.line_segment([pos2(x, y1), pos2(x + h, y0)], Stroke::new(1.0, ink));
                x += STEP;
            }
        }
    }

    /// The cuts of a track with takes, in its own row: where two pieces that play overlap,
    /// their crossfade, drawn as crossfades are anywhere; and the cut under the pointer or
    /// held is left in `later` to be lit over the waveforms.
    fn draw_cuts(&self, d: &Paint, t: &TrackRow, later: &mut Later) {
        let lit = d.z.cut;
        let fades_of = |id| t.track.items().find(|i| i.id == id).map(|i| (i.fade_in, i.fade_out));
        let same = |a: &Cut, b: &Cut| a.left == b.left && a.right == b.right;
        // The cuts are of what plays, which a lane heard alone has taken the place of.
        let cuts = if self.alone_on(t.track).is_some() { Vec::new() } else { t.track.cuts() };
        for cut in cuts {
            let hot = lit.is_some_and(|l| same(&l, &cut));
            if cut.fade > 0.0 {
                let (Some((_, out)), Some((into, _))) = (fades_of(cut.left), fades_of(cut.right)) else { continue };
                let span = (d.to_x(cut.at - cut.fade * 0.5), d.to_x(cut.at + cut.fade * 0.5));
                self.draw_crossfade(&d.lane_clip, [out, into], span, (t.y0 + 2.0, t.y1 - 3.0), hot, None);
            }
            if hot {
                let foot = t.y1 + t.place.lane_top(t.place.lanes.len()) - t.place.lane_top(0);
                later.cut = Some((d.to_x(cut.at).round(), t.y0 + 1.0, t.y1 - 2.0, foot));
            }
        }
    }

    /// The cut under the pointer or held: a line in the accent over the track's own row,
    /// and faintly down its lanes, where the muted pieces cut at the same place follow it.
    fn draw_lit_cut(&self, d: &Paint, cut: Option<(f32, f32, f32, f32)>) {
        let Some((x, y0, y1, foot)) = cut else { return };
        d.lane_clip.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(2.0, self.theme.accent));
        if foot > y1 {
            d.lane_clip.line_segment([pos2(x, y1), pos2(x, foot)], Stroke::new(1.0, self.theme.accent.gamma_multiply(0.45)));
        }
    }

    /// The line where an `⌥`-click would cut: thinner and fainter than a lit cut, a hint of where the
    /// click goes rather than something to take hold of.
    fn draw_split_line(&self, d: &Paint) {
        let Some((x, y0, y1, foot)) = self.split_line(d) else { return };
        let x = x + 0.5;
        d.lane_clip.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(1.0, self.theme.accent.gamma_multiply(0.6)));
        if foot > y1 {
            d.lane_clip.line_segment([pos2(x, y1), pos2(x, foot)], Stroke::new(1.0, self.theme.accent.gamma_multiply(0.25)));
        }
    }

    /// Where an `⌥`-click would cut, placed as a cut is: over the row under the
    /// pointer, and in a track's own row with takes faintly down its lanes, all of which are
    /// cut there. It is where the split lands, which may be a little before the pointer, at
    /// the attack of a note.
    fn split_line(&self, d: &Paint) -> Option<(f32, f32, f32, f32)> {
        let (p, at) = (d.f.over?, d.f.split?);
        let spot = self.spot(p.y - d.f.lanes.top() + self.scroll_y)?;
        let row = d.geometry.get(spot.row)?;
        let top = d.f.lanes.top() + row.top - self.scroll_y;
        let x = d.to_x(at).round();
        Some(match spot.lane {
            None => {
                let drop = self.session.project().track(row.track).map_or(0.0, super::overview::own_drop);
                let (y0, y1) = (top + drop + 1.0, top + row.h - 2.0);
                let takes = d.f.hits.item.as_ref().is_some_and(|h| h.takes.is_some());
                (x, y0, y1, if takes { y1 + 2.0 + row.lane_top(row.lanes.len()) - row.lane_top(0) } else { y1 })
            }
            Some(n) => {
                let y0 = top + row.lane_top(n) - row.top + 1.0;
                (x, y0, y0 + row.lane_h(n) - 3.0, 0.0)
            }
        })
    }

    /// One item in a track's own row: its body, marks for offline and frozen, its
    /// waveform or clicks, its name and its selection. With takes it is a piece of what
    /// plays, which may be less than the item it is of, in `colour`; or, `dim`, the part
    /// of a muted item that shows where nothing plays, which has no handles there.
    #[allow(clippy::too_many_arguments)]
    fn draw_item(
        &self,
        d: &Paint,
        t: &TrackRow,
        item: &Item,
        (colour, dim): ([u8; 3], bool),
        frozen: bool,
        played: Option<&moody_model::Played>,
        later: &mut Later,
    ) {
        let (track, props, lanes, lane_clip) = (t.track, &t.track.props, d.f.lanes, &d.lane_clip);
        let (y0, y1) = (t.y0, t.y1);
        let hit = &d.f.hits.item;
        let quiet = props.mute || item.mute;
        let selected = d.selected.items.contains(&item.id);
        let look = self.theme.item(colour, selected, quiet);
        let (colour, strength) = (look.colour, look.strength);
        let x0 = d.to_x(item.start);
        let x1 = d.to_x(item.end());
        // 2 from the row's top and from the line under it.
        let r = Rect::from_min_max(pos2(x0, y0 + 2.0), pos2(x1 - 1.0, y1 - 3.0));
        // A click region is its ticks on the lane, as the design draws the click track: its
        // body only a breath of the colour, enough to show where it starts and ends.
        let click = item.click_pattern().is_some();
        let body = match (click, selected) {
            (true, true) => tint(colour, CLICK_BODY_SELECTED * strength, self.theme.lane),
            (true, false) => tint(colour, CLICK_BODY * strength, self.theme.lane),
            (false, _) => look.body,
        };
        lane_clip.rect_filled(r, ITEM_R, body);
        if !click {
            lane_clip.rect_stroke(r, ITEM_R, Stroke::new(1.0, look.edge), egui::StrokeKind::Inside);
        }
        // Offline (S-7): hatched, so it never reads as an edit that left silence.
        let offline = item.source().is_some_and(|s| self.is_offline(s));
        if offline {
            let warn = self.theme.clip.gamma_multiply(0.55 * strength);
            crate::mediapanel::hatch(lane_clip, r.shrink(1.0), warn);
        }
        // Frozen (T-7): striped in frost; what plays is the file, and edits are refused.
        if frozen {
            let frost = self.theme.frozen_hatch.gamma_multiply(strength);
            crate::mediapanel::stripes(lane_clip, r.shrink(1.0), frost, FROZEN_STRIPE.0, FROZEN_STRIPE.1);
        }
        // The name's strip across the top, in a row with the room; what the item holds is
        // drawn under it. A click region's ticks keep the whole height.
        let strip = (!click && t.place.h >= ITEM_STRIP_FROM)
            .then(|| Rect::from_min_max(r.min, pos2(r.right(), (r.top() + ITEM_STRIP).min(r.bottom()))));
        let held = strip.map_or(r, |strip| Rect::from_min_max(pos2(r.left(), strip.bottom()), r.max));
        if let Some(strip) = strip {
            let top = egui::CornerRadius { nw: ITEM_R as u8, ne: ITEM_R as u8, sw: 0, se: 0 };
            lane_clip.rect_filled(strip, top, look.strip);
        }
        if offline {
            lane_clip.rect_stroke(
                r,
                ITEM_R,
                Stroke::new(1.0, self.theme.clip.gamma_multiply(strength)),
                egui::StrokeKind::Inside,
            );
        }
        let pointed =
            hit.as_ref().is_some_and(|h| h.item == item.id) || matches!(&self.press, Press::Item { id, .. } if *id == item.id);
        if pointed && !dim {
            // Among takes a piece is shown where it is heard, but its handles are those of
            // the whole item.
            let whole = track.items().find(|i| i.id == item.id).filter(|_| track.has_takes());
            later.hot = Some(match whole {
                Some(whole) => (
                    Rect::from_min_max(pos2(d.to_x(whole.start), r.top()), pos2(d.to_x(whole.end()) - 1.0, r.bottom())),
                    whole.clone(),
                ),
                None => (r, item.clone()),
            });
        }
        if !dim {
            // Fades are the whole item's, also where another piece covers part of it.
            let whole = track.items().find(|i| i.id == item.id).unwrap_or(item);
            let wr = Rect::from_min_max(pos2(d.to_x(whole.start), r.top()), pos2(d.to_x(whole.end()) - 1.0, r.bottom()));
            let zone = match &self.press {
                Press::Item { id, zone, .. } if *id == item.id => Some(*zone),
                _ => hit.as_ref().filter(|h| h.item == item.id).map(|h| h.zone),
            };
            if !(track.has_takes() && later.fades.iter().any(|(fr, ..)| *fr == wr)) {
                later.fades.push((
                    wr,
                    [whole.fade_in, whole.fade_out],
                    [zone == Some(Zone::FadeIn), zone == Some(Zone::FadeOut)],
                ));
            }
        }

        // Waveform: one min/max column per point, emitted as a triangle strip
        // into a single mesh for the whole frame.
        let audio = match &item.content {
            Content::Audio { source, .. } => self.media.get(*source).zip(self.peaks.get(source)).map(|_| ()),
            // A tick per click where the clicks are heard: an accent tall and strong, the
            // rest short and faint, by their level, each centred on the row (`#items`).
            Content::Click(pattern) => {
                let (from, to) = (item.start.max(d.t_left), item.end().min(d.t_right));
                let room = ((to - from) * d.pps / 3.0) as usize;
                let (ticks, tall) = thin_clicks(pattern.clicks(&d.tempo, from, to), room);
                let ink = tint(colour, strength, self.theme.lane);
                let (cy, h) = (r.center().y, r.height());
                // A silent click (M-5) is a gap, as it is heard.
                for tick in ticks.into_iter().filter(|t| t.level > 0.0) {
                    let x = d.to_x(tick.secs).round() + 0.25;
                    let (high, alpha) = match tick.accent || tall {
                        true => (CLICK_ACCENT.0, CLICK_ACCENT.1),
                        false => {
                            let k = tick.level.clamp(0.0, 1.0) as f32;
                            (CLICK_BEAT.0 * (0.6 + 0.4 * k), CLICK_BEAT.1 * (0.6 + 0.4 * k))
                        }
                    };
                    let half = h * high * 0.5;
                    let stroke = Stroke::new(CLICK_TICK_W, ink.gamma_multiply(alpha));
                    lane_clip.line_segment([pos2(x, cy - half), pos2(x, cy + half)], stroke);
                }
                None
            }
            // Its notes, drawn where the waveform would be (`notes.rs`).
            Content::Midi(_) => Some(()),
        };
        if audio.is_some() {
            let wave = look.wave;
            let span = (x0.max(lanes.left()).floor(), (x1 - 1.0).min(lanes.right()));
            match played.filter(|_| item.is_midi()) {
                // The notes of the played pieces that lie in this piece of the item.
                Some(played) => {
                    let here = |n: &&moody_model::PlayedNote| {
                        let piece = &played.pieces[n.piece];
                        let mid = (piece.start + piece.end) * 0.5;
                        n.item == item.id && mid >= item.start && mid < item.end()
                    };
                    let notes = played.notes.iter().filter(here).map(|n| (n.on, n.off, n.note));
                    let notes = notes.chain(super::notes::held_into(played, item));
                    self.draw_note_bars(&mut later.mesh, item, held, span, wave, notes);
                }
                None => self.draw_wave(&mut later.mesh, item, held, span, wave),
            }
            self.draw_transients(&mut later.mesh, item, held, span);
            self.draw_warp_markers(&mut later.mesh, item, held, span, self.theme.accent.gamma_multiply(strength));
            self.draw_gain_line(&mut later.mesh, item, held, span);
        }

        // In the strip at any width; without one as it was: in an item wide enough, in a row over 30.
        if strip.is_some() || (r.width() > 48.0 && t.place.h > 30.0) {
            let stem = || {
                item.source()
                    .and_then(|id| self.session.project().source(id))
                    .and_then(|s| Path::new(&s.path).file_stem().map(|n| n.to_string_lossy().to_string()))
            };
            let midi = item.is_midi().then(|| "MIDI".to_string());
            // On a track with takes the name is left out: every piece would say its file's,
            // beside the waveform that tells the takes apart. What was done to it is still said.
            let takes = t.track.lanes.len() > 1;
            let label = if takes { String::new() } else { item.name.clone().or_else(stem).or(midi).unwrap_or_default() };
            let label = if offline { format!("{label} · offline") } else { label };
            let label = if frozen { format!("{label} · frozen") } else { label };
            // Reversed (D-13): said in words, as offline and frozen are.
            let label = if item.reversed { format!("{label} · reversed") } else { label };
            let label = if item.rendered { format!("{label} · rendered") } else { label };
            // Warped (D-10): its ratio when stretched as a whole, else that it is.
            let label = match (item.warp.is_empty(), moody_core::warp::stretch_of(item)) {
                (true, _) => label,
                (false, ratio) if (ratio - 1.0).abs() > 0.005 => format!("{label} · ×{ratio:.2}"),
                (false, _) => format!("{label} · warped"),
            };
            // The pitch goes with the speed: said, as it cannot be seen.
            let label = if item.varispeed { format!("{label} · varispeed") } else { label };
            // Transposed, its length kept: by how much, as REAPER's items say it.
            let label = match item.transpose {
                0.0 => label,
                st => format!("{label} · {st:+.2} st"),
            };
            // What it is stretched as, where that is heard and is not the usual.
            let stretched = (!item.warp.is_empty() && !item.varispeed) || item.transpose != 0.0;
            let label = match item.stretch_mode {
                mode if stretched && !mode.is_general() => format!("{label} · {}", mode.name()),
                _ => label,
            };
            // Its sung notes changed (16a): said, as warped is.
            let label = if item.pitch.is_empty() { label } else { format!("{label} · tuned") };
            let label = label.trim_start_matches(" · ").to_string();
            match strip {
                // Cut with "…" at the item's width; it stays in sight while the item's start is not.
                Some(strip) => {
                    let at = x0.max(lanes.left()) + STRIP_PAD;
                    let room = strip.right() - STRIP_PAD - at;
                    if !label.is_empty() && room >= 10.0 {
                        let mut job = egui::text::LayoutJob::simple_singleline(label, font::bold(10.0), look.name);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        let galley = lane_clip.layout_job(job);
                        let y = strip.center().y - galley.size().y * 0.5;
                        lane_clip.with_clip_rect(strip.intersect(lanes)).galley(pos2(at, y), galley, look.name);
                    }
                }
                None => {
                    let at = pos2(x0.max(lanes.left()) + 5.0, r.top() + 2.0);
                    if !label.is_empty() {
                        later.names.push((r, at, label, look.name, body));
                    }
                }
            }
        }
        if selected {
            // Outlined all round, along its rounded corners, over its waveform.
            later.outlines.push((r, ITEM_R));
        }
    }

    /// What is being recorded on a track, growing with the playhead, and its waveform so far.
    fn draw_recording(&self, d: &Paint, t: &TrackRow, mesh: &mut Mesh) {
        let (lanes, id, (y0, y1)) = (d.f.lanes, t.track.id, (t.y0, t.y1));
        if let Some((from, until)) = self.recording_span(id) {
            let x0 = d.to_x(from);
            let r = Rect::from_min_max(pos2(x0, y0 + 2.0), pos2(d.to_x(until).max(x0 + 1.0), y1 - 3.0));
            d.lane_clip.rect_filled(
                r,
                ITEM_R,
                tint([self.theme.armed.r(), self.theme.armed.g(), self.theme.armed.b()], 0.5, self.theme.lane),
            );
        }
        // Its notes so far, from a MIDI keyboard, as the item they make will draw them.
        if let (Some((from, until)), Some(take)) = (self.recording_span(id), self.live_midi.iter().find(|m| m.track == id)) {
            let x0 = d.to_x(from);
            let r = Rect::from_min_max(pos2(x0, y0 + 2.0), pos2(d.to_x(until).max(x0 + 1.0), y1 - 3.0));
            let ink = self.theme.item(t.colour, false, false).wave;
            let span = (x0.max(lanes.left()).floor(), r.right().min(lanes.right()));
            self.draw_live_notes(mesh, t.track, r, from, span, ink, &take.notes);
        }
        // Its waveform so far, in the style of an item's; kept over the new item's place
        // until the item has peaks of its own.
        for wave in self.live.iter().filter(|w| w.track == id) {
            let span = wave.ended().or_else(|| self.recording_span(id));
            let Some((from, until)) = span else { continue };
            let x0 = d.to_x(from);
            let r = Rect::from_min_max(pos2(x0, y0 + 2.0), pos2(d.to_x(until).max(x0 + 1.0), y1 - 3.0));
            let ink = self.theme.item(t.colour, false, false).wave;
            self.draw_live_wave(mesh, wave, r, (x0.max(lanes.left()).floor(), r.right().min(lanes.right())), ink, from);
        }
    }

    /// The names of items, over the waveforms.
    fn draw_names(&self, d: &Paint, names: Vec<(Rect, Pos2, String, Color32, Color32)>) {
        for (r, at, label, colour, body) in names {
            // On a backing of the item's colour, so the name reads over a loud waveform.
            let clip = d.lane_clip.with_clip_rect(r);
            let galley = clip.layout_no_wrap(label, font::bold(10.0), colour);
            let backing = Rect::from_min_size(at, galley.size()).expand2(egui::vec2(3.0, 1.0));
            clip.rect_filled(backing, 2.0, body.gamma_multiply(0.85));
            clip.galley(at, galley, colour);
        }
    }

    /// The fades of items.
    fn draw_item_fades(&self, d: &Paint, fades: Vec<(Rect, [Fade; 2], [bool; 2])>) {
        let lanes = d.f.lanes;
        for (r, pair, lit) in fades {
            self.draw_fades(&d.lane_clip, r, pair, lit, d.f.hover, (lanes.left(), lanes.right()));
        }
    }

    /// What an empty project says.
    fn draw_drop_hint(&self, d: &Paint) {
        if d.f.rows.is_empty() {
            d.painter.text(
                d.f.lanes.center(),
                Align2::CENTER_CENTER,
                "Drop audio files here",
                FontId::proportional(15.0),
                self.theme.faint,
            );
        }
    }

    /// The smart zone under the pointer lights up before the click; during a gain
    /// drag the level is shown.
    fn draw_hot_zone(&self, d: &Paint, hot: Option<&(Rect, Item)>) {
        if let (Some((r, item)), Some(zone)) = (hot, d.z.active_zone) {
            let y0 = r.top();
            if let Some(lit) = zone_rect(zone, *r) {
                d.lane_clip.rect_filled(lit, 2.0, self.theme.lit);
            }
            if d.z.dragged_zone == Some(Zone::Gain) {
                d.lane_clip.text(
                    pos2(r.center().x, y0 + 12.0),
                    Align2::CENTER_TOP,
                    format!("{:+.1} dB", item.gain_db),
                    FontId::monospace(11.0),
                    self.theme.text,
                );
            }
        }
    }

    /// The rubber band, in the accent with a faint fill.
    fn draw_band(&self, d: &Paint) {
        // From a track's row or from an automation lane: the same band.
        let from = match &self.press {
            Press::Empty { at, moved: true, .. } | Press::AutoEmpty { at, moved: true, .. } => Some(*at),
            _ => None,
        };
        if let (Some(at), Some(p)) = (from.as_ref(), d.f.hover) {
            let band = Rect::from_two_pos(*at, p).intersect(d.f.lanes);
            d.lane_clip.rect_filled(band, 0.0, self.theme.accent.gamma_multiply(0.12));
            d.lane_clip.rect_stroke(band, 0.0, Stroke::new(1.0, self.theme.accent), egui::StrokeKind::Inside);
        }
    }

    fn draw_playhead(&self, d: &Paint) {
        let (rect, lanes, painter) = (d.f.rect, d.f.lanes, d.painter);
        let px = d.to_x(self.cursor()).round();
        if px >= lanes.left() {
            painter.line_segment([pos2(px, rect.top()), pos2(px, rect.bottom())], Stroke::new(1.0, self.theme.accent));
            painter.add(Shape::convex_polygon(
                vec![pos2(px - 5.0, rect.top()), pos2(px + 5.0, rect.top()), pos2(px, rect.top() + 7.0)],
                self.theme.accent,
                Stroke::NONE,
            ));
        }
    }

    /// The lines between the headers and the lanes, and under the ruler and global tracks.
    fn draw_borders(&self, d: &Paint) {
        let (rect, lanes, painter) = (d.f.rect, d.f.lanes, d.painter);
        painter.line_segment(
            [pos2(lanes.left() - 1.0, rect.top()), pos2(lanes.left() - 1.0, rect.bottom())],
            Stroke::new(1.0, self.theme.line),
        );
        painter
            .line_segment([pos2(rect.left(), lanes.top()), pos2(rect.right(), lanes.top())], Stroke::new(1.0, self.theme.line));
    }

    /// The menu of inputs, over everything else.
    fn draw_input_menu(&self, d: &Paint) {
        let painter = d.painter;
        let menu = self.input_menu_rows(d.f.rect);
        if let (Some(open), Some((first, _)), Some((last, _))) = (&self.input_menu, menu.first(), menu.last()) {
            let track = self.session.project().track(open.track);
            let current = track.map(App::input_now);
            let frame = Rect::from_min_max(first.min, last.max).expand(3.0);
            crate::kit::menu::frame(painter, &self.theme, frame);
            for (row, input) in &menu {
                if d.f.hover.is_some_and(|p| row.contains(p)) {
                    crate::kit::menu::lit(painter, &self.theme, *row);
                }
                let name = self.input_choice_label(input);
                let now = current.as_ref() == Some(input) || track.is_some_and(|t| self.midi_menu_current(t, input));
                let colour = if now { self.theme.accent } else { self.theme.text };
                painter.text(
                    pos2(row.left() + 8.0, row.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(11.0),
                    colour,
                );
            }
        }
    }
}
