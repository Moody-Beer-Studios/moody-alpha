//! The list of a track's fx that the chip in its header opens (the design page's
//! `plugins`): a way to an fx without the mixer. It stays a list: for each fx of the
//! chain a dot that bypasses it and its name, which opens its window, and "Add fx" at the
//! end. The cross at the end of a line, shown while the pointer is on it, removes the fx.
//! A track's sends are in the io list (`iolist.rs`), not here.
//! At its top is the switch of the whole chain ("chain on", "all bypassed"), the same as the
//! dot beside the header's button; while the chain is off, or the track frozen, its lines
//! are dim, and a frozen track's list says so at its top and offers no "Add fx"; so does
//! the list of a track inside a frozen folder, naming the folder.
//! It lies over the window under the chip until a line is chosen, the chip is
//! pressed again, Escape, or a press beside it. `Hung` is that much of it, which the io
//! list (`iolist.rs`) hangs by too.

use crate::app::App;
use crate::commands::Entry;
use crate::gestures::overlays as places;
use crate::gestures::{Kind, Place};
use crate::kit::button::{self, Chain};
use crate::plugins::keep;
use crate::pointer::{Part, Pointer};
use crate::theme::Theme;
use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, pos2, vec2};
use moody_model::{AutoOwner, AutoTarget, FxId, FxKind, FxSlot, Send, SendId, TrackId};
use serde_json::json;

/// The id of the palette line that opens an fx's window: this, then the fx's id.
pub(crate) const FX_WINDOW_LINE: &str = "fxwin:";

const WIDTH: f32 = 220.0;
pub(crate) const ROW_H: f32 = 22.0;
pub(crate) const PAD: f32 = 4.0;
/// The room of what a frozen track's list says at its top: two lines.
const NOTE_H: f32 = 30.0;
const FROZEN: &str = "Frozen: the chain plays as rendered audio. Unfreeze to change it.";

/// A list hanging from a button of a track's header, over the window: the fx list and the
/// io list. It stays until its button is pressed again, Escape, or a press beside it. `O`
/// is whose it is: a track, or for the fx list a track or the master (none).
pub(crate) struct Hung<O = TrackId> {
    /// The track whose list is open, and the corner it hangs from.
    open: Option<(O, Pos2)>,
    pub hover: Option<Pos2>,
    /// The track whose list a press closed this frame: its button, pressed, leaves it closed.
    closed: Option<O>,
}

impl<O> Default for Hung<O> {
    fn default() -> Self {
        Self { open: None, hover: None, closed: None }
    }
}

impl<O: Copy + PartialEq> Hung<O> {
    /// The button of `track`, pressed: its list opens under it, or stays closed when it
    /// was the one open. Whether it opened.
    pub(crate) fn toggle(&mut self, track: O, button: Rect) -> bool {
        let opens = self.closed.take() != Some(track);
        if opens {
            self.open = Some((track, button.left_bottom() + vec2(0.0, 4.0)));
        }
        opens
    }

    pub(crate) fn track(&self) -> Option<O> {
        self.open.map(|(track, _)| track)
    }

    /// A new frame: what a press closed in the last one is forgotten.
    pub(crate) fn begin(&mut self) {
        self.closed = None;
    }

    /// Where a list of `size` lies in `window`: under its button; where it would run out
    /// of the window, as far in as it fits.
    pub(crate) fn rect(&self, window: Rect, size: egui::Vec2) -> Option<Rect> {
        let (_, at) = self.open?;
        let x = at.x.min(window.right() - 6.0 - size.x).max(window.left() + 6.0);
        let y = at.y.min(window.bottom() - 6.0 - size.y).max(window.top() + 6.0);
        Some(Rect::from_min_size(pos2(x, y), size))
    }

    /// A press beside the list closes it: the button of `track`, if that is what was
    /// pressed, leaves it closed.
    pub(crate) fn close_beside(&mut self, track: O) {
        (self.open, self.closed) = (None, Some(track));
    }

    /// Closes it; whether it was open.
    pub(crate) fn close(&mut self) -> bool {
        self.hover = None;
        self.open.take().is_some()
    }
}

