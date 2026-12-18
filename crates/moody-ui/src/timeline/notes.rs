//! The notes of a MIDI item as a small piano roll inside it (I-1): the pitches it plays
//! fill its height, low at the foot, each note a bar as long as it is heard, darker the
//! harder it is played. On a track with a drum map, as a small drum grid: a row for each
//! drum it plays, in the grid's order, each hit a diamond where it starts.

use crate::app::App;
use crate::drummap::DrumMap;
use eframe::egui::{Color32, Mesh, Pos2, Rect, pos2};
use moody_model::{Item, Note};

/// The fewest pitches the height is shared among, so that a part of one or two notes is
/// not drawn as blocks the height of the item.
const MIN_ROWS: f32 = 12.0;
/// How tall a note's bar is at most and at least, points.
const MAX_BAR: f32 = 6.0;
const MIN_BAR: f32 = 1.5;

/// Where the notes of a part go in a rect `height` high: the lowest pitch drawn, and the
/// height of a pitch's row. Pitches are fitted to `notes`, centred when they take fewer
/// rows than `MIN_ROWS`.
pub(crate) fn rows(notes: &[Note], height: f32) -> Option<(f32, f32)> {
    let lo = notes.iter().map(|n| n.pitch).min()? as f32;
    let hi = notes.iter().map(|n| n.pitch).max()? as f32;
    let span = hi - lo + 1.0;
    let rows = span.max(MIN_ROWS);
    Some((lo - (rows - span) * 0.5, (height / rows).min(MAX_BAR * 1.5)))
}

/// How the notes of a part share the height of `inner`.
struct Fit {
    inner: Rect,
    /// The height of a row, points.
    row: f32,
    rows: Rows,
}

enum Rows {
    /// A piano roll: the lowest pitch drawn at the foot.
    Pitches { low: f32 },
    /// A drum grid: the pitches played, top to bottom.
    Drums(Vec<u8>),
}

impl Fit {
    /// Fitted to `notes`; as a drum grid with `map`.
    fn new(notes: &[Note], map: Option<&DrumMap>, inner: Rect) -> Option<Fit> {
        let Some(map) = map else {
            let (low, row) = rows(notes, inner.height())?;
            return Some(Fit { inner, row, rows: Rows::Pitches { low } });
        };
        // The map's drums in its order, then the pitches it does not name, highest first:
        // as the Editor's drum grid has them.
        let mut played: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
        played.sort_unstable_by(|a, b| b.cmp(a));
        played.dedup();
        if played.is_empty() {
            return None;
        }
        let mut order: Vec<u8> = map.notes.iter().map(|(p, _)| *p).filter(|p| played.contains(p)).collect();
        order.extend(played.into_iter().filter(|p| map.name_of(*p).is_none()));
        let row = (inner.height() / (order.len() as f32).max(MIN_DRUM_ROWS)).min(MAX_BAR * 1.5);
        Some(Fit { inner, row, rows: Rows::Drums(order) })
    }

    /// The middle of the row of `pitch`; none for a drum not fitted.
    fn centre(&self, pitch: u8) -> Option<f32> {
        let inner = self.inner;
        match &self.rows {
            Rows::Pitches { low } => {
                let used = (inner.height() / self.row).max(1.0);
                Some(inner.bottom() - (pitch as f32 - low + 0.5) / used * inner.height())
            }
            Rows::Drums(order) => {
                let i = order.iter().position(|p| *p == pitch)? as f32;
                // Centred when the rows do not fill the height.
                let top = inner.center().y - order.len() as f32 * self.row * 0.5;
                Some(top + (i + 0.5) * self.row)
            }
        }
    }
}

/// The fewest rows a drum part's height is shared among, so that one or two drums are
/// not drawn as diamonds the height of the item.
const MIN_DRUM_ROWS: f32 = 4.0;
/// How far a hit's diamond reaches up and down from its row's middle, points: at most and
/// at least.
const MAX_HIT: f32 = 4.5;
const MIN_HIT: f32 = 1.5;

