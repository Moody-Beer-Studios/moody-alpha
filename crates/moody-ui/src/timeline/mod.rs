//! The timeline: camera, pointer gestures and drawing. The feel (pan, zoom, paging,
//! smart zones) is the one tuned in the M0 spike; what is new is that it shows the real
//! project and that every gesture ends up as an action.
//!
//! A frame of it (`App::timeline`) gathers its input and geometry into a `Frame`, moves the
//! camera, gives a press to the first zone that takes it (`input::PRESS_ORDER`), follows
//! drags, lets go, and then draws the layers in order (`draw`). What is under the pointer
//! is found once before the press (`Hits`) and once after it (`Pointed`), and the
//! gestures, the cursor and the drawing all read that.

mod auto;
mod autohead;
mod camera;
mod controllers;
mod draw;
pub(crate) mod fades;
mod foot;
mod ghost;
pub(crate) mod header;
mod input;
mod items;
pub(crate) mod listen;
pub(crate) use items::fade_bend;
pub(crate) mod notes;
mod overview;
mod pinned;
mod proposal;
mod range;
mod snap;
mod stretch;
mod wave;
mod zones;

#[cfg(test)]
pub(crate) use auto::AUTO_GESTURES;
pub use auto::{AutoRowLayout, Handle as AutoHandle, ShapeBox};
pub use autohead::AutoAddLayout;
pub(crate) use autohead::SubRow;
pub(crate) use camera::{DragView, EdgeScroll, PAGE_AFTER_DRAG};
pub(crate) use header::chain_of;
pub use header::{HeaderLayout, Routed};
pub(crate) use overview::own_drop;
pub use pinned::{PinnedLayout, PinnedRow};
pub(crate) use zones::{XZone, Zone, zone_at, zone_rect};

use crate::app::App;
use crate::pointer::{Part, Pointer};
use crate::takes::Row;
use eframe::egui::{self, Pos2, Rect, pos2};
use moody_model::{AutoId, AutoPoint, Crossfade, Cut, Item, ItemId, LaneId, TempoMap, TrackId};
use std::collections::{BTreeMap, BTreeSet};
use zones::Hit;

pub(crate) use header::{HEADER_W, MAX_HEADER_W, MIN_HEADER_W};
/// How far up from the foot of a track's header its grip for the height reaches.
const GRIP: f32 = 4.0;
pub(crate) const RULER_H: f32 = 22.0;
/// Where the range's band is in the ruler, from its top: under the numbers and the marks.
const BAND_TOP: f32 = 10.0;
const BAND_BOTTOM: f32 = RULER_H - 1.0;

/// What letting go of a press that never became a drag does to the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Release {
    /// Selects what was pressed, and nothing else: a click among several selected things.
    Only,
    /// Leaves the selection as the press made it: `⌘` added the thing, a drag may follow.
    Keep,
    /// Takes the thing out of the selection: `⌘` on one that was in it. It is decided on
    /// release because `⌘` also suspends snap in a drag, which this press may become.
    Remove,
}

