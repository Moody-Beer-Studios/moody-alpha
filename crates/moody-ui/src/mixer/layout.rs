//! Where the mixer's strips are: the sections every strip shares, the folders' groups,
//! and the scroll that keeps them whole.

use super::*;

impl App {
    pub(super) fn mixer_layout_in(&self, zone: Rect) -> MixerLayout {
        let project = self.session.project();
        // The mixer follows the track list's hiding (T-8), not its folding.
        // In Path, those the selection's sound goes through, hidden or not.
        let (flat, why): (Vec<(&Track, usize)>, Vec<Option<&'static str>>) = match self.mixer.shows {
            Shows::Shown => (self.session.view().shown_tracks(project), Vec::new()),
            Shows::Path => path_tracks(project, &self.mixer.path).into_iter().map(|(t, depth, why)| ((t, depth), why)).unzip(),
        };
        let master_fx = project.props.master.fx.len();

        // The sections are as tall in every strip, so that the strips line up.
        let top = zone.top() + ABOVE;
        let bottom = zone.bottom() - BELOW;
        let most_fx = flat.iter().map(|(t, _)| t.props.fx.len()).chain([master_fx]).max().unwrap_or(0);
        let most_sends = flat.iter().map(|(t, _)| t.props.sends.len()).max().unwrap_or(0);
        let budget = strip_budget(bottom - top, most_fx, most_sends);

        let monitor_rect =
            Rect::from_min_max(pos2(zone.right() - GAP - crate::audio::MONITOR_W, top), pos2(zone.right() - GAP, bottom));
        let master_right = monitor_rect.left() - GAP;
        let master_rect = Rect::from_min_max(pos2(master_right - STRIP_W, top), pos2(master_right, bottom));
        // In Path the master is a strip of the path only when some of it goes there: a
        // track at the top with no outputs of its own.
        let master_shown = match self.mixer.shows {
            Shows::Shown => true,
            Shows::Path => flat.iter().any(|(t, depth)| *depth == 0 && t.props.output.is_none()),
        };
        let before_master = if master_shown { master_rect.left() } else { master_right + GAP };
        // The detail column stands between the strips and the master: whatever is open in
        // it, the master and the monitor stay beside it, and the strips give up the width.
        let open = self.mixer.open_fx.filter(|fx| self.find_fx(*fx).is_some());
        let column = open
            .map(|fx| Rect::from_min_max(pos2(before_master - GAP - self.panel_w(fx), top), pos2(before_master - GAP, bottom)));
        let params = open.zip(column).map(|(fx, rect)| {
            let mut params = self.params_layout(fx, rect);
            let button = |n: f32| {
                let centre = pos2(rect.right() - 16.0 - n * 22.0, rect.top() + PARAMS_HEAD * 0.5 + 2.0);
                Rect::from_center_size(centre, vec2(20.0, 20.0))
            };
            (params.close, params.to_window) = (Some(button(0.0)), Some(button(1.0)));
            params
        });
        // What scrolls stands apart from what does not, past a line.
        let apart = 3.0 * GAP;
        let area_right = column.map_or(before_master, |c| c.left()) - apart;
        let area = Rect::from_min_max(zone.min, pos2(area_right, zone.bottom()));

        // A folder's group runs from its strip over all of its tracks', and reaches out
        // further the more groups it holds, so that nested ones show inside each other.
        let groups: Vec<(usize, usize, f32)> = flat
            .iter()
            .enumerate()
            .filter(|(_, (t, _))| !t.children.is_empty())
            .map(|(i, (_, depth))| {
                let end = (i + 1..flat.len()).take_while(|j| flat[*j].1 > *depth).last().unwrap_or(i);
                let deepest =
                    flat[i..=end].iter().filter(|(t, _)| !t.children.is_empty()).map(|(_, d)| *d).max().unwrap_or(*depth);
                (i, end, PAD * (deepest - depth + 1) as f32)
            })
            .collect();
        let reach_out =
            |pick: &dyn Fn(&(usize, usize, f32)) -> bool| groups.iter().filter(|g| pick(g)).map(|g| g.2).fold(0.0, f32::max);
        // Where each strip is along what scrolls, from the area's left edge: a strip's span
        // starts where the one before it ends, so that revealed at the left, its group's
        // edge comes with it.
        let mut lefts = Vec::new();
        let mut spans = Vec::new();
        let mut x = GAP;
        for i in 0..flat.len() {
            let start = if i == 0 { 0.0 } else { x };
            x += reach_out(&|g| g.0 == i);
            if i > 0 {
                x += GAP + reach_out(&|g| g.1 == i - 1);
            }
            lefts.push(x);
            spans.push((start, x + STRIP_W));
            x += STRIP_W;
        }
        if let Some(last) = flat.len().checked_sub(1) {
            x += reach_out(&|g| g.1 == last);
        }
        let content_w = x + GAP;
        let spans = crate::scroll::Spans { spans, total: content_w };
        let offset = spans.offset(area.width(), self.mixer.scroll_x);
        let mut strips = Vec::new();
        for (n, ((track, _), left)) in flat.iter().zip(&lefts).enumerate() {
            let x = area.left() + left - offset;
            let rect = Rect::from_min_max(pos2(x, top), pos2(x + STRIP_W, bottom));
            // In sight, though an edge may cut it.
            let shown = rect.right() > area.left() + 0.01 && rect.left() < area.right() - 0.01;
            let mut strip = self.strip_layout(rect, Some(track), budget, shown);
            strip.why = why.get(n).copied().flatten();
            strips.push(strip);
        }
        let line = crate::panel::line(zone);
        // Under the panel's line: a group once reached up over its buttons.
        let groups = groups
            .iter()
            .map(|(start, end, out)| {
                let rect = Rect::from_min_max(
                    pos2(strips[*start].rect.left() - out, crate::panel::bar_bottom(line) + 2.0),
                    pos2(strips[*end].rect.right() + out, zone.bottom() - 6.0),
                );
                (flat[*start].0.id, rect)
            })
            .collect();
        // The monitor lines its fader up with the master's, drawn or not.
        let master = self.strip_layout(master_rect, None, budget, true);
        let master_fader = master.fader;
        if master_shown {
            strips.push(master);
        }
        let monitor_fx: Vec<FxId> = self.monitor_fx().iter().map(|s| s.id).collect();
        let monitor = crate::audio::MonitorLayout::new(
            monitor_rect,
            master_fader,
            (LEVEL_H, NAME_H, MIN_FADER),
            &monitor_fx,
            self.mixer.monitor_scroll,
        );
        let button =
            |n: f32, w: f32| Rect::from_min_size(pos2(line.left() + n, line.top() + 1.0), vec2(w, crate::panel::BUTTON_H));
        let shows = [button(0.0, 52.0), button(55.0, 44.0)];
        let close = crate::panel::close_rect(line);
        MixerLayout {
            zone,
            grip: self.grip_of(Lower::Mixer, zone),
            line,
            shows,
            window: crate::panel::window_rect(line),
            close,
            area,
            strips,
            groups,
            params,
            monitor,
            content_w,
            scroll_x: self.mixer.scroll_x,
            spans: spans.spans,
        }
    }