/// `notes` placed by `fit`, between the screen columns `span`.
fn paint(
    mesh: &mut Mesh,
    fit: &Fit,
    to_x: impl Fn(f64) -> f32,
    span: (f32, f32),
    ink: Color32,
    notes: impl Iterator<Item = (f64, f64, Note)>,
) {
    let inner = fit.inner;
    let bar = fit.row.clamp(MIN_BAR, MAX_BAR).min(inner.height());
    let half = (fit.row * 0.5).clamp(MIN_HIT, MAX_HIT).min(inner.height() * 0.5);
    for (on, off, note) in notes {
        let Some(cy) = fit.centre(note.pitch) else { continue };
        let shade = ink.gamma_multiply(0.35 + 0.65 * note.vel as f32 / 127.0);
        if let Rows::Drums(_) = fit.rows {
            // A hit has no length that is shown: a diamond where it starts, as in the grid.
            let x = to_x(on);
            if x + half < span.0 || x - half > span.1 + 1.0 {
                continue;
            }
            let cy = cy.clamp(inner.top() + half, inner.bottom() - half);
            diamond(mesh, pos2(x, cy), half, shade);
            continue;
        }
        let (a, b) = (to_x(on).max(span.0), to_x(off).max(to_x(on) + 1.5).min(span.1 + 1.0));
        if b <= a {
            continue;
        }
        let y0 = (cy - bar * 0.5).clamp(inner.top(), inner.bottom() - bar);
        mesh.add_colored_rect(Rect::from_min_max(pos2(a, y0), pos2(b, y0 + bar)), shade);
    }
}