pub(crate) enum Press {
    None,
    /// A press on a header's M, S or R, swiped over others of its kind.
    Switch(header::Swipe),
    /// A press on a crossfade: `x` is the crossfade as it was.
    Crossfade {
        x: Crossfade,
        zone: XZone,
        at: Pos2,
        moved: bool,
    },
    /// A press on a cut in the own row of a track with takes (DESIGN §7): `cut` is the
    /// cut as it was. A drag moves it, and with `fade` (⌥ at the press) makes a crossfade
    /// of it, as long as twice the way the pointer has gone from it.
    Cut {
        cut: Cut,
        at: Pos2,
        moved: bool,
        fade: bool,
    },
    /// A press on an item. `orig` is the item as it was.
    Item {
        id: ItemId,
        zone: Zone,
        at: Pos2,
        orig: Box<Item>,
        moved: bool,
        /// ⌥ was held at the press: the drag places a copy and leaves the item.
        copy: bool,
        /// ⌥ alone was held at the press: let go where it was, the press cuts these items at
        /// this time (`split_aim`).
        cut: Option<(f64, std::collections::BTreeSet<ItemId>)>,
        /// A fade handle has been pulled up or down far enough to bend the fade.
        bent: bool,
        release: Release,
    },
    /// A press on a block of a folder's overview: `items` are the
    /// items under it, which a drag moves along the time (`copy`: copies). On a handle of
    /// a selected block (`zone`) the drag works on `edge`: for a trim the items that start
    /// or end on that side of it, for the level all of them.
    Block {
        folder: TrackId,
        span: (f64, f64),
        zone: Zone,
        items: Vec<ItemId>,
        edge: Vec<ItemId>,
        at: Pos2,
        moved: bool,
        copy: bool,
        release: Release,
    },
    /// A press on empty lane space: a click places the playhead; a drag with the Select
    /// tool is a rubber band that selects what it touches. `base` is what was selected
    /// at the press, which `⇧` and `⌘` add to.
    Empty {
        at: Pos2,
        moved: bool,
        base: BTreeSet<ItemId>,
    },
    /// A press on a track header: a drag from it moves the track, `drop` being where it
    /// would land if let go now. `name` is whether the press was on the track's name, where
    /// two clicks edit it.
    Header {
        track: TrackId,
        at: Pos2,
        moved: bool,
        drop: Option<header::HeaderDrop>,
        name: bool,
    },
    /// A drag of the lower edge of a header: the height of `tracks` follows the pointer.
    /// `at` is where the press was and `base` how high the pressed track was then;
    /// `before` is every track's factor then, which Escape puts back.
    Grip {
        at: f32,
        base: f32,
        tracks: Vec<TrackId>,
        before: BTreeMap<TrackId, f32>,
    },
    /// A drag of a header's pan, or with `gain` of its level block: `at` is where the press
    /// was and `orig` where the value stood.
    Pan {
        track: TrackId,
        at: Pos2,
        orig: f64,
        gain: Option<header::LevelDrag>,
    },
    /// A drag of the lower edge of an automation row or a take row: `at` is where the
    /// press was and `base` how high the row was then; `before` is the height of its own
    /// it had, which Escape puts back, and `least` the least it can have.
    RowEdge {
        row: autohead::SubRow,
        at: f32,
        base: f32,
        before: Option<f32>,
        least: f32,
    },
    /// A drag of an automation row's value bar: `orig` is where the value stood along
    /// its control at the press, and `span` the points the whole way takes.
    AutoValue {
        lane: moody_model::AutoId,
        orig: f64,
        span: f32,
        moved: bool,
    },
    /// A drag of the level block of the master's or the monitor's pinned row.
    PinLevel(pinned::PinLevel),
    /// A drag of the upper edge of one of those rows, which sets its height.
    PinGrip(pinned::PinGrip),
    /// A drag of the headers' right edge: `at` is where the press was and `base` how wide
    /// the headers were then, which Escape puts back.
    HeaderEdge {
        at: f32,
        base: f32,
    },
    /// A drag of the lower edge of the Tempo lane's header: `at` is where the press was
    /// and `base` how tall the lane was then, which Escape puts back.
    TempoGrip {
        at: f32,
        base: f32,
    },
    /// Drawing the time range, or dragging one of its edges: `anchor` is the end that stays.
    Range {
        anchor: f64,
        at: Pos2,
        moved: bool,
        /// The range as it was, which Escape puts back.
        before: Option<(f64, f64)>,
        /// Whether a click without a drag clears the range: only with `⇧⌥` in the lanes,
        /// and not when it grabbed an edge.
        click_clears: bool,
        /// Whether a click without a drag turns the range off or on again: one on its
        /// band in the ruler.
        click_toggles: bool,
    },
    /// A drag on the body of an item in a lane row: it goes to the lane row under the
    /// pointer, of its track or another, and in time once the pointer has gone far enough
    /// sideways (`free`), so that a change of lane keeps a take in time. `orig` is the item as
    /// it was. `rows` is the tracks' rows at the press: a preview adds a lane on the empty
    /// row and takes away one left empty, neither of which may move the rows the pointer is
    /// measured against.
    TakeMove {
        id: ItemId,
        track: TrackId,
        rows: Vec<Row>,
        at: Pos2,
        orig: Box<Item>,
        moved: bool,
        free: bool,
        /// ⌥ was held at the press: the drag places a copy and leaves the take.
        copy: bool,
        /// The lane pressed in and the time there, until the drag has said what it is: one
        /// that sets out sideways becomes a `Swipe` of that lane from that time, and the
        /// selection goes back to what it was before the press, as a swipe selects nothing.
        swipe: Option<(LaneId, f64, BTreeSet<ItemId>)>,
        release: Release,
    },
    /// A swipe along a lane's row, from the time `from`: the lane plays over the stretch
    /// swept, once a drag of a take's body has set out sideways, or from an `⌥`-press
    /// beside the takes of the row.
    Swipe {
        lane: LaneId,
        from: f64,
        at: Pos2,
        moved: bool,
    },
    /// An `⌥`-press on empty space in the row of a track that takes MIDI, at
    /// the snapped time `from`: a click makes an empty item there a bar long, a drag one
    /// from there to the pointer.
    DrawMidi {
        track: TrackId,
        from: f64,
        at: Pos2,
        moved: bool,
    },
    /// A press on points of an automation lane: `which` are the
    /// points the drag moves, `grabbed` the one pressed, `orig` the lane's points as they
    /// were. `others` are the points selected in other lanes, which move with them, and
    /// those lanes' points as they were.
    AutoPoints {
        lane: AutoId,
        at: Pos2,
        orig: Vec<AutoPoint>,
        grabbed: usize,
        which: Vec<usize>,
        others: Vec<(AutoId, Vec<usize>, Vec<AutoPoint>)>,
        moved: bool,
        release: Release,
    },
    /// An `⌥`-press on an automation lane:
    /// the stroke drawn so far as the hand went, in order of time, and where it last was.
    AutoDraw {
        lane: AutoId,
        at: Pos2,
        stroke: Vec<AutoPoint>,
        last: f64,
        moved: bool,
    },
    /// A `⇧⌥`-press inside the time range on an automation lane: its
    /// automation goes where it is dragged. `from` is the range as it was.
    AutoRange {
        lane: AutoId,
        at: Pos2,
        moved: bool,
        from: (f64, f64),
    },
    /// A `⌥`-press on the curve between two points of an automation lane with the Select
    /// tool: up and down bend the segment after `point`, whose bend was `orig`; `up` is
    /// which way the bend goes for the curve to follow the hand (1 or −1).
    AutoBend {
        lane: AutoId,
        point: usize,
        at: Pos2,
        orig: f64,
        up: f64,
        moved: bool,
    },
    /// A plain press on the line between two points of an automation lane: `which` are
    /// the points a drag lifts, `orig` the lane's points as they were, `from` the time
    /// pressed, where the value is written as it was and is.
    AutoLift {
        lane: AutoId,
        at: Pos2,
        orig: Vec<AutoPoint>,
        which: Vec<usize>,
        from: f64,
        moved: bool,
    },
    /// A press on a handle of the box around the selected points of an automation lane.
    AutoShape {
        lane: AutoId,
        at: Pos2,
        handle: auto::Handle,
        which: Vec<usize>,
        moved: bool,
    },
    /// A press on an automation lane where there is no point: a
    /// click, or a rubber band over the points of the lanes it crosses; `base` is what was
    /// selected at the press, which it adds to with `add`.
    AutoEmpty {
        at: Pos2,
        base: crate::automation::Picked,
        add: bool,
        moved: bool,
    },
    /// A stretch's press on an item (D-10): `orig` is the item as it was.
    Warp {
        id: ItemId,
        at: Pos2,
        orig: Box<Item>,
        grab: stretch::WarpGrab,
        moved: bool,
    },
}

