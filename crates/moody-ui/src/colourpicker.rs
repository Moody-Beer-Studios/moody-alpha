//! The colour picker of a track (the design page's `info`): the swatch before the name in
//! the inspector's title opens it, and so does "Set track colour…" in a header's menu. It
//! lists the theme's track colours, then twelve hues in three shades, then "Automatic",
//! the theme's colour for the track's place. A swatch pressed colours the selected tracks,
//! as `track.set_colour` does, in one undo step, and the picker closes. It lies over the
//! window until a colour is chosen, the swatch is pressed again, Escape, or a press beside it.

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::overlays as places;
use crate::kit::State;
use crate::kit::swatch::{self, GAP, SIDE};
use crate::pointer::Part;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, pos2, vec2};
use moody_model::TrackId;
use serde_json::json;

/// The hues of the grid, in degrees, and its shades as saturation and lightness: light,
/// middle, deep.
const HUES: [f32; 12] = [4.0, 24.0, 42.0, 58.0, 95.0, 140.0, 168.0, 192.0, 214.0, 240.0, 272.0, 318.0];
const SHADES: [(f32, f32); 3] = [(0.72, 0.76), (0.66, 0.62), (0.55, 0.44)];
const PAD: f32 = 10.0;
const HEAD_H: f32 = 24.0;
const LINE_H: f32 = 24.0;
/// Room between the theme's row, the grid and the line Automatic.
const BREAK: f32 = 10.0;

/// The width of the picker: the grid's twelve columns and the margins.
pub(crate) fn width() -> f32 {
    HUES.len() as f32 * (SIDE + GAP) - GAP + 2.0 * PAD
}

/// The colour of `hue` in `shade`, as `#rrggbb` bytes.
fn hsl(hue: f32, (s, l): (f32, f32)) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = hue / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The grid's colours, row by row.
pub(crate) fn grid() -> Vec<[u8; 3]> {
    SHADES.iter().flat_map(|shade| HUES.iter().map(move |hue| hsl(*hue, *shade))).collect()
}

pub(crate) fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[derive(Default)]
pub(crate) struct ColourPicker {
    /// The corner it hangs from, while it is open.
    open: Option<Pos2>,
    hover: Option<Pos2>,
    /// A press closed it this frame: the swatch that opened it, pressed, leaves it closed.
    closed: bool,
}

/// Where the parts of the open picker are.
#[derive(Clone, Debug, PartialEq)]
pub struct ColourPickerLayout {
    pub rect: Rect,
    /// The tracks it colours: the selected ones.
    pub tracks: Vec<TrackId>,
    pub heading: Rect,
    /// Every swatch, with its colour: the theme's first, then the grid row by row.
    pub swatches: Vec<(Rect, [u8; 3])>,
    /// The line that gives the tracks back their automatic colour.
    pub automatic: Rect,
}

impl App {
    /// The selected tracks, in the order of the tracks.
    fn coloured(&self) -> Vec<TrackId> {
        let selected = &self.session.view().selection.tracks;
        self.session.project().tracks_flat().iter().map(|(t, _)| t.id).filter(|id| selected.contains(id)).collect()
    }

    /// Where the open picker's parts are; none while it is closed or no track is selected.
    pub fn colour_picker_layout(&self) -> Option<ColourPickerLayout> {
        let at = self.colour_picker.open?;
        let tracks = self.coloured();
        if tracks.is_empty() {
            return None;
        }
        let theme = self.theme.tracks.len().min(HUES.len());
        let w = width();
        let h = PAD + HEAD_H + SIDE + BREAK + SHADES.len() as f32 * (SIDE + GAP) - GAP + BREAK + LINE_H + PAD * 0.5;
        // Hanging from where it was opened, over the inspector too; where it would run out
        // of the timeline's right or bottom edge, as far in as it fits.
        let window = self.window;
        let x = at.x.min(window.right() - 6.0 - w).max(6.0);
        let y = at.y.min(window.bottom() - 6.0 - h).max(6.0);
        let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let heading = Rect::from_min_size(rect.min + vec2(PAD, PAD * 0.5), vec2(w - 2.0 * PAD, HEAD_H));
        let cell = |col: usize, top: f32| {
            Rect::from_min_size(pos2(rect.left() + PAD + col as f32 * (SIDE + GAP), top), vec2(SIDE, SIDE))
        };
        let mut swatches: Vec<(Rect, [u8; 3])> = (0..theme).map(|n| (cell(n, heading.bottom()), self.theme.palette(n))).collect();
        let top = heading.bottom() + SIDE + BREAK;
        for (n, colour) in grid().into_iter().enumerate() {
            let (row, col) = (n / HUES.len(), n % HUES.len());
            swatches.push((cell(col, top + row as f32 * (SIDE + GAP)), colour));
        }
        let below = top + SHADES.len() as f32 * (SIDE + GAP) - GAP + BREAK * 0.5;
        let automatic = Rect::from_min_size(pos2(rect.left(), below), vec2(w, LINE_H));
        Some(ColourPickerLayout { rect, tracks, heading, swatches, automatic })
    }

    /// Opens the picker hanging from `at`, or leaves it closed when a press on what opens
    /// it has just closed it.
    pub(crate) fn toggle_colour_picker(&mut self, at: Pos2) {
        if !std::mem::take(&mut self.colour_picker.closed) {
            self.colour_picker.open = Some(at);
        }
    }

    /// Closes the picker; whether it was open.
    pub(crate) fn close_colour_picker(&mut self) -> bool {
        self.colour_picker.open.take().is_some()
    }