/// A diamond `half` high and wide either side of `c`.
fn diamond(mesh: &mut Mesh, c: Pos2, half: f32, ink: Color32) {
    let base = mesh.vertices.len() as u32;
    for p in [pos2(c.x, c.y - half), pos2(c.x + half, c.y), pos2(c.x, c.y + half), pos2(c.x - half, c.y)] {
        mesh.colored_vertex(p, ink);
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

impl App {
    /// The notes of a MIDI item drawn in `r` (the item's rect), between the screen columns
    /// `span`, into the frame's mesh.
    pub(crate) fn draw_notes(&self, mesh: &mut Mesh, item: &Item, r: Rect, span: (f32, f32), ink: Color32) {
        let Some(midi) = item.midi() else { return };
        let project = self.session.project();
        let heard = midi.heard(item.start, item.end(), &project.props.tempo);
        self.draw_note_bars(mesh, item, r, span, ink, heard.into_iter());
    }

    /// `notes` (on, off, the note) drawn in `r`, the rect of `item`, whose notes say how
    /// the height is shared: as bars, or as the drum grid's diamonds on a track with a drum
    /// map. A track with takes gives the notes it plays (`Track::played_midi`): cut where a
    /// cut between takes ended them, and from the cut where it picked them up.
    pub(crate) fn draw_note_bars(
        &self,
        mesh: &mut Mesh,
        item: &Item,
        r: Rect,
        span: (f32, f32),
        ink: Color32,
        notes: impl Iterator<Item = (f64, f64, Note)>,
    ) {
        let Some(midi) = item.midi() else { return };
        // Fitted to all the item's notes, hidden ones too, so that a note keeps its height
        // in every piece of it and through a trim.
        let inner = r.shrink2(eframe::egui::vec2(0.0, 2.0));
        let map = self.drum_map_of(item.id);
        let Some(fit) = Fit::new(&midi.clip.notes, map, inner) else { return };
        let to_x = |t: f64| r.left() + ((t - item.start) * self.pps) as f32;
        paint(mesh, &fit, to_x, span, ink, notes);
    }

    /// The notes a recording on `track` has heard so far, drawn in `r` (the recording's
    /// rect, starting at `from`) as the item they will make is drawn.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_live_notes(
        &self,
        mesh: &mut Mesh,
        track: &moody_model::Track,
        r: Rect,
        from: f64,
        span: (f32, f32),
        ink: Color32,
        notes: &[(f64, f64, Note)],
    ) {
        let inner = r.shrink2(eframe::egui::vec2(0.0, 2.0));
        let map = self.editor.maps.of_track(track);
        let pitches: Vec<Note> = notes.iter().map(|n| n.2).collect();
        let Some(fit) = Fit::new(&pitches, map, inner) else { return };
        let to_x = |t: f64| r.left() + ((t - from) * self.pps) as f32;
        paint(mesh, &fit, to_x, span, ink, notes.iter().copied());
    }

    /// What a track plays of its MIDI, for drawing, where that may differ from what each
    /// item holds (takes, or pieces that may carry on from each other); `None` when its
    /// items are drawn as they are.
    /// With `alone` a lane of the track that is heard alone: what that lane plays.
    pub(crate) fn played_for_drawing(
        &self,
        track: &moody_model::Track,
        alone: Option<moody_model::LaneId>,
    ) -> Option<moody_model::Played> {
        if !track.has_takes() && track.items().filter(|i| i.is_midi()).count() < 2 {
            return None;
        }
        let project = self.session.project();
        Some(track.played_midi(alone, &project.props.tempo)).filter(|p| !p.pieces.is_empty())
    }

    /// The lane of `track` that is heard alone (`S` in its header), if one of its lanes is.
    pub(crate) fn alone_on(&self, track: &moody_model::Track) -> Option<moody_model::LaneId> {
        self.session.view().audition.filter(|lane| track.lane(*lane).is_some())
    }
}

/// The notes of `played` that sound on into `item`, a piece that plays, from a piece it
/// carries on from: drawn in it too, so that a note held across such a cut is whole.
pub(crate) fn held_into<'a>(played: &'a moody_model::Played, item: &'a Item) -> impl Iterator<Item = (f64, f64, Note)> + 'a {
    const NEAR: f64 = 1e-6;
    let held = move |n: &&moody_model::PlayedNote| n.item != item.id && n.on < item.start - NEAR && n.off > item.start + NEAR;
    played.notes.iter().filter(held).map(|n| (n.on, n.off, n.note))
}

impl App {
    /// An `⌥`-press on empty space in the row of a track that takes MIDI: let
    /// go where it was, it makes an empty MIDI item there, a bar long, from the snapped time
    /// (DESIGN §5); a drag makes it as long as the stretch from there to the pointer.
    pub(super) fn press_draw_midi(&mut self, f: &super::Frame, p: eframe::egui::Pos2) -> bool {
        // `⌥` alone is the pencil (`#tools`).
        let pencil = f.mods.alt && !f.mods.shift && !f.mods.ctrl;
        if !pencil || !f.lanes.contains(p) || f.hits.item.is_some() {
            return false;
        }
        let Some(spot) = self.spot(p.y - f.lanes.top() + self.scroll_y) else { return false };
        if spot.lane.is_some() {
            return false;
        }
        let Some(track) = f.track_at(self, p) else { return false };
        if !self.session.project().track(track).is_some_and(moody_model::Track::takes_midi) {
            return false;
        }
        self.press_on(crate::gestures::lanes::EMPTY);
        let from = self.place_near(self.time_of(f.lanes, p.x), f.snap, &self.snap_points(false, false)).max(0.0);
        self.press = super::Press::DrawMidi { track, from, at: p, moved: false };
        true
    }

    /// A drag from that press: the item spans from where it was pressed to the snapped
    /// time under the pointer, either way, as a preview so that the whole is one undo step.
    /// Back where it began there is none.
    pub(super) fn drag_draw_midi(&mut self, p: eframe::egui::Pos2, lanes: eframe::egui::Rect, snap: bool) {
        let super::Press::DrawMidi { track, from, at, moved } = &mut self.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (track, from) = (*track, *from);
        self.does_live(crate::gestures::Kind::Drag, crate::gestures::CMD);
        let to = self.place_near(self.time_of(lanes, p.x), snap, &self.snap_points(false, false)).max(0.0);
        if (to - from).abs() < moody_model::MIN_ITEM_LEN {
            return self.session.cancel_preview();
        }
        let args = serde_json::json!({ "track": track.to_string(), "start": from.min(to), "len": (to - from).abs() });
        self.preview("item.add_midi", args);
    }

    /// Lets go of that press without a drag: the bar-long item, from the snapped time.
    pub(super) fn click_draw_midi(&mut self, track: moody_model::TrackId, from: f64) {
        self.does(crate::gestures::Kind::Click);
        self.act("item.add_midi", serde_json::json!({ "track": track.to_string(), "start": from }));
    }
}