/// What a frame of the timeline goes by, gathered once at its start.
struct Frame {
    /// The whole timeline: ruler, global tracks, headers and lanes.
    rect: Rect,
    /// The tracks' lanes, right of the headers and under the ruler and the global tracks.
    lanes: Rect,
    mods: egui::Modifiers,
    /// The pointer, unless the palette or a context menu has it.
    hover: Option<Pos2>,
    /// `hover` when it is in the timeline; not while it rests on the pinned rows, which
    /// are over the tracks: nothing of a track answers it there.
    over: Option<Pos2>,
    /// `hover` while it is on the pinned rows or beside them (`pinned.rs`), unless a press
    /// from elsewhere is held.
    below: Option<Pos2>,
    /// A press of the primary button that is the timeline's: not a menu's, nor one in the
    /// name being edited.
    pressed: bool,
    down: bool,
    released: bool,
    /// A right click, which opens the context menu.
    secondary: bool,
    /// A `⌃`-click let go without having moved, which opens it too.
    ctrl_click: bool,
    now: f64,
    /// `⌘` suspends snap.
    snap: bool,
    /// What the wheel and a pinch did, with the pointer in the timeline.
    turned: Vec<egui::Event>,
    /// The middle button is down, and how far the pointer went since the last frame.
    middle: bool,
    delta: egui::Vec2,
    /// The tracks shown, with their depth, as they were at the start of the frame.
    rows: Vec<(TrackId, usize)>,
    /// What is under the pointer, found before the press.
    hits: Hits,
    /// Where an `⌥`-click would cut, found after the press.
    split: Option<f64>,
    /// The timeline's pointer, for the tooltips: off the tracks while it is on the pinned rows.
    pointer: Pointer,
    /// The pointer while it is on the pinned rows, for theirs.
    pointer_below: Pointer,
}