    /// Takes the pointer in the picker, before the parts under it: a press on a swatch
    /// colours the tracks, one beside the picker closes it and goes on to what it lands on.
    pub(crate) fn colour_picker_pointer(&mut self) {
        self.colour_picker.closed = false;
        let Some(layout) = self.colour_picker_layout() else {
            (self.colour_picker.open, self.colour_picker.hover) = (None, None);
            return;
        };
        let pointer = self.pointer_in(Part::ColourPicker, layout.rect);
        self.colour_picker.hover = pointer.over;
        if pointer.over.is_some() && pointer.secondary {
            self.did(places::COLOURS_REST, Kind::Right);
            return;
        }
        let Some(p) = pointer.press() else {
            if pointer.pressed {
                (self.colour_picker.open, self.colour_picker.closed) = (None, true);
            }
            return;
        };
        let colour = match () {
            _ if layout.automatic.contains(p) => Some("none".to_string()),
            _ => layout.swatches.iter().find(|(r, _)| r.expand(GAP * 0.5).contains(p)).map(|(_, c)| hex(*c)),
        };
        let Some(colour) = colour else { return self.press_on(places::COLOURS_REST) };
        let place = if colour == "none" { places::COLOURS_AUTOMATIC } else { places::COLOURS_SWATCH };
        self.did(place, Kind::Click);
        self.colour_picker.open = None;
        // What it colours is what it was opened on: the selection, as it is.
        self.session.view_mut().selection.tracks = layout.tracks.iter().copied().collect();
        self.act("track.set_colour", json!({ "colour": colour }));
    }

    /// Draws the open picker over the window's parts.
    pub(crate) fn colour_picker_ui(&mut self, ctx: &egui::Context) {
        let Some(layout) = self.colour_picker_layout() else { return };
        let project = self.session.project();
        let flat = project.tracks_flat();
        let own: Vec<Option<moody_model::Colour>> =
            layout.tracks.iter().filter_map(|id| project.track(*id)).map(|t| t.props.colour).collect();
        // The colour in force, when the tracks share one; none for the automatic one.
        let shared = own.windows(2).all(|w| w[0] == w[1]).then(|| own[0]);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("colour-picker")));
        let t = &self.theme;
        crate::kit::menu::frame(&painter, t, layout.rect);
        let small = FontId::proportional(10.0);
        let mid = layout.heading.center().y;
        let names = match layout.tracks.as_slice() {
            [one] => project.track(*one).map_or_else(String::new, |t| t.props.name.clone()),
            many => format!("{} tracks", many.len()),
        };
        let hover = self.colour_picker.hover;
        let pointed = layout.swatches.iter().find(|(r, _)| hover.is_some_and(|p| r.expand(GAP * 0.5).contains(p)));
        // While the pointer is on a swatch the heading says its colour as it is written.
        let said = pointed.map(|(_, c)| hex(*c));
        let tag = said.as_deref().map(|said| {
            painter.text(pos2(layout.heading.right(), mid), Align2::RIGHT_CENTER, said, FontId::monospace(10.0), t.dim)
        });
        let room = tag.map_or(layout.heading.right(), |r| r.left() - 8.0) - layout.heading.left();
        let heading = crate::scroll::fitted(&painter, format!("Colour of {names}"), small.clone(), t.dim, room);
        painter.galley(pos2(layout.heading.left(), mid - heading.size().y * 0.5), heading, t.dim);
        for (rect, colour) in &layout.swatches {
            let current = shared.flatten().is_some_and(|c| [c.0, c.1, c.2] == *colour);
            let state = if pointed.is_some_and(|(r, _)| r == rect) { State::Hover } else { State::Rest };
            swatch::swatch(&painter, t, *rect, *colour, current, state);
        }
        // Automatic: the theme's colour for the first track's place.
        let line = layout.automatic;
        painter.hline(line.x_range().shrink(PAD * 0.5), line.top(), egui::Stroke::new(1.0, t.line));
        let row = line.with_min_y(line.top() + 2.0);
        if hover.is_some_and(|p| line.contains(p)) {
            crate::kit::menu::lit(&painter, t, row);
        }
        let n = flat.iter().position(|(tr, _)| tr.id == layout.tracks[0]).unwrap_or(0);
        let small_swatch = Rect::from_center_size(pos2(line.left() + PAD + 6.0, row.center().y), vec2(12.0, 12.0));
        let automatic = shared == Some(None);
        swatch::swatch(&painter, t, small_swatch, t.palette(n), automatic, State::Rest);
        let at = pos2(small_swatch.right() + 8.0, row.center().y);
        painter.text(at, Align2::LEFT_CENTER, "Automatic", FontId::proportional(12.0), t.text);
        let note = pos2(line.right() - PAD, row.center().y);
        painter.text(note, Align2::RIGHT_CENTER, "by its place", small, t.faint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_twelve_hues_in_three_shades_lightest_first() {
        let grid = grid();
        assert_eq!(grid.len(), 36);
        let light = |c: [u8; 3]| c.iter().map(|v| *v as u32).sum::<u32>();
        assert!((0..12).all(|n| light(grid[n]) > light(grid[n + 12]) && light(grid[n + 12]) > light(grid[n + 24])));
        assert_eq!(hex(hsl(0.0, (1.0, 0.5))), "#ff0000");
        assert_eq!(hex(hsl(240.0, (1.0, 0.5))), "#0000ff");
    }
}
