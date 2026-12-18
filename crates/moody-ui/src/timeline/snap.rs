//! Where a time snaps to: the grid, which follows zoom, and the points a drag is drawn to.

use crate::app::App;
use moody_model::{Item, ItemId};

impl App {
    /// Whether a drag snaps with `cmd` held: `⌘` does the opposite of the top bar's switch,
    /// suspending snap while it is on and snapping while it is off.
    pub(crate) fn snaps(&self, cmd: bool) -> bool {
        (self.settings.text("snap") == "off") == cmd
    }

    /// Snap grid follows zoom: the finest power-of-two division of the beat (down to a
    /// sixteenth of it) whose lines are still at least 12 points apart, at the tempo where
    /// the view starts. In quarter-note beats.
    pub(crate) fn snap_grid(&self) -> f64 {
        self.grid_at(self.pps, self.scroll_t)
    }

    /// The grid `snap_grid` gives a view of `pps` points per second starting at `scroll_t`:
    /// the editor's view has a zoom of its own.
    pub(crate) fn grid_at(&self, pps: f64, scroll_t: f64) -> f64 {
        let tempo = self.tempo();
        let at = tempo.beat_at(scroll_t.max(0.0));
        let beat_secs = 60.0 / tempo.bpm_at(at);
        let mut grid = 4.0 / tempo.signature_at_bar(tempo.bar_at(at).0).beat_unit as f64 / 16.0;
        while grid * beat_secs * pps < 12.0 {
            grid *= 2.0;
        }
        grid
    }

    /// `t` on the snap grid, or as it is with snap suspended. The grid starts again at
    /// every bar line; coarser than a bar, it is whole groups of bars.
    pub(crate) fn place(&self, t: f64, snap: bool) -> f64 {
        self.place_on(t, snap, self.snap_grid())
    }

    /// `t` on a grid of `grid` beats, as `place` puts it on the snap grid.
    pub(crate) fn place_on(&self, t: f64, snap: bool, grid: f64) -> f64 {
        if !snap {
            return t.max(0.0);
        }
        let tempo = self.tempo();
        let (bar, within) = tempo.bar_at(tempo.beat_at(t));
        let len = tempo.signature_at_bar(bar).bar_beats();
        let beat = if grid < len {
            tempo.beat_of_bar(bar) + ((within / grid).round() * grid).min(len)
        } else {
            let bars = (grid / len).round();
            tempo.beat_of_bar((((bar as f64 + within / len) / bars).round() * bars).max(0.0) as u32)
        };
        tempo.secs_at(beat).max(0.0)
    }

    /// What a drag or a click is drawn to besides the grid: the edges of items, their
    /// transients while they are shown (D-8), and the playhead when `cursor` says so and it
    /// is standing still. With `moving`, the
    /// selected items are left out, since they are what is being dragged.
    pub(crate) fn snap_points(&self, moving: bool, cursor: bool) -> Vec<f64> {
        // What a drag moves, with what the edit groups reach (D-7).
        let selection = &self.session.group_selection();
        // During a drag, the project as it was before it (`App::rest`).
        let project = self.rest.as_ref().filter(|_| self.session.previewing()).unwrap_or(self.session.project());
        // What cannot be seen is not snapped to.
        let tracks = self.session.view().shown_tracks(project);
        let selected = |id: &ItemId| selection.items.contains(id);
        let items: Vec<&Item> =
            tracks.iter().flat_map(|(track, _)| track.items()).filter(|item| !(moving && selected(&item.id))).collect();
        let mut points: Vec<f64> = items.iter().flat_map(|item| [item.start, item.end()]).collect();
        for item in items {
            points.extend(self.shown_transients(item));
        }
        if cursor && !self.playing {
            points.push(self.cursor());
        }
        points
    }

    /// The transients of `item` while transients are shown, else none: an edge trimmed
    /// is drawn to those of its own item, which stay put while it moves.
    pub(crate) fn shown_transients(&self, item: &Item) -> Vec<f64> {
        match self.session.view().transients_shown {
            true => self.session.transients(item).unwrap_or_default(),
            false => Vec::new(),
        }
    }

    /// The point nearest to `t` that is within reach of it on screen (the snap distance setting).
    pub(crate) fn magnet(&self, t: f64, points: &[f64]) -> Option<f64> {
        let near = points.iter().copied().filter(|p| (p - t).abs() * self.pps <= self.settings.num("snap_distance"));
        near.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
    }

    /// `t` on the nearest of `points` when one is within reach, else on the snap grid; as
    /// it is with snap suspended.
    pub(crate) fn place_near(&self, t: f64, snap: bool, points: &[f64]) -> f64 {
        match self.magnet(t, points).filter(|_| snap) {
            Some(point) => point,
            None => self.place(t, snap),
        }
    }

    /// Where an item that starts at `orig.start` goes when dragged by `dt`: either end of
    /// it may be drawn to a point, the nearer one winning, else its grid point (its anchor,
    /// or its start) to the grid.
    pub(crate) fn moved_start(&self, orig: &Item, dt: f64, snap: bool) -> f64 {
        self.moved_span_from(orig.start, orig.len, orig.grid_point() - orig.start, dt, snap)
    }

    /// As `moved_start`, for anything that starts at `start` and is `len` long.
    pub(crate) fn moved_span(&self, start: f64, len: f64, dt: f64, snap: bool) -> f64 {
        self.moved_span_from(start, len, 0.0, dt, snap)
    }

    /// As `moved_span`, for something that meets the grid `anchor` seconds after its start.
    fn moved_span_from(&self, start: f64, len: f64, anchor: f64, dt: f64, snap: bool) -> f64 {
        let points = self.snap_points(true, true);
        let raw = start + dt;
        let pulls = [raw, raw + len].map(|edge| self.magnet(edge, &points).map(|point| point - edge));
        let pull = pulls.into_iter().flatten().min_by(|a, b| a.abs().total_cmp(&b.abs())).filter(|_| snap);
        match (pull, snap) {
            (Some(pull), _) => (raw + pull).max(0.0),
            (None, true) => (self.place(raw + anchor, true) - anchor).max(0.0),
            (None, false) => raw.max(0.0),
        }
    }
}
