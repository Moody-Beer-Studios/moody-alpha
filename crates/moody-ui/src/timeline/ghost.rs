//! Files dragged over the timeline and dropped on it: while they hover, a ghost of what
//! each would bring in and where, found as the drop finds it (`import::Landing`).

use super::Frame;
use crate::app::App;
use crate::gestures::{Kind, lanes};
use crate::import::{Ghost, Onto, Probe, UNKNOWN_SECS};
use crate::panel::Lower;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, pos2};
use moody_model::TrackId;
use std::path::{Path, PathBuf};
use std::time::Duration;

impl App {
    /// Where the pointer is while files are dragged and dropped. The real window asks the
    /// system: winit tells egui nothing of the pointer during a drag from the Finder.
    fn drag_pointer(&self, ctx: &egui::Context, f: &Frame) -> Option<Pos2> {
        #[cfg(target_os = "macos")]
        if self.finder {
            return crate::picker::pointer_in_window(ctx).or(f.hover);
        }
        let _ = ctx;
        f.hover
    }

    /// The time and the track a file let go at `p` goes to: in the lanes, the time and the
    /// track under it; elsewhere, the playhead.
    fn drop_place(&self, f: &Frame, p: Option<Pos2>) -> (f64, Option<TrackId>) {
        match p.filter(|p| f.lanes.contains(*p)) {
            Some(p) => (self.place_near(self.time_of(f.lanes, p.x), f.snap, &self.snap_points(false, true)), f.track_at(self, p)),
            None => (self.cursor(), None),
        }
    }

    /// Files dropped on the timeline, each where `drop_place` says; an undo step each, and
    /// a question first for a MIDI file with a tempo map of its own.
    pub(super) fn import_dropped(&mut self, ui: &egui::Ui, f: &Frame) {
        let dropped = self.take_dropped(crate::pointer::Part::Timeline);
        if dropped.is_empty() {
            return;
        }
        let pointer = self.drag_pointer(ui.ctx(), f).filter(|p| f.rect.contains(*p));
        let in_lanes = pointer.is_some_and(|p| f.lanes.contains(p));
        self.did(if in_lanes { lanes::LANE_ROW } else { lanes::OUTSIDE }, Kind::Drop);
        let (at, track) = self.drop_place(f, pointer);
        self.import_files(dropped.iter().map(|file| file.path().to_path_buf()).collect(), at, track, None);
    }

    /// While files hover over the window: their ghosts, where they would land now. A file
    /// still being read shows at a length of its own; one that cannot be imported, nothing.
    pub(super) fn hover_imports(&mut self, ui: &egui::Ui, f: &Frame) {
        let hovered: Vec<PathBuf> = self.hand.files_over().to_vec();
        self.probe_hovered(&hovered);
        self.imports.ghosts.clear();
        if hovered.is_empty() {
            return;
        }
        // The system is asked for the pointer each frame, and the files are read meanwhile.
        ui.ctx().request_repaint_after(Duration::from_millis(30));
        let pointer = self.drag_pointer(ui.ctx(), f);
        // Over the Media panel a file relinks: it imports nothing.
        // Over a convolution's, a cab's, an amp's or a Sampler's picture, or a pad, it is what it plays.
        let taken = |p: Pos2| self.file_taker_at(p).is_some() || self.pad_at(p).is_some();
        if pointer.is_some_and(|p| self.zone.of(Lower::Media).contains(p) || taken(p)) {
            return;
        }
        let (at, track) = self.drop_place(f, pointer.filter(|p| f.rect.contains(*p)));
        let mut files = Vec::new();
        for path in &hovered {
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let found = match self.imports.probes.get(path) {
                Some(Probe::Audio(secs)) => vec![self.audio_landing(path, *secs, at, track)],
                Some(Probe::Midi(song)) => self.midi_landings(path, song, at, track, None),
                Some(Probe::Reading) => vec![self.unread_landing(path, at, track)],
                Some(Probe::Refused) | None => Vec::new(),
            };
            files.push((name, found));
        }
        let rows = self.track_rows();
        let (lanes, scroll_t, pps) = (f.lanes, self.scroll_t, self.pps);
        let x = |t: f64| lanes.left() + ((t - scroll_t) * pps) as f32;
        let landings: Vec<(String, crate::import::Landing)> =
            files.iter().flat_map(|(name, found)| found.iter().map(|l| (name.clone(), l.clone()))).collect();
        // New tracks all go to one place, as all the files go onto one track: under it, where
        // a later file's go before an earlier one's, or at the end, after them.
        let firsts: Vec<usize> = files.iter().scan(0, |n, (_, found)| Some(std::mem::replace(n, *n + found.len()))).collect();
        let mut blocks: Vec<Vec<usize>> = files
            .iter()
            .zip(&firsts)
            .map(|((_, found), first)| {
                (0..found.len()).map(|k| first + k).filter(|n| matches!(landings[*n].1.onto, Onto::New { .. })).collect()
            })
            .collect();
        if landings.iter().any(|(_, l)| matches!(l.onto, Onto::New { under: Some(_), .. })) {
            blocks.reverse();
        }
        let order: Vec<usize> = blocks.into_iter().flatten().collect();
        let base = landings.iter().find_map(|(_, l)| match l.onto {
            Onto::New { under, .. } => Some(self.new_row_top(&rows, under)),
            Onto::Track(_) => None,
        });
        for (n, (name, landing)) in landings.iter().enumerate() {
            let (top, h, row_name) = match &landing.onto {
                Onto::Track(id) => match rows.iter().find(|r| r.track == *id) {
                    Some(r) => (r.top, r.h, None),
                    None => continue,
                },
                Onto::New { name, .. } => {
                    let k = order.iter().position(|m| *m == n).unwrap_or_default();
                    (base.unwrap_or_default() + k as f32 * self.track_h, self.track_h, Some(name.clone()))
                }
            };
            let y0 = lanes.top() + top - self.scroll_y;
            let item = Rect::from_min_max(pos2(x(landing.start), y0), pos2(x(landing.start + landing.len), y0 + h));
            let row = row_name
                .map(|name| (Rect::from_min_max(pos2(lanes.left() - self.header_w, y0), pos2(lanes.right(), y0 + h)), name));
            self.imports.ghosts.push(Ghost { name: name.clone(), item, row });
        }
    }