impl Frame {
    /// The track whose row, or one of whose lane rows, is under `p`.
    fn track_at(&self, app: &App, p: Pos2) -> Option<TrackId> {
        app.spot(p.y - self.lanes.top() + app.scroll_y).and_then(|spot| self.rows.get(spot.row)).map(|r| r.0)
    }
}

/// What is under the pointer before the press, which the press goes by and the drawing lights.
#[derive(Default)]
struct Hits {
    /// The crossfade, and where on it.
    crossfade: Option<(Crossfade, XZone)>,
    /// The cut in the own row of a track with takes.
    cut: Option<Cut>,
    /// The item of a track's own row.
    item: Option<Hit>,
}

/// What the pointer is on once the input has been handled, for the cursor and the zone that
/// lights up.
struct Pointed {
    /// The zone of the crossfade held or under the pointer.
    x_zone: Option<XZone>,
    /// The cut held or under the pointer, which lights up.
    cut: Option<Cut>,
    /// The zone of the item being held.
    dragged_zone: Option<Zone>,
    /// The item of a lane row under the pointer, and its zone.
    lane_zone: Option<(ItemId, Zone)>,
    /// The zone that lights up and sets the cursor.
    active_zone: Option<Zone>,
}

impl App {
    pub(crate) fn tempo(&self) -> TempoMap {
        self.session.project().props.tempo.clone()
    }

    /// The tracks shown, in display order, with their depth in the tree: a folded folder
    /// hides what is inside it.
    pub(crate) fn rows(&self) -> Vec<(TrackId, usize)> {
        let view = self.session.view();
        view.visible_tracks(self.session.project()).into_iter().map(|(t, depth)| (t.id, depth)).collect()
    }

    /// Where the row of the track list at `row` is on screen: its top and bottom.
    fn row_span(&self, lanes: Rect, row: usize) -> (f32, f32) {
        let top = lanes.top() + self.row_top(row) - self.scroll_y;
        (top, top + self.track_rows().get(row).map_or(self.track_h, |r| r.total()))
    }

    /// The row at screen height `y`; one past the last row when below them.
    fn row_at_y(&self, lanes: Rect, y: f32) -> usize {
        let (y, rows) = ((y - lanes.top() + self.scroll_y).max(0.0), self.track_rows());
        rows.iter().position(|r| y < r.top + r.total()).unwrap_or(rows.len())
    }

    /// A frame of the timeline. Order is behaviour: the camera moves before the pointer is
    /// measured, what is under the pointer is found before the press changes it, and the
    /// layers are drawn bottom to top.
    pub(crate) fn timeline(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let mut f = self.begin_frame(ui.ctx().content_rect(), resp.rect);
        self.camera(ui, &f);
        self.import_dropped(ui, &f);
        self.hover_imports(ui, &f);
        f.pressed = self.press_rename(&f);
        f.hits = self.hits(&f);
        if let (true, Some(p)) = (f.pressed, f.over.or(f.below)) {
            self.press(&f, p);
        }
        if let (true, Some(p)) = (f.down, f.hover) {
            self.drag(&f, p);
        }
        if f.ctrl_click {
            // Not a click of any other kind: nothing is placed, selected or edited by it
            // but what the menu does when it opens.
            self.press = Press::None;
            self.lane.forget_click();
        }
        if f.released {
            self.release(&f);
        }
        self.lanes_pointer(ui.ctx(), f.lanes, f.over, f.pressed, f.down, f.released, f.snap, f.mods.alt, f.now);
        if let Some(p) = f.hover.filter(|p| (f.secondary || f.ctrl_click) && f.rect.contains(*p)) {
            match p.y >= f.lanes.bottom() && !self.foot_rect().is_some_and(|foot| foot.contains(p)) {
                true => self.right_on_pinned(p),
                false => self.open_context_menu(p, f.snap),
            }
        }
        f.split = f.over.and_then(|p| self.split_preview(&f, p));
        self.split_shown = f.split;
        let pointed = self.pointed(&f);
        self.set_cursor(ui.ctx(), &f, &pointed);
        if let (Some(does), Some(at)) = (self.pencil_at(&f), f.over) {
            self.pencil = Some((at, does));
        }
        // The io button under the pointer shows its track's routes, while nothing is held.
        self.io_pointed = f.over.filter(|_| matches!(self.press, Press::None)).and_then(|p| self.io_at(&f, p));
        // Nothing from here on changes any state.
        self.draw(&painter, &f, &pointed);
    }