#[derive(Default)]
pub(crate) struct FxList {
    /// Whose chain: a track's, or the master's (none), from its pinned row.
    hung: Hung<Option<TrackId>>,
    /// The name of a line, held since its press.
    held: Option<Held>,
}

/// The name of a chain's line, held since its press: let go where it was it opens the
/// fx's window, dragged it moves the fx up or down the chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    fx: FxId,
    at: Pos2,
    /// Where the pointer is, once it has gone `DRAG_START` from the press.
    moved: Option<Pos2>,
}

impl Held {
    /// The fx, once the line is dragged.
    pub(crate) fn moving(&self) -> Option<FxId> {
        self.moved.map(|_| self.fx)
    }
}

/// How far a held name goes before it is a drag.
const DRAG_START: f32 = 4.0;

/// What a held name came to this frame.
pub(crate) enum Let {
    Holding(Held),
    Clicked(FxId),
    Done,
}

/// The gap a dragged line would land in, among `movable`: before the line at that place,
/// or after the last.
fn gap(movable: &[FxListRow], y: f32) -> usize {
    movable.iter().position(|row| y < row.rect.center().y).unwrap_or(movable.len())
}

/// Where `fx` goes in `chain` when let go in the gap `at` among `movable`; none where it is.
fn chain_index(chain: &[FxId], movable: &[FxListRow], fx: FxId, at: usize) -> Option<usize> {
    let rest: Vec<FxId> = chain.iter().copied().filter(|id| *id != fx).collect();
    let after = movable[..at].iter().rev().map(|row| row.fx).find(|id| *id != fx);
    let before = movable[at..].iter().map(|row| row.fx).find(|id| *id != fx);
    let index = match (before, after) {
        (Some(before), _) => rest.iter().position(|id| *id == before)?,
        (None, Some(after)) => rest.iter().position(|id| *id == after)? + 1,
        (None, None) => return None,
    };
    (chain.iter().position(|id| *id == fx) != Some(index)).then_some(index)
}

/// Draws where a dragged line would land: a line in the accent across the gap.
pub(crate) fn draw_gap(painter: &Painter, t: &Theme, movable: &[FxListRow], held: Option<Held>) {
    let Some((held, p)) = held.and_then(|held| held.moved.map(|p| (held, p))) else { return };
    if !movable.iter().any(|row| row.fx == held.fx) {
        return;
    }
    let at = gap(movable, p.y);
    let y = match (movable.get(at), movable.last()) {
        (Some(row), _) => row.rect.top() - 1.0,
        (None, Some(last)) => last.rect.bottom() + 1.0,
        (None, None) => return,
    };
    let x = movable[0].rect.x_range();
    painter.hline(x, y, egui::Stroke::new(2.0, t.accent));
}

/// A line of the list: an fx of the chain.
#[derive(Clone, Debug, PartialEq)]
pub struct FxListRow {
    pub fx: FxId,
    pub rect: Rect,
    /// The dot that bypasses it.
    pub dot: Rect,
    /// The cross at its end that removes it, drawn while the pointer is on the line.
    pub remove: Rect,
    /// The word "replace" before the cross, drawn in place of the tag while the pointer is on
    /// the line: it asks for another fx to stand where this one is.
    pub replace: Rect,
}

/// The width of the word "replace" before a line's cross.
pub(crate) const REPLACE_W: f32 = 46.0;

/// The side of the cross at the end of a line.
pub(crate) const CROSS: f32 = 18.0;
/// How far in from a line's end its cross is.
pub(crate) const CROSS_INSET: f32 = 4.0;

/// Where the tags of a chain's lines end, Add fx's too: before the cross, whether it is
/// drawn or not, so the tags stay put and in one column.
pub(crate) fn tag_end(line: Rect) -> f32 {
    line.right() - CROSS_INSET - CROSS - 4.0
}