    /// A file not read yet: where it would go as one item of a length of its own.
    fn unread_landing(&self, path: &Path, at: f64, track: Option<TrackId>) -> crate::import::Landing {
        let mut landing = self.audio_landing(path, UNKNOWN_SECS, at, track);
        let takes_midi = |id: &TrackId| self.session.project().track(*id).is_some_and(moody_model::Track::takes_midi);
        if crate::midifile::is_midi_file(path) && track.filter(takes_midi).is_none() {
            let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            landing.onto = Onto::New { name, under: None };
        }
        landing
    }

    /// Where a new track would appear, from the top of the first track: right under the
    /// rows of `under` and what is inside it, or under them all.
    fn new_row_top(&self, rows: &[crate::takes::Row], under: Option<TrackId>) -> f32 {
        let end = rows.last().map_or(0.0, |r| r.top + r.total());
        let Some(at) = under.and_then(|id| rows.iter().position(|r| r.track == id)) else { return end };
        let depth = rows[at].depth;
        rows.iter().skip(at + 1).find(|r| r.depth <= depth).map_or(end, |r| r.top)
    }

    /// The ghosts, over the items and under the playhead. A new track's row covers the
    /// rows it would push down, as an empty header with its name and an empty lane; an item
    /// covers what it would lie over, outlined, with the file's name.
    pub(super) fn draw_import_ghosts(&self, painter: &egui::Painter, f: &Frame) {
        let lanes = painter.with_clip_rect(f.lanes);
        let heads = painter
            .with_clip_rect(Rect::from_min_max(pos2(f.rect.left(), f.lanes.top()), pos2(f.lanes.left(), f.lanes.bottom())));
        let wash = self.theme.accent.gamma_multiply(0.1);
        for ghost in &self.imports.ghosts {
            if let Some((row, name)) = &ghost.row {
                let (y0, y1) = (row.top(), row.bottom() - 1.0);
                let head = Rect::from_min_max(pos2(row.left(), y0), pos2(f.lanes.left() - 1.0, y1));
                heads.rect_filled(head, 0.0, self.theme.panel);
                heads.rect_filled(head, 0.0, wash);
                heads.text(
                    pos2(head.left() + 26.0, y0 + 14.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(14.0),
                    self.theme.dim,
                );
                let lane = Rect::from_min_max(pos2(f.lanes.left(), y0), pos2(row.right(), y1));
                lanes.rect_filled(lane, 0.0, self.theme.lane);
                lanes.rect_filled(lane, 0.0, wash);
            }
            let item = ghost.item;
            let r = Rect::from_min_max(pos2(item.left(), item.top() + 2.0), pos2(item.right() - 1.0, item.bottom() - 3.0));
            lanes.rect_filled(r, 4.0, self.theme.lane);
            lanes.rect_filled(r, 4.0, self.theme.accent.gamma_multiply(0.25));
            lanes.rect_stroke(r, 4.0, Stroke::new(1.0, self.theme.accent), egui::StrokeKind::Inside);
            let clip = lanes.with_clip_rect(r.intersect(f.lanes));
            clip.text(
                pos2(r.left() + 6.0, r.top() + 4.0),
                Align2::LEFT_TOP,
                &ghost.name,
                FontId::proportional(11.0),
                self.theme.text,
            );
        }
    }
}