    /// Reads the frame's input and where the parts of the timeline are. The input menu
    /// takes a press while it is open, wherever it lands.
    fn begin_frame(&mut self, window: Rect, rect: Rect) -> Frame {
        if let Some(w) = self.header_w_dragged.take() {
            self.header_w = w;
        }
        if let Some((row, h)) = self.pin_h_dragged.take() {
            self.pin_h[row] = h;
        }
        // The tracks' lanes end where the pinned rows begin, and the foot under those.
        let lanes = Rect::from_min_max(
            pos2(rect.left() + self.header_w, rect.top() + RULER_H + self.global_h()),
            pos2(rect.right(), rect.bottom() - self.pinned_height(rect)),
        );
        // A press with the input menu open belongs to the menu, wherever it lands.
        if self.input_menu.is_some()
            && let Some(p) = self.pointer_in(Part::InputMenu, window).press()
        {
            self.press_input_menu(p, rect);
        }
        // What lies over the timeline (the palette, a menu) has the pointer while it is open.
        let mut pointer = self.pointer_in(Part::Timeline, rect);
        let Pointer { mods, hover, down, released, secondary, now, .. } = pointer;
        // Under the lanes the pointer is on the pinned rows, the edge or the foot: not on
        // a track scrolled beneath them. A drag from elsewhere goes on over them.
        let pointer_below = pointer;
        let below = pointer.over.filter(|p| p.y >= lanes.bottom() && matches!(self.press, Press::None));
        if below.is_some() {
            pointer.over = None;
        }
        let over = pointer.over;
        // A press in the timeline, or one elsewhere in the window, which ends a name
        // being typed.
        let pressed = pointer.pressed && (pointer_below.press().is_some() || pointer_below.over.is_none());
        // A `⌃`-press ends with its release, also one under the palette or a menu: else the
        // next click there would be taken for its end.
        let ctrl_press = if self.hand.let_go() { self.ctrl_press.take() } else { None };
        // A right click opens the context menu. A `⌃`-click does, once let go without
        // having moved: `⌃`-drag slips an item's content, so the press is its own until then.
        let ctrl_only = mods.ctrl && !mods.mac_cmd && !mods.shift && !mods.alt;
        let ctrl_click =
            released && ctrl_press.zip(hover).is_some_and(|(at, p)| (at - p).length() < 3.0) && !self.session.previewing();
        if pressed {
            self.ctrl_press = ctrl_only.then(|| hover.unwrap_or_default());
        }
        // A `⌃`-press can only become a `⌃`-click, which opens the menu as a right click
        // does, or a `⌃`-drag. So it reaches only where a drag means something, in the lanes
        // outside the automation rows (an item or a take slips, a band is drawn): nowhere
        // else does a button run or a grip take hold.
        let reaches = |app: &App, p: Pos2| lanes.contains(p) && app.auto_row_at(lanes, p).is_none();
        let swallowed = ctrl_only && pointer_below.press().is_some_and(|p| !reaches(self, p));
        if swallowed {
            self.press_on(crate::gestures::overlays::CTRL_PRESS);
        }
        let pressed = pressed && !swallowed;
        self.window = rect;
        let turned = self.turned(&pointer_below);
        let rows = self.rows();
        self.lanes = lanes;
        Frame {
            rect,
            lanes,
            mods,
            hover,
            over,
            below,
            pressed,
            down,
            released,
            secondary,
            ctrl_click,
            now,
            snap: self.snaps(mods.command),
            turned,
            middle: pointer.middle,
            delta: pointer.delta,
            rows,
            hits: Hits::default(),
            split: None,
            pointer,
            pointer_below,
        }
    }
}