impl FxListRow {
    /// The line of `fx` in `rect`, its dot `dot_w` wide at the start and its cross at the end.
    pub(crate) fn new(fx: FxId, rect: Rect, dot_w: f32) -> Self {
        let dot = Rect::from_min_size(rect.min, vec2(dot_w, rect.height()));
        let remove = Rect::from_center_size(pos2(rect.right() - CROSS_INSET - CROSS * 0.5, rect.center().y), vec2(CROSS, CROSS));
        let replace =
            Rect::from_min_max(pos2(remove.left() - 2.0 - REPLACE_W, remove.top()), pos2(remove.left() - 2.0, remove.bottom()));
        FxListRow { fx, rect, dot, remove, replace }
    }
}

/// Where the parts of the open list are.
#[derive(Clone, Debug, PartialEq)]
pub struct FxListLayout {
    /// Whose chain it is; none is the master's.
    pub track: Option<TrackId>,
    pub rect: Rect,
    /// What a frozen track's list says at its top.
    pub frozen: Option<Rect>,
    pub heading: Rect,
    /// The switch of the whole chain at the heading's end, while the chain has an fx.
    pub chain: Option<Rect>,
    pub rows: Vec<FxListRow>,
    /// The field that asks what replaces an fx, in that fx's line, and what it finds under
    /// it: the lines after it make way.
    pub replace: Option<crate::replacelist::ReplaceListLayout>,
    /// "Add fx"; none on a frozen track.
    pub add: Option<Rect>,
}

/// A line of a track's sends: where to and how loud, and the cross at its end that
/// removes it, drawn while the pointer is on the line.
#[derive(Clone, Debug, PartialEq)]
pub struct SendRow {
    pub send: SendId,
    pub rect: Rect,
    pub remove: Rect,
}

impl SendRow {
    pub(crate) fn new(send: SendId, rect: Rect) -> Self {
        let remove = Rect::from_center_size(pos2(rect.right() - CROSS_INSET - CROSS * 0.5, rect.center().y), vec2(CROSS, CROSS));
        SendRow { send, rect, remove }
    }
}

/// The places of a send's line, in the zone it is drawn in.
pub(crate) struct SendLinePlaces {
    pub line: Place,
    pub remove: Place,
}

impl App {
    /// Where the open list's parts are; none while none is open.
    pub fn fx_list_layout(&self) -> Option<FxListLayout> {
        let track = self.fx_list.hung.track()?;
        let project = self.session.project();
        let props = match track {
            Some(id) => Some(&project.track(id)?.props),
            None => None,
        };
        let chain = props.map_or(&project.props.master.fx, |props| &props.fx);
        // In a file of its own, or of the frozen folder it is inside.
        let inside = track.is_some_and(|id| self.frozen_in(id).is_some());
        let frozen = props.is_some_and(|props| props.freeze.is_some()) || inside;
        let note = if frozen { NOTE_H } else { 0.0 };
        // The fx whose line is the field, its place in the chain and how many results hang under it.
        let picking = self.replace_list.as_ref().filter(|l| l.under == crate::replacelist::Under::List);
        let picked = picking.and_then(|l| Some((l.fx, chain.iter().position(|s| s.id == l.fx)?, l.found().len())));
        let extra = picked.map_or(0, |(_, _, n)| n);
        // Add fx makes way while the field is open.
        let lines = chain.len() + 1 + usize::from(!frozen && picked.is_none()) + extra;
        let rect = self.fx_list.hung.rect(self.window, vec2(WIDTH, 2.0 * PAD + note + lines as f32 * ROW_H))?;
        let top = rect.top() + PAD + note;
        let row = |n: usize| Rect::from_min_size(pos2(rect.left(), top + n as f32 * ROW_H), vec2(WIDTH, ROW_H));
        let at = |n: usize| match picked {
            Some((_, i, k)) if n > i => row(n + 1 + k),
            _ => row(n + 1),
        };
        let rows = chain
            .iter()
            .enumerate()
            .filter(|(n, _)| picked.is_none_or(|(_, i, _)| *n != i))
            .map(|(n, slot)| FxListRow::new(slot.id, at(n), 24.0));
        let replace = picked.map(|(fx, i, k)| {
            let field = row(i + 1);
            crate::replacelist::rows(fx, field.union(row(i + 1 + k)), field, k)
        });
        // After the chain: Add fx, unless the track is frozen.
        let after = chain.len() + 1;
        let heading = row(0);
        let switch = |state: Chain| {
            let w = button::chain_switch_width(state);
            Rect::from_min_max(
                pos2(heading.right() - 8.0 - w, heading.top() + 2.0),
                pos2(heading.right() - 8.0, heading.bottom() - 2.0),
            )
        };
        Some(FxListLayout {
            track,
            rect,
            frozen: frozen.then(|| Rect::from_min_size(rect.min + vec2(0.0, PAD), vec2(WIDTH, NOTE_H))),
            heading,
            // The master's chain has no switch of its own.
            chain: props.filter(|_| !chain.is_empty()).map(|props| switch(crate::timeline::chain_of(props, inside))),
            rows: rows.collect(),
            replace,
            add: (!frozen && picked.is_none()).then(|| row(after)),
        })
    }

