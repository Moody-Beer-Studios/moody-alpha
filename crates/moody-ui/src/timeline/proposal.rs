//! The ghost of a proposal (O-6): while a conversation with a proposal not yet applied is
//! open, the lanes show what it would change, as `App::poll_ghost` worked it out on a fork.
//! An item it changes, moves or adds is drawn where it would be, washed and outlined in
//! the accent with a dashed line, its waveform or notes as they would be; one it removes is
//! hatched where it is. Each says so in a tag. Nothing takes the pointer.

use super::draw::Paint;
use crate::app::App;
use crate::assistant::GhostItem;
use eframe::egui::{Align2, FontId, Mesh, Rect, Shape, Stroke, pos2, vec2};

/// The tags, and how wide a ghost must be to have one.
pub(crate) const PROPOSED: &str = "proposed";
pub(crate) const REMOVED: &str = "removed";
const TAG_ROOM: f32 = 64.0;

impl App {
    /// The rect a ghost's item would be drawn in, as an item is: in its track's own row, or
    /// in its lane's row while the lanes are shown. None for a track not drawn.
    fn ghost_rect(&self, d: &Paint, g: &GhostItem) -> Option<Rect> {
        let lanes = d.f.lanes;
        let at = d.f.rows.iter().position(|(id, _)| *id == g.track)?;
        let place = d.geometry.get(at)?;
        let top = lanes.top() + place.top - self.scroll_y;
        let (y0, y1) = match place.lanes.iter().position(|l| *l == g.lane) {
            Some(k) => {
                let y = top + place.lane_top(k) - place.top;
                (y, y + place.lane_h(k))
            }
            None => {
                let drop = self.session.project().track(g.track).map_or(0.0, super::own_drop);
                (top + drop, top + place.h)
            }
        };
        let (x0, x1) = (d.to_x(g.item.start), d.to_x(g.item.end()));
        Some(Rect::from_min_max(pos2(x0, y0 + 2.0), pos2(x1 - 1.0, y1 - 3.0)))
    }

    /// Over the items and under the playhead.
    pub(super) fn draw_proposal_ghost(&self, d: &Paint) {
        let Some(ghost) = &self.assistant.ghost else { return };
        let (t_left, t_right) = d.times();
        let accent = self.theme.accent;
        let mut mesh = Mesh::default();
        let mut tags = Vec::new();
        for g in ghost.items.iter().filter(|g| g.item.end() > t_left && g.item.start < t_right) {
            let Some(r) = self.ghost_rect(d, g) else { continue };
            if !r.intersects(d.f.lanes) {
                continue;
            }
            if g.gone {
                crate::mediapanel::hatch(&d.lane_clip, r.shrink(1.0), accent.gamma_multiply(0.45));
            } else {
                d.lane_clip.rect_filled(r, 4.0, accent.gamma_multiply(0.12));
                let span = (r.left().max(d.f.lanes.left()).floor(), r.right().min(d.f.lanes.right()));
                self.draw_wave(&mut mesh, &g.item, r, span, accent.gamma_multiply(0.6));
            }
            let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            d.lane_clip.extend(Shape::dashed_line(&corners, Stroke::new(1.0, accent), 4.0, 3.0));
            if r.width() >= TAG_ROOM && r.height() >= 16.0 {
                tags.push((r, if g.gone { REMOVED } else { PROPOSED }));
            }
        }
        d.lane_clip.add(Shape::mesh(mesh));
        // The tags over the waveforms, at the ghost's top right, on the lane's colour.
        let font = FontId::proportional(10.0);
        for (r, tag) in tags {
            let clip = d.lane_clip.with_clip_rect(r.intersect(d.f.lanes));
            let at = pos2(r.right().min(d.f.lanes.right()) - 5.0, r.top() + 3.0);
            let galley = clip.layout_no_wrap(tag.to_string(), font.clone(), accent);
            let back = Rect::from_min_size(at - vec2(galley.size().x, 0.0), galley.size()).expand2(vec2(3.0, 1.0));
            clip.rect_filled(back, 3.0, self.theme.lane);
            clip.text(at, Align2::RIGHT_TOP, tag, font.clone(), accent);
        }
    }
}