    fn strip_layout(&self, rect: Rect, track: Option<&Track>, budget: Budget, shown: bool) -> StripLayout {
        let (left, right) = (rect.left() + 4.0, rect.right() - 4.0);
        let row = |y: f32| Rect::from_min_max(pos2(left, y), pos2(right, y + ROW_H));
        let mut y = rect.top() + 6.0;
        let eq = match budget.eq {
            true => {
                let eq = Rect::from_min_max(pos2(left, y), pos2(right, y + fxview::THUMB_H));
                y = eq.bottom() + 4.0;
                eq
            }
            false => Rect::NOTHING,
        };
        let fx_rows = budget.fx_rows;
        let chain = chain_of(self, track.map(|t| t.id));
        let shown_fx = chain.len().min(fx_rows - 1);
        let scrolled = self.mixer.fx_scroll.get(&track.map(|t| t.id)).copied().unwrap_or(0.0);
        let fx_first = ((scrolled / ROW_H).round().max(0.0) as usize).min(chain.len() - shown_fx);
        let slots = chain[fx_first..fx_first + shown_fx].iter().enumerate();
        let fx = slots.map(|(n, slot)| (slot.id, row(y + n as f32 * ROW_H))).collect();
        let fx_hidden = chain.len() - shown_fx;
        let fx_add = row(y + shown_fx as f32 * ROW_H);
        let fx_area = Rect::from_min_max(pos2(left, y), pos2(right, y + fx_rows as f32 * ROW_H));
        y = fx_area.bottom() + 4.0;
        let (sends, send_add, sends_summary) = match track {
            // Folded: a line that counts them, with its "+" at the end.
            Some(track) if budget.folded && !track.props.sends.is_empty() => {
                let line = row(y);
                let add = Rect::from_min_max(pos2(line.right() - 16.0, line.top()), line.max);
                (Vec::new(), Some(add), Some(line.with_max_x(add.left())))
            }
            Some(track) => {
                let shown = track.props.sends.len().min(budget.send_rows - 1);
                let sends = track.props.sends[..shown].iter().enumerate().map(|(n, s)| (s.id, row(y + n as f32 * ROW_H)));
                (sends.collect(), Some(row(y + shown as f32 * ROW_H)), None)
            }
            None => (Vec::new(), None, None),
        };
        y += budget.send_rows as f32 * ROW_H + 6.0;
        // A track's row ends in its format; the master's is all output.
        let format = track.map(|_| Rect::from_min_max(pos2(right - FORMAT_W, y), pos2(right, y + ROW_H)));
        let output = format.map_or(row(y), |f| Rect::from_min_max(pos2(left, y), pos2(f.left() - 2.0, f.bottom())));
        y += ROW_H + 4.0;
        let pan = track.map(|_| Rect::from_center_size(pos2((left + right) * 0.5, y + PAN_H * 0.5), vec2(PAN_W, PAN_H)));
        y += PAN_H + 4.0;
        let buttons = track.map(|_| {
            let w = (right - left - 9.0) / 4.0;
            [0.0, 1.0, 2.0, 3.0].map(|n: f32| Rect::from_min_size(pos2(left + n * (w + 3.0), y), vec2(w, BUTTON_H)))
        });
        y += BUTTON_H + 6.0;
        let name = Rect::from_min_max(pos2(rect.left(), rect.bottom() - NAME_H), rect.max);
        let level = Rect::from_min_max(pos2(left, name.top() - 2.0 - LEVEL_H), pos2(right, name.top() - 2.0));
        let area = Rect::from_min_max(pos2(left, y), pos2(right, level.top() - 6.0));
        // The fader and the meter are one column, the scale at its left, the two centred in
        // the strip; its clip mark is above the travel. A press anywhere in the area takes
        // the handle.
        let travel = (area.top() + CAP_H * 0.5 + 2.0, area.bottom() - CAP_H * 0.5 - 2.0);
        let centre = area.center().x + (SCALE_W + SCALE_GAP) * 0.5;
        let half = crate::kit::fader::COLUMN_W * 0.5;
        let meter = Rect::from_min_max(pos2(centre - half, travel.0 - 4.0), pos2(centre + half, travel.1));
        let fader = area;
        StripLayout {
            track: track.map(|t| t.id),
            rect,
            eq,
            fx,
            fx_add,
            fx_area,
            fx_first,
            fx_hidden,
            sends,
            send_add,
            sends_summary,
            output,
            format,
            pan,
            buttons,
            fader,
            meter,
            level,
            name,
            why: None,
            shown,
        }
    }

    /// Scrolls the strips so that the one whose fx is open is wholly in sight, the least
    /// way, when the column has taken its place.
    pub(super) fn reveal_open_strip(&mut self, zone: Rect) {
        let Some((Some(track), _)) = self.mixer.open_fx.and_then(|fx| self.find_fx(fx)) else { return };
        let layout = self.mixer_layout_in(zone);
        let Some(n) = layout.strips.iter().position(|s| s.track == Some(track)) else { return };
        let spans = crate::scroll::Spans { spans: layout.spans.clone(), total: layout.content_w };
        let (start, end) = layout.spans[n];
        self.mixer.scroll_x = spans.reveal(layout.area.width(), self.mixer.scroll_x, start, end);
    }
}