    /// The chip of `track`, pressed: its list opens under it, or stays closed when it was
    /// the one open.
    pub(crate) fn toggle_fx_list(&mut self, track: impl Into<Option<TrackId>>, chip: Rect) {
        let track = track.into();
        if self.fx_list.hung.toggle(track, chip) {
            // One list hangs from a header at a time.
            self.close_io_list();
        }
    }

    pub(crate) fn fx_list_of(&self) -> Option<TrackId> {
        self.fx_list.hung.track().flatten()
    }

    /// Whose list is open: a track's, or the master's (`Some(None)`).
    pub(crate) fn fx_list_owner(&self) -> Option<Option<TrackId>> {
        self.fx_list.hung.track()
    }

    /// Closes the list, and lets go of a line held in it; whether one was open.
    pub(crate) fn close_fx_list(&mut self) -> bool {
        self.fx_list.held = None;
        self.fx_list.hung.close()
    }

    /// Takes the pointer in the list, before the parts under it: a press on a line acts,
    /// one beside the list closes it and goes on to what it lands on.
    pub(crate) fn fx_list_pointer(&mut self) {
        self.fx_list.hung.begin();
        let Some(layout) = self.fx_list_layout() else {
            self.fx_list.hung.close();
            return;
        };
        let pointer = self.pointer_in(Part::FxList, layout.rect);
        self.fx_list.hung.hover = pointer.over;
        if let Some(list) = self.replace_list.as_mut().filter(|l| l.under == crate::replacelist::Under::List) {
            list.hover = pointer.over;
        }
        if let Some(held) = self.fx_list.held.take() {
            let clicked = self.hold_list_line(&layout, held, &pointer);
            // A press in the frame the line was let go in: where frames come slowly (one
            // waits on a plug-in's editor opening) a double click's second press comes with
            // the first's release. The first did what the click does.
            if let Some(p) = pointer.press() {
                match clicked && layout.rows.iter().any(|row| row.rect.contains(p)) {
                    true => {
                        self.press_on(places::FXLIST_NAME);
                        self.does(Kind::Double);
                    }
                    false => self.press_on(places::FXLIST_REST),
                }
            }
            return;
        }
        const LINE: FxLinePlaces = FxLinePlaces {
            dot: places::FXLIST_DOT,
            name: places::FXLIST_NAME,
            remove: places::FXLIST_REMOVE,
            replace: places::FXLIST_REPLACE,
            add: places::FXLIST_ADD,
        };
        if let Some(p) = pointer.over.filter(|_| pointer.secondary) {
            // The menu's lines need no list under them: it goes.
            if let Some(row) = layout.rows.iter().find(|row| row.rect.contains(p)) {
                self.fx_list.hung.close();
                self.right_on_fx_line(&LINE, row, p);
            }
            return;
        }
        let Some(p) = pointer.press() else {
            if pointer.pressed {
                self.fx_list.hung.close_beside(layout.track);
            }
            return;
        };
        if layout.chain.is_some_and(|switch| switch.contains(p)) {
            // A frozen track's chain plays as rendered audio: nothing to switch.
            self.did(places::FXLIST_CHAIN, Kind::Click);
            if let Some(track) = layout.track.filter(|_| layout.frozen.is_none()) {
                self.act("fx.toggle_chain_bypass", json!({ "track": track.to_string() }));
            }
        } else if let Some(row) = layout.rows.iter().find(|row| row.rect.contains(p)) {
            if row.replace.contains(p) {
                // The line becomes the field that asks what goes in its place.
                self.did(places::FXLIST_REPLACE, Kind::Click);
                self.open_replace_list(row.fx, crate::replacelist::Under::List);
                return;
            }
            // A press on another line lets the field go.
            self.replace_list = None;
            // The list goes once a window is opened, when the name is let go: in this frame
            // too, where frames come slowly and one has both the press and the release.
            match self.press_fx_line(&LINE, row, p) {
                Some(held) if pointer.released => {
                    self.hold_list_line(&layout, held, &pointer);
                }
                held => self.fx_list.held = held,
            }
        } else if let Some(replace) = layout.replace.as_ref().filter(|r| r.rect.contains(p)) {
            self.press_replace_rows(replace, p, (places::FXLIST_RESULT, places::FXLIST_FIELD, places::FXLIST_REST));
        } else if layout.add.is_some_and(|add| add.contains(p)) {
            self.fx_list.hung.close();
            self.press_add_fx(&LINE, layout.track);
        } else {
            self.press_on(places::FXLIST_REST);
        }
    }

    /// Follows a held line of the list: let go where it was, it opens the fx's window and
    /// the list goes. Whether it did.
    fn hold_list_line(&mut self, layout: &FxListLayout, held: Held, pointer: &Pointer) -> bool {
        let (movable, chain) = self.movable_lines(layout.track, &layout.rows);
        match self.hold_fx_line(held, pointer, &movable, &chain) {
            Let::Holding(held) => {
                self.fx_list.held = Some(held);
                false
            }
            Let::Clicked(fx) => {
                self.fx_list.hung.close();
                self.open_fx_window(fx);
                true
            }
            Let::Done => false,
        }
    }

    /// Draws the open list over the window's parts.
    pub(crate) fn fx_list_ui(&mut self, ctx: &egui::Context) {
        let Some(layout) = self.fx_list_layout() else { return };
        let project = self.session.project();
        let track = layout.track.and_then(|id| project.track(id));
        if layout.track.is_some() && track.is_none() {
            return;
        }
        let chain = track.map_or(&project.props.master.fx, |track| &track.props.fx);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("fx-list")));
        let t = &self.theme;
        let small = FontId::proportional(10.0);
        crate::kit::menu::raised(&painter, t, layout.rect);
        let hover = self.fx_list.hung.hover;
        let lift = |rect: Rect| {
            if hover.is_some_and(|p| rect.contains(p)) {
                crate::kit::menu::raised_lit(&painter, t, rect);
            }
        };
        // An fx and a send stand on a ground of their own; Add fx is only a line.
        let thing = |rect: Rect| {
            crate::kit::menu::rest(&painter, t, rect);
            lift(rect);
        };
        let left = layout.rect.left() + 10.0;
        if let Some(note) = layout.frozen {
            // A track inside a frozen folder names it: it is unfrozen there.
            let says = match layout.track.and_then(|id| self.frozen_in(id)) {
                Some(folder) => format!("Frozen with {folder}: the chain plays as rendered audio. Unfreeze it there."),
                None => FROZEN.into(),
            };
            let mut job = egui::text::LayoutJob::simple(says, small.clone(), t.dim, WIDTH - 20.0);
            job.wrap.max_rows = 2;
            let galley = painter.layout_job(job);
            painter.galley(pos2(left, note.center().y - galley.size().y * 0.5), galley, t.dim);
        }
        let inside = layout.track.is_some_and(|id| self.frozen_in(id).is_some());
        let state = track.map_or(Chain::On, |track| crate::timeline::chain_of(&track.props, inside));
        let heading = format!("{} · fx", track.map_or("Master", |track| track.props.name.as_str()));
        let room = layout.chain.map_or(layout.heading.right() - 10.0, |switch| switch.left() - 6.0) - left;
        let galley = crate::scroll::fitted(&painter, &heading, small, t.dim, room);
        painter.galley(pos2(left, layout.heading.center().y - galley.size().y * 0.5), galley, t.dim);
        if let Some(switch) = layout.chain {
            button::chain_switch(&painter, t, switch, state, crate::kit::State::hovered(switch, hover));
        }
        // Dim while none of the chain is heard as it stands: bypassed whole, or frozen.
        let mut lines = painter.clone();
        if state != Chain::On {
            lines.multiply_opacity(0.5);
        }
        let instrument = layout.track.and_then(|id| self.instrument_of(id));
        let held = self.fx_list.held.and_then(|held| held.moving());
        for row in &layout.rows {
            let Some(slot) = chain.iter().find(|s| s.id == row.fx) else { continue };
            thing(row.rect);
            if held == Some(row.fx) {
                crate::kit::menu::lit(&painter, t, row.rect);
            }
            draw_fx_line(&lines, t, row, left, slot, fx_tag(slot, instrument), hover.filter(|_| held.is_none()));
        }
        if let Some(replace) = &layout.replace {
            self.draw_replace_rows(&painter, replace, left);
        }
        draw_gap(&painter, t, &self.movable_lines(layout.track, &layout.rows).0, self.fx_list.held);
        if let Some(add) = layout.add {
            lift(add);
            draw_add_fx(&painter, t, add, left, tag_end(add));
        }
    }

    /// A press on a line of a chain, in the header's list or the inspector: on its dot it
    /// bypasses the fx, on its cross it removes it, on "replace" the palette asks what goes in
    /// its place; on its name it holds the line, which
    /// `hold_fx_line` follows until it is let go.
    pub(crate) fn press_fx_line(&mut self, places: &FxLinePlaces, row: &FxListRow, p: Pos2) -> Option<Held> {
        if row.dot.contains(p) {
            self.did(places.dot, Kind::Click);
            self.act("fx.toggle_bypass", json!({ "fx": row.fx.to_string() }));
        } else if row.remove.contains(p) {
            self.did(places.remove, Kind::Click);
            self.act("fx.remove", json!({ "fx": row.fx.to_string() }));
        } else if row.replace.contains(p) {
            self.did(places.replace, Kind::Click);
            self.run_menu_with("fx.replace", json!({ "fx": row.fx.to_string() }));
        } else {
            self.press_on(places.name);
            return Some(Held { fx: row.fx, at: p, moved: None });
        }
        None
    }

    /// The lines of `track`'s chain that may move, all but the instrument's, and the chain.
    pub(crate) fn movable_lines(&self, track: impl Into<Option<TrackId>>, rows: &[FxListRow]) -> (Vec<FxListRow>, Vec<FxId>) {
        let (track, project) = (track.into(), self.session.project());
        let instrument = track.and_then(|id| self.instrument_of(id));
        let movable = rows.iter().filter(|row| Some(row.fx) != instrument).cloned().collect();
        let chain = match track {
            Some(id) => project.track(id).map(|t| t.props.fx.iter().map(|slot| slot.id).collect()),
            None => Some(project.props.master.fx.iter().map(|slot| slot.id).collect()),
        };
        (movable, chain.unwrap_or_default())
    }

    /// A held name, each frame until it is let go: where it was, it opens the fx's window
    /// (the caller's); dragged, the fx goes to the gap it is let go in, as one undo step.
    pub(crate) fn hold_fx_line(&mut self, mut held: Held, pointer: &Pointer, movable: &[FxListRow], chain: &[FxId]) -> Let {
        let p = pointer.hover.unwrap_or(held.at);
        if held.moved.is_some() || (p - held.at).length() > DRAG_START {
            held.moved = Some(p);
        }
        if !pointer.released {
            return if pointer.down { Let::Holding(held) } else { Let::Done };
        }
        let Some(p) = held.moved else {
            self.does(Kind::Click);
            return Let::Clicked(held.fx);
        };
        self.does(Kind::Drag);
        let index = chain_index(chain, movable, held.fx, gap(movable, p.y));
        if let Some(index) = index.filter(|_| movable.iter().any(|row| row.fx == held.fx)) {
            self.act("fx.move", json!({ "fx": held.fx.to_string(), "index": index }));
        }
        Let::Done
    }

    /// A right press on a line of a chain: the fx's menu, as on a mixer strip.
    pub(crate) fn right_on_fx_line(&mut self, places: &FxLinePlaces, row: &FxListRow, p: Pos2) {
        let place = match () {
            _ if row.dot.contains(p) => places.dot,
            _ if row.remove.contains(p) => places.remove,
            _ if row.replace.contains(p) => places.replace,
            _ => places.name,
        };
        self.did(place, Kind::Right);
        let target = crate::mixer::fx_target(self, row.fx);
        self.open_context_on(p, target);
    }

    /// A palette line per fx of the project, in the order of the tracks and their chains:
    /// "Open “Helix Native” on Guitar Left", the fourth way to an fx without the mixer.
    pub(crate) fn fx_window_entries(&self) -> Vec<Entry> {
        let project = self.session.project();
        let mut entries = Vec::new();
        for (track, _) in project.tracks_flat() {
            let instrument = self.instrument_of(track.id);
            for slot in &track.props.fx {
                let what = match () {
                    _ if slot.bypass => " (bypassed)",
                    _ if instrument == Some(slot.id) => " (instrument)",
                    _ => "",
                };
                let name = crate::mixer::slot_title(slot);
                entries.push(Entry {
                    id: keep(format!("{FX_WINDOW_LINE}{}", slot.id)),
                    title: keep(format!("Open “{name}” on {}{what}", track.props.name)),
                    also: "fx window, plug-in window, editor, show fx",
                    params: &[],
                    enabled: true,
                    via: None,
                });
            }
        }
        entries
    }

    /// Runs a line of `fx_window_entries`; false when `id` is not one.
    pub(crate) fn open_fx_window_line(&mut self, id: &str) -> bool {
        let Some(fx) = id.strip_prefix(FX_WINDOW_LINE) else { return false };
        match fx.parse() {
            Ok(fx) => self.open_fx_window(fx),
            Err(_) => self.message = "that fx is not in the project".into(),
        }
        true
    }

    /// "Add fx": the palette asks which, and it goes at the end of `track`'s chain.
    pub(crate) fn press_add_fx(&mut self, places: &FxLinePlaces, track: impl Into<Option<TrackId>>) {
        self.did(places.add, Kind::Click);
        let chain = track.into().map_or_else(|| "master".to_string(), |id| id.to_string());
        self.run_menu_with("fx.add", json!({ "track": chain }));
    }

    /// A press on a line of a track's sends, in the header's list or the inspector: its
    /// cross removes the send, the rest of it asks for its level in the palette.
    pub(crate) fn press_send_line(&mut self, places: &SendLinePlaces, row: &SendRow, p: Pos2) {
        let send = json!({ "send": row.send.to_string() });
        if row.remove.contains(p) {
            self.did(places.remove, Kind::Click);
            self.act("send.remove", send);
        } else {
            self.did(places.line, Kind::Click);
            self.run_menu_with("send.set_level", send);
        }
    }

    /// A right press on a line of a track's sends: the send's menu, as on a mixer strip.
    pub(crate) fn right_on_send_line(&mut self, places: &SendLinePlaces, row: &SendRow, p: Pos2) {
        self.did(if row.remove.contains(p) { places.remove } else { places.line }, Kind::Right);
        self.open_context_on(p, crate::context::Target::Send(row.send));
    }

    /// A line of `track`'s sends: an arrow, where it goes, and its level, laid out as the
    /// lines of the chain. A muted send is dim; one taken before the fader says so.
    pub(crate) fn draw_send_line(
        &self,
        painter: &Painter,
        row: &SendRow,
        left: f32,
        track: TrackId,
        send: &Send,
        hover: Option<Pos2>,
    ) {
        let t = &self.theme;
        let (line, end) = (row.rect, tag_end(row.rect));
        if hover.is_some_and(|p| line.contains(p)) {
            crate::kit::button::close(painter, t, row.remove, crate::kit::State::hovered(row.remove, hover));
        }
        let (body, small) = (FontId::proportional(12.0), FontId::proportional(10.0));
        let mid = line.center().y;
        let ink = if send.mute { t.dim } else { t.text };
        painter.text(pos2(left + 4.0, mid), Align2::CENTER_CENTER, "→", body.clone(), t.dim);
        let automated = self.automated_value(AutoOwner::Track(track), &AutoTarget::Send { send: send.id });
        let db = crate::mixer::db_text(automated.unwrap_or(send.gain_db));
        let level = if send.pre { format!("pre {db} dB") } else { format!("{db} dB") };
        let level_ink = if send.pre && !send.mute { t.accent } else { t.faint };
        let tagged = painter.text(pos2(end, mid), Align2::RIGHT_CENTER, level, small, level_ink);
        let to = self.session.project().track(send.to).map_or("?", |to| to.props.name.as_str());
        let room = tagged.left() - 8.0 - (left + 14.0);
        let name = crate::scroll::fitted(painter, to, body, ink, room);
        painter.galley(pos2(left + 14.0, mid - name.size().y * 0.5), name, ink);
    }
}

/// The places of a chain's lines, in the zone they are drawn in.
pub(crate) struct FxLinePlaces {
    pub dot: Place,
    pub name: Place,
    pub remove: Place,
    pub replace: Place,
    pub add: Place,
}

/// What a line of a chain is tagged with: a built-in, or the track's instrument.
pub(crate) fn fx_tag(slot: &FxSlot, instrument: Option<FxId>) -> &'static str {
    match &slot.kind {
        FxKind::Builtin { .. } => "built-in",
        FxKind::Plugin { .. } if instrument == Some(slot.id) => "instrument",
        FxKind::Plugin { .. } => "",
    }
}

/// A line of a chain: the dot at `left`, the name after it, the tag before the cross, and
/// while `hover` is on the line, "replace" in the tag's place and the cross.
pub(crate) fn draw_fx_line(
    painter: &Painter,
    t: &Theme,
    line: &FxListRow,
    left: f32,
    slot: &FxSlot,
    tag: &str,
    hover: Option<Pos2>,
) {
    let (row, end) = (line.rect, tag_end(line.rect));
    let on = hover.is_some_and(|p| row.contains(p));
    if on {
        crate::kit::button::close(painter, t, line.remove, crate::kit::State::hovered(line.remove, hover));
    }
    let (body, small) = (FontId::proportional(12.0), FontId::proportional(10.0));
    // The dot: full while the fx works, a ring while it is bypassed.
    let dot = pos2(left + 4.0, row.center().y);
    crate::kit::button::bypass(painter, t, dot, crate::kit::button::Bypass::Line, !slot.bypass);
    let tagged = match on {
        true => {
            let ink = if hover.is_some_and(|p| line.replace.contains(p)) { t.accent } else { t.faint };
            painter.text(pos2(end, row.center().y), Align2::RIGHT_CENTER, "replace", FontId::proportional(11.0), ink)
        }
        false => painter.text(pos2(end, row.center().y), Align2::RIGHT_CENTER, tag, small, t.faint),
    };
    let ink = if slot.bypass { t.dim } else { t.text };
    let room = tagged.left() - 8.0 - (left + 14.0);
    let name = crate::scroll::fitted(painter, crate::mixer::slot_title(slot), body, ink, room);
    painter.galley(pos2(left + 14.0, row.center().y - name.size().y * 0.5), name, ink);
}

/// The line "Add fx" at the end of a chain, laid out as its other lines.
pub(crate) fn draw_add_fx(painter: &Painter, t: &Theme, row: Rect, left: f32, end: f32) {
    let (body, small) = (FontId::proportional(12.0), FontId::proportional(10.0));
    let mid = row.center().y;
    painter.text(pos2(left + 4.0, mid), Align2::CENTER_CENTER, "+", body.clone(), t.dim);
    painter.text(pos2(left + 14.0, mid), Align2::LEFT_CENTER, "Add fx", body, t.dim);
    painter.text(pos2(end, mid), Align2::RIGHT_CENTER, "palette", small, t.faint);
}
