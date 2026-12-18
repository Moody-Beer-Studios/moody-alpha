//! A pedal board's window (design page `#guitar`): the graph on a dotted ground, In at the
//! left and Out at the right, each node a box in its sort's colour with its name, its light
//! and its ports, cables drawn from an output to an input; under it a line of buttons (+ Add,
//! Split, Mix) and the selected node's rows. A click on a node selects it; a drag moves it on
//! a grid of 8; a drag from an output draws a cable to an input; a drag from an input pulls
//! its cable off, to plug it in elsewhere or let it go; a new cable let go on the ground opens
//! the palette for a node to go there, wired. A click on a light switches the node; a click on a cable
//! selects it, and ⌫ takes it away.
//!
//! A Modular (design page `#modular`) is a board too: a node's controls are ◆ on its right
//! edge, the values control cables move ◆ on its top edge, its MIDI ■ on its top (in) and
//! bottom (out) edges. A control cable is drawn from a ◆ out onto a node and lands on one of
//! its values; a drag on it sets its amount.

use super::*;
use crate::gestures::Kind;
use crate::gestures::mixer as places;
use eframe::egui::Vec2;
use moody_dsp::fx::{Readout, board as dsp_board, builtin_or_node};
use moody_model::board::{BOARD, Board, Cable, IN, MidiCable, OUT};
use std::borrow::Cow;
use std::sync::Mutex;

/// The window's width, the graph's height, and the line of buttons and the selected node's
/// head under it.
pub(crate) const BOARD_W: f32 = 1180.0;
/// The narrowest a board's window of its own gets.
pub(crate) const BOARD_LEAST_W: f32 = 640.0;
pub(crate) const CANVAS_H: f32 = 300.0;
const TOOLS_H: f32 = 26.0;
const HEAD_H: f32 = 22.0;
/// How tall a board's window is at most: its graph, the line, and the rows under them.
pub(crate) const BOARD_MOST_H: f32 = 720.0;
/// A node's box; a Split's and a Mix's are narrower, In's and Out's narrower still.
const NODE_W: f32 = 120.0;
const ROUTE_W: f32 = 72.0;
const JACK_W: f32 = 64.0;
const NODE_H: f32 = 58.0;
const PORT_R: f32 = 5.0;
/// How far apart a node's control outs are at the least: a node with many is taller.
const CONTROL_STEP: f32 = 14.0;
/// Points of a drag along a control cable for its whole range.
const AMOUNT_DRAG: f32 = 100.0;
/// What a port answers within, points from its centre: the nearest port within it.
const PORT_REACH: f32 = 13.0;
/// What a cable answers within, points from its line.
const CABLE_REACH: f32 = 7.0;
/// The room In takes at the left: nodes are placed from its right.
const LEFT: f32 = 16.0 + JACK_W + 24.0;
/// Where Out stands on the graph at the least, from where nodes are placed: the right end
/// of the board as its window first opens. A node placed further right pushes it on.
const OUT_X: f32 = BOARD_W - 32.0 - 16.0 - JACK_W - LEFT;
/// How far the graph zooms out and in.
const LEAST_ZOOM: f32 = 0.4;
const MOST_ZOOM: f32 = 2.0;

/// How a board's graph is seen in its window: moved by `pan` points, and zoomed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardView {
    pub pan: Vec2,
    pub zoom: f32,
}

impl Default for BoardView {
    fn default() -> Self {
        BoardView { pan: Vec2::ZERO, zoom: 1.0 }
    }
}

impl BoardView {
    /// Where the graph's (0, 0), where nodes are placed from, is in the window.
    fn origin(self, canvas: Rect) -> Pos2 {
        canvas.min + vec2(LEFT, 12.0) + self.pan
    }

    /// The point of the graph under `p`.
    fn to_graph(self, canvas: Rect, p: Pos2) -> Vec2 {
        (p - self.origin(canvas)) / self.zoom
    }

    /// Zoomed by `factor` about `p`, which stays where it is.
    fn zoomed(self, canvas: Rect, p: Pos2, factor: f32) -> Self {
        let zoom = (self.zoom * factor).clamp(LEAST_ZOOM, MOST_ZOOM);
        let at = self.to_graph(canvas, p);
        let pan = p - (canvas.min + vec2(LEFT, 12.0)) - at * zoom;
        BoardView { pan, zoom }
    }
}

/// Where a board's parts are in its window.
#[derive(Clone, Debug)]
pub struct BoardLayout {
    pub fx: FxId,
    pub canvas: Rect,
    pub add: Rect,
    pub split: Rect,
    pub mix: Rect,
    pub remove: Rect,
    pub head: Rect,
    /// Fits the whole graph in the window; the ? that shows how the board is played.
    pub fit: Rect,
    pub help: Rect,
    pub view: BoardView,
    pub nodes: Vec<NodeBox>,
    /// Each cable with the points of its line.
    pub cables: Vec<(Cable, Vec<Pos2>)>,
    /// Each control cable by its place among the board's, and each MIDI cable.
    pub wires: Vec<(usize, Vec<Pos2>)>,
    pub midis: Vec<(MidiCable, Vec<Pos2>)>,
    /// The mark before each row, by its value's key: a click shows it on the board's face.
    pub marks: Vec<(&'static str, Rect)>,
}

/// A node as drawn: its box, its light, its ports.
#[derive(Clone, Debug)]
pub struct NodeBox {
    pub id: u32,
    pub rect: Rect,
    pub light: Option<Rect>,
    pub outs: Vec<Pos2>,
    pub ins: Vec<Pos2>,
    /// Its controls out, on its right edge.
    pub controls: Vec<Pos2>,
    /// The values control cables move, on its top edge, by name.
    pub cins: Vec<(String, Pos2)>,
    pub midi_in: Option<Pos2>,
    pub midi_out: Option<Pos2>,
}

/// A cable of any kind, as it is selected: a sound one, a control one by its place among the
/// board's, or a MIDI one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lead {
    Sound(Cable),
    Control(usize),
    Midi(MidiCable),
}

/// A panel's rows, what they are set to, and the built-in they are of.
pub(crate) type PanelParams<'a> = (&'static [ParamDesc], Cow<'a, BTreeMap<String, f64>>, &'static str);

/// What is under a point of the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BoardHit {
    Out(u32, u8),
    In(u32, u8),
    Light(u32),
    Node(u32),
    Cable(Cable),
    /// A control out, and a value a control cable moves (by its place in `cins`).
    ControlOut(u32, u8),
    ControlIn(u32, u8),
    MidiOut(u32),
    MidiIn(u32),
    Wire(usize),
    Midi(MidiCable),
    Ground,
}

/// A node's values under keys of the board's: `n3.drive` for `drive`, made once for each
/// node and kind and kept, as the panel's rows name their values by `&'static str`.
pub(crate) fn node_descs(node: u32, kind: &str) -> &'static [ParamDesc] {
    static MADE: Mutex<BTreeMap<(u32, String), &'static [ParamDesc]>> = Mutex::new(BTreeMap::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(descs) = made.get(&(node, kind.to_string())) {
        return descs;
    }
    let descs: Vec<ParamDesc> = builtin_or_node(kind)
        .map(|b| b.params)
        .unwrap_or_default()
        .iter()
        .map(|d| ParamDesc { name: Box::leak(Board::value_key(node, d.name).into_boxed_str()), ..*d })
        .collect();
    let descs: &'static [ParamDesc] = Box::leak(descs.into_boxed_slice());
    made.insert((node, kind.to_string()), descs);
    descs
}

/// The rows a board's panel shows for `node`: In's or Out's own, or a built-in node's
/// values under the board's keys, with what they are set to; and the built-in they are of.
pub(crate) fn node_params(slot: &FxSlot, node: u32) -> Option<PanelParams<'_>> {
    let FxKind::Builtin { params, .. } = &slot.kind else { return None };
    match node {
        IN => Some((&dsp_board::PARAMS[..dsp_board::OUT_LEVEL as usize], Cow::Borrowed(params), BOARD)),
        OUT => Some((&dsp_board::PARAMS[dsp_board::OUT_LEVEL as usize..], Cow::Borrowed(params), BOARD)),
        id => {
            let board = slot.board();
            let n = board.node(id)?;
            let FxKind::Builtin { name, params } = &n.kind else { return None };
            let known = builtin_or_node(name)?;
            let values = params.iter().map(|(k, v)| (Board::value_key(id, k), *v)).collect();
            Some((node_descs(id, name), Cow::Owned(values), known.name))
        }
    }
}

/// The values shown on a board's face as rows, under the names they were given, with what
/// they are set to. Made once for each set of keys and names, and kept.
pub(crate) fn face_params(slot: &FxSlot) -> Option<PanelParams<'_>> {
    type Faces = BTreeMap<Vec<(String, String)>, &'static [ParamDesc]>;
    static MADE: Mutex<Faces> = Mutex::new(BTreeMap::new());
    let board = slot.board();
    let titles: BTreeMap<String, String> = moody_core::board::keys(slot).into_iter().collect();
    let mut shown = Vec::new();
    let mut values = BTreeMap::new();
    let mut found = Vec::new();
    for e in &board.exposed {
        let Some((desc, value)) = moody_core::board::value(slot, &e.key) else { continue };
        let title = match e.name.clone().filter(|n| !n.is_empty()) {
            Some(name) => name,
            None => titles.get(&e.key).cloned().unwrap_or_else(|| desc.title.to_string()),
        };
        values.insert(e.key.clone(), value);
        found.push(*desc);
        shown.push((e.key.clone(), title));
    }
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let descs = *made.entry(shown.clone()).or_insert_with(|| {
        let descs: Vec<ParamDesc> = shown
            .iter()
            .zip(&found)
            .map(|((key, title), d)| ParamDesc {
                name: Box::leak(key.clone().into_boxed_str()),
                title: Box::leak(title.clone().into_boxed_str()),
                group: "On its face",
                ..*d
            })
            .collect();
        Box::leak(descs.into_boxed_slice())
    });
    Some((descs, Cow::Owned(values), BOARD))
}

/// The built-in a board's value is of: a node's own, for how it is written.
pub(crate) fn key_builtin(slot: &FxSlot, key: &str) -> Option<&'static str> {
    let moody_model::board::ValueKey::Node(id, _) = Board::parse_key(key) else { return None };
    match &slot.board().node(id)?.kind {
        FxKind::Builtin { name, .. } => builtin_or_node(name).map(|b| b.name),
        FxKind::Plugin { .. } => None,
    }
}

/// A node's height: taller for many controls out.
fn node_h(board: &Board, id: u32) -> f32 {
    let n = board.all_ports(id).controls.len() as f32;
    NODE_H.max((n + 1.0) * CONTROL_STEP + if n > 1.0 { 22.0 } else { 0.0 })
}

/// The values of node `id` that control cables move, in the order they were first wired.
fn moved_values(board: &Board, id: u32) -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for w in board.wires.iter().filter(|w| w.to == id) {
        if !values.contains(&w.value) {
            values.push(w.value.clone());
        }
    }
    values
}

fn node_w(board: &Board, id: u32) -> f32 {
    match id {
        IN | OUT => JACK_W,
        _ => match board.node(id).map(|n| n.kind.name()) {
            Some("split" | "mix") => ROUTE_W,
            _ => NODE_W,
        },
    }
}

/// Where In and Out stand on the graph: In left of where nodes are placed, Out right of
/// them all; both halfway down the board as it first opens.
fn jacks(board: &Board) -> [(u32, Vec2); 2] {
    let mid = (CANVAS_H - NODE_H) * 0.5 - 12.0;
    let right = board.nodes.iter().map(|n| n.x + node_w(board, n.id) + 40.0).fold(OUT_X, f32::max);
    [(IN, vec2(16.0 - LEFT, mid)), (OUT, vec2(right, mid))]
}

/// Where each node is drawn in `canvas` seen through `view`: In and Out at the graph's ends,
/// the rest where they were put, `moving` drawn where a drag has it.
pub(crate) fn node_boxes(board: &Board, canvas: Rect, view: BoardView, moving: Option<(u32, Pos2)>) -> Vec<NodeBox> {
    let (origin, z) = (view.origin(canvas), view.zoom);
    let mut ids: Vec<(u32, Pos2)> = jacks(board).iter().map(|(id, at)| (*id, origin + *at * z)).collect();
    ids.extend(board.nodes.iter().map(|n| (n.id, origin + vec2(n.x, n.y) * z)));
    ids.into_iter()
        .map(|(id, at)| {
            let at = moving.filter(|(m, _)| *m == id).map_or(at, |(_, to)| to);
            let rect = Rect::from_min_size(at, vec2(node_w(board, id), node_h(board, id)) * z);
            let ports = board.all_ports(id);
            let (outs, ins) = (ports.outs, ports.ins);
            let side = |x: f32, n: u8| -> Vec<Pos2> {
                (0..n).map(|k| pos2(x, rect.top() + rect.height() * (k as f32 + 1.0) / (n as f32 + 1.0))).collect()
            };
            let named = board.node(id).is_some_and(|n| !matches!(n.kind.name(), "split" | "mix"));
            let light =
                named.then(|| Rect::from_center_size(pos2(rect.right() - 14.0 * z, rect.top() + 12.0 * z), vec2(12.0, 12.0) * z));
            // Controls below a sound out, or down the whole edge on a node of controls only.
            let n = ports.controls.len();
            // Many go below the node's title and light.
            let top = if n > 1 { 22.0 * z } else { 0.0 };
            let (from, span) = if outs > 0 { (0.5, 0.5) } else { (0.0, 1.0) };
            let room = rect.height() - top;
            let controls = (0..n)
                .map(|k| pos2(rect.right(), rect.top() + top + room * (from + span * (k as f32 + 1.0) / (n as f32 + 1.0))))
                .collect();
            // The values moved along the top.
            let start = 0.0;
            let moved = moved_values(board, id);
            let room = rect.width() - start - if light.is_some() { 28.0 * z } else { 0.0 };
            let cins = moved
                .into_iter()
                .enumerate()
                .map(|(k, v)| {
                    let x = rect.left() + start + room * (k as f32 + 1.0) / (n_of(board, id) as f32 + 1.0);
                    (v, pos2(x, rect.top()))
                })
                .collect();
            // MIDI comes in at the left, high, and goes out at the right, low: below a sound in
            // or out where it has one.
            let midi_in = ports.midi_in.then(|| pos2(rect.left(), rect.top() + rect.height() * 0.3));
            let midi_out = ports.midi_out.then(|| pos2(rect.right(), rect.top() + rect.height() * 0.75));
            NodeBox {
                id,
                rect,
                light,
                outs: side(rect.right(), outs),
                ins: side(rect.left(), ins),
                controls,
                cins,
                midi_in,
                midi_out,
            }
        })
        .collect()
}

/// How many values of node `id` control cables move.
fn n_of(board: &Board, id: u32) -> usize {
    moved_values(board, id).len()
}

/// A cable's line from `a` to `b`, as points.
fn cable_points(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let dx = ((b.x - a.x).abs() * 0.5).max(30.0);
    curve(a, a + vec2(dx, 0.0), b - vec2(dx, 0.0), b)
}

/// A control cable's line: out of a right edge, down into a top edge.
fn control_points(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let dx = ((b.x - a.x).abs() * 0.5).max(30.0);
    // From below, it turns over the top in a short hook rather than a tall loop.
    let dy = if a.y > b.y { 16.0 } else { ((b.y - a.y) * 0.5).max(30.0) };
    curve(a, a + vec2(dx, 0.0), b - vec2(0.0, dy), b)
}

/// A MIDI cable's line: out of a right edge into a left one, as a sound cable.
fn midi_points(a: Pos2, b: Pos2) -> Vec<Pos2> {
    cable_points(a, b)
}

fn curve(a: Pos2, c1: Pos2, c2: Pos2, b: Pos2) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let t = i as f32 / 24.0;
            let u = 1.0 - t;
            let p = u * u * u * a.to_vec2()
                + 3.0 * u * u * t * c1.to_vec2()
                + 3.0 * u * t * t * c2.to_vec2()
                + t * t * t * b.to_vec2();
            p.to_pos2()
        })
        .collect()
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

fn port_of(boxes: &[NodeBox], id: u32, out: bool, k: u8) -> Option<Pos2> {
    let b = boxes.iter().find(|b| b.id == id)?;
    (if out { &b.outs } else { &b.ins }).get(k as usize).copied()
}

/// "3" or "3.1", "in", "out", as the board's actions take a port.
fn port_text(node: u32, port: u8) -> String {
    let node = match node {
        IN => "in".to_string(),
        OUT => "out".to_string(),
        n => n.to_string(),
    };
    if port == 0 { node } else { format!("{node}.{port}") }
}

/// "2.1>5", as the board's actions take a cable.
fn cable_text(c: Cable) -> String {
    format!("{}>{}", port_text(c.from, c.out), port_text(c.to, c.input))
}

/// The cable of any kind whose line passes within reach of `p`: the nearest.
fn cable_at(layout: &BoardLayout, p: Pos2) -> Option<Lead> {
    let near = |points: &[Pos2]| points.windows(2).map(|w| distance_to_segment(p, w[0], w[1])).fold(f32::INFINITY, f32::min);
    let sound = layout.cables.iter().map(|(c, points)| (Lead::Sound(*c), near(points)));
    let control = layout.wires.iter().map(|(n, points)| (Lead::Control(*n), near(points)));
    let midi = layout.midis.iter().map(|(m, points)| (Lead::Midi(*m), near(points)));
    sound.chain(control).chain(midi).filter(|(_, d)| *d < CABLE_REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(c, _)| c)
}

/// A control cable's amount as it reads on the cable: octaves for a pitch, else percent.
fn amount_text(board: &Board, place: usize, amount: f64) -> String {
    let w = &board.wires[place];
    let pitch = board
        .node(w.to)
        .and_then(|n| builtin_or_node(n.kind.name()))
        .and_then(|b| b.param(&w.value))
        .is_some_and(|d| d.unit == moody_dsp::fx::Unit::Semitones);
    let text = if pitch { format!("{amount:+.2} oct") } else { format!("{:+.0} %", amount * 100.0) };
    text.replace('-', "−")
}

/// Where a node goes that is put down at `p`: centred on it, on the grid.
fn drop_place(layout: &BoardLayout, p: Pos2) -> (f32, f32) {
    let at = layout.view.to_graph(layout.canvas, p) - vec2(NODE_W, NODE_H) * 0.5;
    (((at.x / 8.0).round() * 8.0).max(0.0), ((at.y / 8.0).round() * 8.0).max(0.0))
}

impl App {
    /// The board's parts in its window's panel, with rows below them in `list`.
    pub(super) fn board_layout(&self, slot: &FxSlot, rect: Rect) -> BoardLayout {
        let canvas =
            Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + PARAMS_HEAD + 2.0), vec2(rect.width() - 16.0, CANVAS_H));
        let tools = Rect::from_min_size(pos2(canvas.left(), canvas.bottom() + 4.0), vec2(canvas.width(), TOOLS_H - 4.0));
        let button = |n: usize, w: f32| {
            Rect::from_min_size(pos2(tools.right() - 4.0 * 64.0 + 64.0 * n as f32, tools.top()), vec2(w, 20.0))
        };
        let head = Rect::from_min_size(pos2(canvas.left(), tools.bottom() + 4.0), vec2(canvas.width(), HEAD_H));
        let moving = match &self.mixer.press {
            MixPress::BoardNode { fx, node, to, moved: true, .. } if *fx == slot.id => Some((*node, *to)),
            _ => None,
        };
        let board = slot.board();
        let view = self.board_view(slot.id);
        let nodes = node_boxes(&board, canvas, view, moving);
        let cables = board
            .cables
            .iter()
            .filter_map(|c| {
                let (a, b) = (port_of(&nodes, c.from, true, c.out)?, port_of(&nodes, c.to, false, c.input)?);
                Some((*c, cable_points(a, b)))
            })
            .collect();
        let wires = board
            .wires
            .iter()
            .enumerate()
            .filter_map(|(n, w)| {
                let a = *nodes.iter().find(|b| b.id == w.from)?.controls.get(w.out as usize)?;
                let b = nodes.iter().find(|b| b.id == w.to)?.cins.iter().find(|(v, _)| *v == w.value)?.1;
                Some((n, control_points(a, b)))
            })
            .collect();
        let midis = board
            .midi
            .iter()
            .filter_map(|m| {
                let a = nodes.iter().find(|b| b.id == m.from)?.midi_out?;
                let b = nodes.iter().find(|b| b.id == m.to)?.midi_in?;
                Some((*m, midi_points(a, b)))
            })
            .collect();
        BoardLayout {
            fx: slot.id,
            canvas,
            add: button(0, 58.0),
            split: button(1, 58.0),
            mix: button(2, 58.0),
            remove: button(3, 58.0),
            head,
            fit: Rect::from_min_size(pos2(tools.left(), tools.top()), vec2(40.0, 20.0)),
            help: Rect::from_min_size(pos2(tools.left() + 46.0, tools.top()), vec2(20.0, 20.0)),
            view,
            nodes,
            cables,
            wires,
            midis,
            marks: Vec::new(),
        }
    }

    /// How the graph of the board `fx` is seen: as it first opens until it is moved.
    pub(crate) fn board_view(&self, fx: FxId) -> BoardView {
        self.mixer.board_view.get(&fx).copied().unwrap_or_default()
    }

    /// The view of the board `fx` that shows its whole graph in `canvas`, no larger than
    /// as it first opens.
    fn fitted_view(&self, fx: FxId, canvas: Rect) -> BoardView {
        let Some((_, slot)) = self.find_fx(fx) else { return BoardView::default() };
        let board = slot.board();
        let mut all = Rect::NOTHING;
        for b in node_boxes(&board, canvas, BoardView::default(), None) {
            all = all.union(b.rect);
        }
        let room = canvas.shrink(16.0);
        let zoom = (room.width() / all.width()).min(room.height() / all.height()).clamp(LEAST_ZOOM, 1.0);
        // Where the graph's box would be at that zoom, put in the middle of the room.
        let start = BoardView { pan: Vec2::ZERO, zoom };
        let from = start.origin(canvas) + (all.min - BoardView::default().origin(canvas)) * zoom;
        let pan = room.center() - (from + all.size() * zoom * 0.5);
        BoardView { pan, zoom }
    }

    /// The wheel or a pinch over the graph of a board: the wheel moves it, with ⌘ it zooms
    /// about the pointer, as a pinch does.
    pub(super) fn turn_board(&mut self, layout: &BoardLayout, p: Pos2, event: &egui::Event) {
        let Some(place) = self.board_place(layout, p) else { return };
        let fx = layout.fx;
        let view = self.board_view(fx);
        let view = match event {
            egui::Event::Zoom(z) => {
                self.did(place, Kind::Pinch);
                view.zoomed(layout.canvas, p, *z)
            }
            egui::Event::MouseWheel { modifiers, .. } => {
                self.did(place, Kind::Wheel);
                let d = crate::scroll::wheel(std::slice::from_ref(event));
                if modifiers.command {
                    view.zoomed(layout.canvas, p, (d.y * 0.004).exp())
                } else {
                    BoardView { pan: view.pan + d, ..view }
                }
            }
            _ => return,
        };
        self.mixer.board_view.insert(fx, view);
    }

    /// The node whose rows a board's window shows: In until another is clicked.
    pub(crate) fn board_node(&self, fx: FxId) -> u32 {
        let node = self.mixer.board_sel.get(&fx).copied().unwrap_or(IN);
        match self.find_fx(fx) {
            Some((_, slot)) if node == IN || node == OUT || slot.board().node(node).is_some() => node,
            _ => IN,
        }
    }

    pub(crate) fn board_hit(&self, layout: &BoardLayout, p: Pos2) -> Option<BoardHit> {
        if !layout.canvas.contains(p) {
            return None;
        }
        // The nearest port within reach: a Mix's inputs lie closer together than that.
        let port = layout
            .nodes
            .iter()
            .flat_map(|b| {
                let outs = b.outs.iter().enumerate().map(|(k, q)| (BoardHit::Out(b.id, k as u8), *q));
                let ins = b.ins.iter().enumerate().map(|(k, q)| (BoardHit::In(b.id, k as u8), *q));
                let controls = b.controls.iter().enumerate().map(|(k, q)| (BoardHit::ControlOut(b.id, k as u8), *q));
                let cins = b.cins.iter().enumerate().map(|(k, (_, q))| (BoardHit::ControlIn(b.id, k as u8), *q));
                let midi = b.midi_in.map(|q| (BoardHit::MidiIn(b.id), q)).into_iter();
                let midi = midi.chain(b.midi_out.map(|q| (BoardHit::MidiOut(b.id), q)));
                outs.chain(ins).chain(controls).chain(cins).chain(midi).collect::<Vec<_>>()
            })
            .map(|(hit, q)| (hit, (q - p).length()))
            .filter(|(_, d)| *d < PORT_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((hit, _)) = port {
            return Some(hit);
        }
        for b in layout.nodes.iter().rev() {
            if b.light.is_some_and(|l| l.expand(2.0).contains(p)) {
                return Some(BoardHit::Light(b.id));
            }
            if b.rect.contains(p) {
                return Some(BoardHit::Node(b.id));
            }
        }
        match cable_at(layout, p) {
            Some(Lead::Sound(c)) => Some(BoardHit::Cable(c)),
            Some(Lead::Control(n)) => Some(BoardHit::Wire(n)),
            Some(Lead::Midi(m)) => Some(BoardHit::Midi(m)),
            None => Some(BoardHit::Ground),
        }
    }

    /// The place of the gestures' table a point of a board's window is on, where it is on
    /// the board's own parts.
    pub(super) fn board_place(&self, layout: &BoardLayout, p: Pos2) -> Option<crate::gestures::Place> {
        if layout.marks.iter().any(|(_, r)| r.contains(p)) {
            return Some(places::BOARD_MARK);
        }
        if [layout.add, layout.split, layout.mix, layout.remove, layout.fit].iter().any(|r| r.contains(p)) {
            return Some(places::BOARD_BUTTON);
        }
        if layout.help.contains(p) {
            return Some(places::BOARD_HELP);
        }
        Some(match self.board_hit(layout, p)? {
            BoardHit::Out(..) => places::BOARD_OUTPUT,
            BoardHit::In(..) => places::BOARD_INPUT,
            BoardHit::Light(_) => places::BOARD_LIGHT,
            BoardHit::Node(_) => places::BOARD_NODE,
            BoardHit::Cable(_) => places::BOARD_CABLE,
            BoardHit::ControlOut(..) => places::BOARD_CONTROL_OUT,
            BoardHit::ControlIn(..) => places::BOARD_CONTROL_IN,
            BoardHit::MidiOut(_) | BoardHit::MidiIn(_) => places::BOARD_MIDI_PORT,
            BoardHit::Wire(_) => places::BOARD_CONTROL_CABLE,
            BoardHit::Midi(_) => places::BOARD_MIDI_CABLE,
            BoardHit::Ground => places::BOARD_GROUND,
        })
    }

    /// A press on a board's own parts. Returns whether it was one.
    pub(super) fn press_board(&mut self, fx: FxId, layout: &BoardLayout, p: Pos2, now: f64) -> bool {
        let Some((_, slot)) = self.find_fx(fx) else { return false };
        let board = slot.board().into_owned();
        let sel = self.board_node(fx);
        // Backspace and Delete are the board's while its graph was pressed last.
        self.mixer.board_keys = layout.canvas.contains(p).then_some(fx);
        if let Some((key, _)) = layout.marks.iter().find(|(_, r)| r.contains(p)) {
            self.does(Kind::Click);
            self.act("board.toggle_exposed", json!({ "fx": fx.to_string(), "key": key }));
            return true;
        }
        if layout.fit.contains(p) {
            self.does(Kind::Click);
            let view = self.fitted_view(fx, layout.canvas);
            self.mixer.board_view.insert(fx, view);
            return true;
        }
        if layout.help.contains(p) {
            return true;
        }
        if [layout.add, layout.split, layout.mix, layout.remove].iter().any(|r| r.contains(p)) {
            self.does(Kind::Click);
            return self.board_button(fx, &board, sel, layout, p);
        }
        let Some(hit) = self.board_hit(layout, p) else { return false };
        // A cable stays selected only while it is clicked again.
        if !matches!(hit, BoardHit::Cable(_) | BoardHit::Wire(_) | BoardHit::Midi(_)) {
            self.mixer.board_cable = None;
        }
        match hit {
            BoardHit::Light(node) => {
                self.does(Kind::Click);
                self.act("board.toggle_node", json!({ "fx": fx.to_string(), "node": node }));
            }
            BoardHit::Node(node) if self.double(Clicked::BoardNode(fx, node), now) => {
                // A plug-in's node opens its own editor.
                self.does(Kind::Double);
                if let Some(n) = board.node(node).filter(|n| matches!(n.kind, FxKind::Plugin { .. })) {
                    self.open_node_editor(fx, n);
                }
            }
            BoardHit::Node(node) => {
                let at = layout.nodes.iter().find(|b| b.id == node).map_or(p, |b| b.rect.min);
                let movable = node != IN && node != OUT;
                self.mixer.press = MixPress::BoardNode { fx, node, grab: p - at, at: p, to: at, moved: false, movable };
            }
            BoardHit::Out(node, out) => {
                self.mixer.press = MixPress::BoardWire { fx, from: (node, out), unplug: None, now: p };
            }
            BoardHit::In(node, input) => {
                // The last cable plugged in there comes off with the pointer.
                let Some(cable) = board.cables.iter().rev().find(|c| c.to == node && c.input == input).copied() else {
                    return true;
                };
                self.mixer.press = MixPress::BoardWire { fx, from: (cable.from, cable.out), unplug: Some(cable), now: p };
            }
            BoardHit::Cable(c) if self.double(Clicked::BoardCable(fx), now) => {
                // The palette chooses an fx to go into the cable, where it was pressed.
                self.does(Kind::Double);
                self.mixer.board_cable = None;
                let (x, y) = drop_place(layout, p);
                self.choose_board_node(json!({ "fx": fx.to_string(), "x": x, "y": y, "into": cable_text(c) }));
            }
            BoardHit::Cable(c) => {
                self.does(Kind::Click);
                self.mixer.board_cable = Some((fx, Lead::Sound(c)));
            }
            BoardHit::ControlOut(node, out) => {
                self.mixer.press = MixPress::BoardLead { fx, from: (node, out), midi: false, unplug: None, now: p };
            }
            BoardHit::MidiOut(node) => {
                self.mixer.press = MixPress::BoardLead { fx, from: (node, 0), midi: true, unplug: None, now: p };
            }
            // The last cable in comes off with the pointer.
            BoardHit::ControlIn(node, k) => {
                let value = layout.nodes.iter().find(|b| b.id == node).and_then(|b| b.cins.get(k as usize)).map(|(v, _)| v);
                let Some(place) = board.wires.iter().rposition(|w| w.to == node && Some(&w.value) == value) else { return true };
                let w = &board.wires[place];
                self.mixer.press =
                    MixPress::BoardLead { fx, from: (w.from, w.out), midi: false, unplug: Some(Lead::Control(place)), now: p };
            }
            BoardHit::MidiIn(node) => {
                let Some(m) = board.midi.iter().rev().find(|m| m.to == node).copied() else { return true };
                self.mixer.press = MixPress::BoardLead { fx, from: (m.from, 0), midi: true, unplug: Some(Lead::Midi(m)), now: p };
            }
            // Selected at once; dragged, its amount follows the pointer.
            BoardHit::Wire(place) => {
                self.mixer.board_cable = Some((fx, Lead::Control(place)));
                let from = board.wires.get(place).map_or(0.0, |w| w.amount);
                self.mixer.press = MixPress::BoardAmount { fx, place, at: p, from, to: from, moved: false };
            }
            BoardHit::Midi(m) => {
                self.does(Kind::Click);
                self.mixer.board_cable = Some((fx, Lead::Midi(m)));
            }
            BoardHit::Ground if self.double(Clicked::BoardGround(fx), now) => {
                // The palette chooses an fx to go there, joined to nothing.
                self.does(Kind::Double);
                let (x, y) = drop_place(layout, p);
                self.choose_board_node(json!({ "fx": fx.to_string(), "x": x, "y": y }));
            }
            // Dragged, the ground moves the view; let go where it was, it is a click.
            BoardHit::Ground => {
                self.mixer.press = MixPress::BoardPan { fx, at: p, from: self.board_view(fx).pan, moved: false };
            }
        }
        true
    }

    /// The palette, to choose a node for the board with `given` (its place, and what it is
    /// wired to), drawn in the board's own window where it has one.
    fn choose_board_node(&mut self, given: serde_json::Value) {
        let fx = given["fx"].as_str().and_then(|f| f.parse::<FxId>().ok());
        self.run_menu_with("board.add_node", given);
        if let Some(fx) = fx {
            self.palette_in_board(fx);
        }
    }

    /// A palette just opened from the window of the board `fx` is drawn in that window,
    /// where it is one of its own: the main window does not come forward for it.
    fn palette_in_board(&mut self, fx: FxId) {
        if self.palette.is_some() && self.mixer.own_windows().contains(&fx) {
            self.out.palette_in = Some(crate::panelwindow::Second::Board(fx));
        }
    }

    /// Backspace or Delete while the board `keys` names was pressed last: the selected
    /// cable goes, or else the selected node, as Remove takes it. Whether there was such a
    /// board.
    pub(crate) fn delete_board_node(&mut self) -> bool {
        let Some(fx) = self.mixer.board_keys else { return false };
        if self.fx_window(fx).is_none() {
            self.mixer.board_keys = None;
            return false;
        }
        if let Some((_, lead)) = self.mixer.board_cable.take().filter(|(f, _)| *f == fx) {
            self.unplug_lead(fx, lead);
            return true;
        }
        match self.board_node(fx) {
            IN | OUT => self.message = "In and Out stay on the board".into(),
            node => {
                self.act("board.remove_node", json!({ "fx": fx.to_string(), "node": node }));
                self.mixer.board_sel.insert(fx, IN);
            }
        }
        true
    }

    /// Takes a cable of any kind away, as one undo step.
    fn unplug_lead(&mut self, fx: FxId, lead: Lead) {
        let fxs = fx.to_string();
        match lead {
            Lead::Sound(c) => {
                let (from, to) = (port_text(c.from, c.out), port_text(c.to, c.input));
                self.act("board.disconnect", json!({ "fx": fxs, "from": from, "to": to }));
            }
            Lead::Control(place) => {
                let Some(w) = self.find_fx(fx).and_then(|(_, s)| s.board().wires.get(place).cloned()) else { return };
                let from = port_text(w.from, w.out);
                self.act("board.unwire", json!({ "fx": fxs, "from": from, "to": w.to, "value": w.value }));
            }
            Lead::Midi(m) => self.act("board.disconnect_midi", json!({ "fx": fxs, "from": m.from, "to": m.to })),
        }
    }

    /// The buttons under the board. Add: an fx chosen in the palette, after the selected
    /// node in its first cable out, as Split puts a Split; Mix puts a Mix before it, in its
    /// first cable in; Remove takes it away.
    fn board_button(&mut self, fx: FxId, board: &Board, sel: u32, layout: &BoardLayout, p: Pos2) -> bool {
        let out = board.cables.iter().find(|c| c.from == sel).copied();
        let into = board.cables.iter().find(|c| c.to == sel).copied();
        let text = cable_text;
        let (x, y) = self.free_place(board, sel);
        let mut given = json!({ "fx": fx.to_string(), "x": x, "y": y, "into": out.map(text).unwrap_or_default() });
        if layout.remove.contains(p) {
            match sel {
                IN | OUT => self.message = "In and Out stay on the board".into(),
                node => {
                    self.act("board.remove_node", json!({ "fx": fx.to_string(), "node": node }));
                    self.mixer.board_sel.insert(fx, IN);
                }
            }
        } else if layout.add.contains(p) {
            self.run_menu_with("board.add_node", given);
            self.palette_in_board(fx);
        } else if layout.split.contains(p) {
            given["kind"] = json!("split");
            self.act("board.add_node", given);
        } else {
            given["kind"] = json!("mix");
            given["into"] = json!(into.map(text).unwrap_or_default());
            self.act("board.add_node", given);
        }
        true
    }

    /// A place on the board for a new node: right of the selected one, or the first free
    /// one along the middle, on the grid.
    fn free_place(&self, board: &Board, sel: u32) -> (f32, f32) {
        let start = match board.node(sel) {
            Some(n) => (n.x + NODE_W + 24.0, n.y),
            None if sel == OUT => ((jacks(board)[1].1.x - NODE_W - 40.0).max(0.0), 120.0),
            None => (0.0, 120.0),
        };
        let free = |x: f32, y: f32| {
            let r = Rect::from_min_size(pos2(x, y), vec2(NODE_W, NODE_H)).expand(6.0);
            board.nodes.iter().all(|n| !r.intersects(Rect::from_min_size(pos2(n.x, n.y), vec2(NODE_W, NODE_H))))
        };
        let most_x = (jacks(board)[1].1.x - NODE_W - 40.0).max(0.0);
        for dy in [0.0, 72.0, -72.0, 144.0, -144.0] {
            let y = (start.1 + dy).clamp(0.0, CANVAS_H - NODE_H - 24.0);
            let mut x = start.0.min(most_x);
            while x <= most_x {
                if free(x, y) {
                    return ((x / 8.0).round() * 8.0, (y / 8.0).round() * 8.0);
                }
                x += 32.0;
            }
        }
        (start.0.min(most_x), start.1)
    }

    /// A drag on the board: a node follows the pointer on the grid, a cable's loose end does.
    pub(super) fn drag_board(&mut self, p: Pos2) {
        match &mut self.mixer.press {
            MixPress::BoardNode { grab, at, to, moved, movable, .. } => {
                if !*movable {
                    return;
                }
                if !*moved && (p - *at).length() <= 4.0 {
                    return;
                }
                *moved = true;
                let raw = p - *grab;
                *to = raw;
            }
            MixPress::BoardWire { now, .. } | MixPress::BoardLead { now, .. } => *now = p,
            MixPress::BoardAmount { at, from, to, moved, .. } => {
                if !*moved && (p.y - at.y).abs() <= 2.0 {
                    return;
                }
                *moved = true;
                *to = (*from + ((at.y - p.y) / AMOUNT_DRAG) as f64).clamp(-1.0, 1.0);
            }
            MixPress::BoardPan { fx, at, from, moved } => {
                if !*moved && (p - *at).length() <= 3.0 {
                    return;
                }
                *moved = true;
                let (fx, pan) = (*fx, *from + (p - *at));
                let view = self.board_view(fx);
                self.mixer.board_view.insert(fx, BoardView { pan, ..view });
            }
            _ => return,
        }
        self.does(Kind::Drag);
    }

    /// The board's press let go at `at`.
    pub(super) fn release_board(&mut self, press: MixPress, at: Option<Pos2>) {
        match press {
            MixPress::BoardNode { fx, node, moved: false, .. } => {
                self.does(Kind::Click);
                if self.mixer.board_sel.insert(fx, node) != Some(node) {
                    self.scroll_fx_window(fx, 0.0);
                }
            }
            MixPress::BoardPan { moved: false, .. } | MixPress::BoardAmount { moved: false, .. } => self.does(Kind::Click),
            MixPress::BoardAmount { fx, place, to, .. } => {
                let Some(w) = self.find_fx(fx).and_then(|(_, s)| s.board().wires.get(place).cloned()) else { return };
                let amount = (to * 100.0).round();
                let args = json!({ "fx": fx.to_string(), "from": port_text(w.from, w.out), "to": w.to, "value": w.value, "amount": amount });
                self.act("board.wire", args);
            }
            MixPress::BoardLead { fx, from, midi, unplug, .. } => self.release_lead(fx, from, midi, unplug, at),
            MixPress::BoardNode { fx, node, to, .. } => {
                let Some(layout) = self.fx_window(fx).and_then(|w| w.params.board) else { return };
                let at = layout.view.to_graph(layout.canvas, to);
                let (x, y) = (at.x.max(0.0), at.y.max(0.0));
                self.act("board.move_node", json!({ "fx": fx.to_string(), "node": node, "x": x, "y": y }));
                self.mixer.board_sel.insert(fx, node);
            }
            MixPress::BoardWire { fx, from, unplug, .. } => {
                let Some(layout) = self.fx_window(fx).and_then(|w| w.params.board) else { return };
                let Some((_, slot)) = self.find_fx(fx) else { return };
                let board = slot.board().into_owned();
                let hit = at.and_then(|p| self.board_hit(&layout, p));
                // On a node's box: its first input with nothing in it, else its first.
                let free_input = |node: u32| {
                    let ins = board.ports(node).1;
                    (ins > 0).then(|| {
                        let taken = |k: u8| board.cables.iter().any(|c| c.to == node && c.input == k && Some(*c) != unplug);
                        (node, (0..ins).find(|k| !taken(*k)).unwrap_or(0))
                    })
                };
                let onto = match hit {
                    Some(BoardHit::In(node, input)) => Some((node, input)),
                    Some(BoardHit::Node(node) | BoardHit::Light(node)) if node != from.0 => free_input(node),
                    _ => None,
                };
                let args = |to: (u32, u8)| {
                    let mut args =
                        json!({ "fx": fx.to_string(), "from": port_text(from.0, from.1), "to": port_text(to.0, to.1) });
                    if let Some(c) = unplug {
                        args["unplug"] = json!(cable_text(c));
                    }
                    args
                };
                match (onto, hit, unplug) {
                    // Back where it was: nothing changes.
                    (Some(to), _, Some(c)) if (c.to, c.input) == to => {}
                    (Some(to), ..) => self.act("board.connect", args(to)),
                    // A new cable on the ground, or on a cable: a new node goes there, the
                    // cable into it.
                    (None, Some(BoardHit::Ground | BoardHit::Cable(_)), None) => {
                        let (x, y) = drop_place(&layout, at.expect("a hit has a point"));
                        self.choose_board_node(
                            json!({ "fx": fx.to_string(), "x": x, "y": y, "from": port_text(from.0, from.1) }),
                        );
                    }
                    // A cable pulled off its input and let go on no input: taken away.
                    (None, _, Some(c)) => self.act(
                        "board.disconnect",
                        json!({ "fx": fx.to_string(), "from": port_text(c.from, c.out), "to": port_text(c.to, c.input) }),
                    ),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// A control or MIDI cable let go at `at`: onto a value or a node that takes MIDI it joins
    /// them; one pulled off and let go anywhere else is taken away.
    fn release_lead(&mut self, fx: FxId, from: (u32, u8), midi: bool, unplug: Option<Lead>, at: Option<Pos2>) {
        let Some(layout) = self.fx_window(fx).and_then(|w| w.params.board) else { return };
        let Some((_, slot)) = self.find_fx(fx) else { return };
        let board = slot.board().into_owned();
        let hit = at.and_then(|p| self.board_hit(&layout, p));
        let fxs = fx.to_string();
        let node_of = |hit: Option<BoardHit>| match hit? {
            BoardHit::Node(n) | BoardHit::Light(n) | BoardHit::ControlIn(n, _) | BoardHit::MidiIn(n) => Some(n),
            BoardHit::In(n, _) | BoardHit::Out(n, _) | BoardHit::ControlOut(n, _) | BoardHit::MidiOut(n) => Some(n),
            _ => None,
        };
        if midi {
            let onto = node_of(hit).filter(|n| *n != from.0 && board.all_ports(*n).midi_in);
            match (onto, unplug) {
                (Some(to), Some(Lead::Midi(m))) if m.to == to => {}
                (Some(to), unplug) => {
                    if let Some(lead) = unplug {
                        self.unplug_lead(fx, lead);
                    }
                    self.act("board.connect_midi", json!({ "fx": fxs, "from": from.0, "to": to }));
                }
                (None, Some(lead)) => self.unplug_lead(fx, lead),
                (None, None) => {}
            }
            return;
        }
        let was = unplug.and_then(|l| match l {
            Lead::Control(place) => board.wires.get(place).cloned(),
            _ => None,
        });
        let onto = node_of(hit).filter(|n| *n != from.0 && *n != IN && *n != OUT);
        let value = match hit {
            Some(BoardHit::ControlIn(n, k)) => {
                layout.nodes.iter().find(|b| b.id == n).and_then(|b| b.cins.get(k as usize)).map(|(v, _)| v.clone())
            }
            _ => None,
        };
        if let (Some(w), Some(to), Some(v)) = (&was, onto, &value)
            && w.to == to
            && w.value == *v
        {
            return;
        }
        if let Some(w) = &was {
            self.unplug_lead(fx, Lead::Control(board.wires.iter().position(|o| o == w).unwrap_or(0)));
        }
        let Some(to) = onto else { return };
        let amount = was.as_ref().map_or(50.0, |w| (w.amount * 100.0).round());
        let mut given = json!({ "fx": fxs, "from": port_text(from.0, from.1), "to": to, "amount": amount });
        match value {
            Some(v) => {
                given["value"] = json!(v);
                self.act("board.wire", given);
            }
            // On a box: the palette chooses which of its values it moves.
            None => {
                self.run_menu_with("board.wire", given);
                self.palette_in_board(fx);
            }
        }
    }

    /// The board: its ground, cables, nodes and the line under it.
    pub(super) fn draw_board(&self, painter: &Painter, fx: FxId, slot: &FxSlot, layout: &BoardLayout) {
        let t = &self.theme;
        let board = slot.board();
        let canvas = layout.canvas;
        let whole = painter;
        whole.rect_filled(canvas, 4.0, t.bg);
        // What is moved or zoomed past the board's edge is cut off there.
        let clipped = painter.with_clip_rect(canvas.shrink(1.0).intersect(painter.clip_rect()));
        let painter = &clipped;
        let view = layout.view;
        // The dotted ground, on the grid's every fourth point, moving with the graph.
        let step = 32.0 * view.zoom;
        let first = view.origin(canvas) + vec2(-8.0, -4.0) * view.zoom;
        let start = |from: f32, at: f32| at - ((at - from) / step).floor() * step;
        let mut y = start(canvas.top(), first.y);
        while y < canvas.bottom() {
            let mut x = start(canvas.left(), first.x);
            while x < canvas.right() {
                painter.circle_filled(pos2(x, y), 0.8, t.line);
                x += step;
            }
            y += step;
        }
        let sel = self.board_node(fx);
        let boxes = &layout.nodes;
        let lead = self.mixer.board_cable.filter(|(f, _)| *f == fx).map(|(_, c)| c);
        let chosen = match lead {
            Some(Lead::Sound(c)) => Some(c),
            _ => None,
        };
        let pointer = self.mixer.windows.over.filter(|(f, _)| *f == fx).map(|(_, p)| p);
        let near = pointer.filter(|_| matches!(self.mixer.press, MixPress::None)).and_then(|p| cable_at(layout, p));
        let under = match near {
            Some(Lead::Sound(c)) => Some(c),
            _ => None,
        };
        // Cables first, under the nodes; those of the selected node lit, the selected cable
        // thicker with a glow, the one under the pointer a little brighter.
        for (c, points) in &layout.cables {
            if let MixPress::BoardWire { fx: f, unplug: Some(u), .. } = &self.mixer.press
                && *f == fx
                && u == c
            {
                continue;
            }
            if chosen == Some(*c) {
                painter.add(egui::Shape::line(points.clone(), Stroke::new(7.0, t.accent.gamma_multiply(0.25))));
                painter.add(egui::Shape::line(points.clone(), Stroke::new(3.0, t.accent)));
                continue;
            }
            let hot = c.from == sel || c.to == sel;
            let ink = match (hot, under == Some(*c)) {
                (true, _) => t.accent,
                (false, true) => t.text,
                (false, false) => t.dim.gamma_multiply(0.8),
            };
            painter.add(egui::Shape::line(points.clone(), Stroke::new(if hot { 2.2 } else { 1.6 }, ink)));
        }
        if let MixPress::BoardWire { fx: f, from, now, .. } = &self.mixer.press
            && *f == fx
            && let Some(a) = port_of(boxes, from.0, true, from.1)
        {
            painter.extend(egui::Shape::dashed_line(&cable_points(a, *now), Stroke::new(2.0, t.accent), 4.0, 3.0));
        }
        self.draw_leads(painter, fx, layout, lead, near);
        let readout = self.engine.fx_readout(fx);
        for b in boxes {
            self.draw_node(painter, fx, &board, b, b.id == sel, view.zoom, readout.as_deref());
        }
        self.draw_amounts(painter, fx, &board, layout, lead);
        let painter = whole;
        painter.rect_stroke(canvas, 4.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
        // The line under the board: Fit, the ? that says how it is played, and the buttons.
        let small = FontId::proportional(10.0);
        let buttons = [
            (layout.fit, "Fit"),
            (layout.help, "?"),
            (layout.add, "+ Add"),
            (layout.split, "Split"),
            (layout.mix, "Mix"),
            (layout.remove, "Remove"),
        ];
        for (rect, word) in buttons {
            crate::kit::button::text(painter, t, rect, word, State::hovered(rect, pointer), false);
        }
        if (view.zoom - 1.0).abs() > 0.01 {
            let at = pos2(layout.help.right() + 8.0, layout.help.center().y);
            painter.text(at, Align2::LEFT_CENTER, format!("{:.0} %", view.zoom * 100.0), small.clone(), t.faint);
        }
        if pointer.is_some_and(|p| layout.help.contains(p)) {
            draw_help(painter, t, canvas);
        }
        // The selected node's head: its name, what it is, and whether it is on.
        let (name, about) = match sel {
            IN => ("In".to_string(), "what comes into the board, before every node".to_string()),
            OUT => ("Out".to_string(), "everything wired to it, summed".to_string()),
            id => match board.node(id) {
                Some(n) => {
                    let title = node_title(&n.kind);
                    let state = if n.on { "on" } else { "off" };
                    (title, state.to_string())
                }
                None => (String::new(), String::new()),
            },
        };
        let head = layout.head;
        let g =
            painter.text(pos2(head.left() + 2.0, head.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.0), t.text);
        painter.text(pos2(g.right() + 10.0, head.center().y), Align2::LEFT_CENTER, about, small, t.dim);
        painter.line_segment([pos2(head.left(), head.bottom()), pos2(head.right(), head.bottom())], Stroke::new(1.0, t.line));
        // Each row's mark: full when the value is on the board's face.
        for (key, rect) in &layout.marks {
            let shown = board.exposed.iter().any(|e| e.key == *key);
            let hovered = pointer.is_some_and(|p| rect.contains(p));
            let ink = if shown {
                t.accent
            } else if hovered {
                t.dim
            } else {
                t.faint
            };
            if shown {
                painter.circle_filled(rect.center(), 3.5, ink);
            } else {
                painter.circle_stroke(rect.center(), 3.5, Stroke::new(1.2, ink));
            }
        }
    }

    /// The control cables, thin in the control colour, and the MIDI cables, dotted; the one
    /// selected thicker, the one under the pointer brighter; and one being drawn.
    fn draw_leads(&self, painter: &Painter, fx: FxId, layout: &BoardLayout, chosen: Option<Lead>, near: Option<Lead>) {
        let t = &self.theme;
        let pulled = match &self.mixer.press {
            MixPress::BoardLead { fx: f, unplug, .. } if *f == fx => *unplug,
            _ => None,
        };
        for (place, points) in &layout.wires {
            let me = Lead::Control(*place);
            if pulled == Some(me) {
                continue;
            }
            let (width, ink) = match (chosen == Some(me), near == Some(me)) {
                (true, _) => (2.6, t.control),
                (false, true) => (1.8, t.control),
                _ => (1.3, t.control.gamma_multiply(0.75)),
            };
            if chosen == Some(me) {
                painter.add(egui::Shape::line(points.clone(), Stroke::new(6.0, t.control.gamma_multiply(0.25))));
            }
            painter.add(egui::Shape::line(points.clone(), Stroke::new(width, ink)));
        }
        for (m, points) in &layout.midis {
            let me = Lead::Midi(*m);
            if pulled == Some(me) {
                continue;
            }
            let width = if chosen == Some(me) {
                2.6
            } else if near == Some(me) {
                2.0
            } else {
                1.6
            };
            painter.extend(egui::Shape::dashed_line(points, Stroke::new(width, t.midi), 3.0, 3.0));
        }
        if let MixPress::BoardLead { fx: f, from, midi, now, .. } = &self.mixer.press
            && *f == fx
            && let Some(b) = layout.nodes.iter().find(|b| b.id == from.0)
        {
            if *midi {
                if let Some(a) = b.midi_out {
                    painter.extend(egui::Shape::dashed_line(&midi_points(a, *now), Stroke::new(2.0, t.midi), 3.0, 3.0));
                }
            } else if let Some(a) = b.controls.get(from.1 as usize) {
                painter.extend(egui::Shape::dashed_line(&control_points(*a, *now), Stroke::new(1.8, t.control), 4.0, 3.0));
            }
        }
    }

    /// Each control cable's amount in a tag on it, over the nodes: where the cable is seen
    /// nearest its middle, the tag clear of every node where it can be.
    fn draw_amounts(&self, painter: &Painter, fx: FxId, board: &Board, layout: &BoardLayout, chosen: Option<Lead>) {
        let t = &self.theme;
        let (pulled, dragged) = match &self.mixer.press {
            MixPress::BoardLead { fx: f, unplug, .. } if *f == fx => (*unplug, None),
            MixPress::BoardAmount { fx: f, place, to, .. } if *f == fx => (None, Some((*place, *to))),
            _ => (None, None),
        };
        let small = FontId::proportional(9.5 * layout.view.zoom.max(0.8));
        for (place, points) in &layout.wires {
            if pulled == Some(Lead::Control(*place)) {
                continue;
            }
            let amount = match dragged {
                Some((p, to)) if p == *place => to,
                _ => board.wires.get(*place).map_or(0.0, |w| w.amount),
            };
            let galley = painter.layout_no_wrap(amount_text(board, *place, amount), small.clone(), t.control);
            let size = galley.size() + vec2(8.0, 2.0);
            let free = |p: &Pos2| {
                let tag = Rect::from_center_size(*p, size);
                layout.nodes.iter().all(|b| !b.rect.expand(2.0).intersects(tag))
            };
            let half = points.len() / 2;
            let mid = (0..points.len())
                .map(|k| if k % 2 == 0 { half + k / 2 } else { half.saturating_sub(k / 2 + 1) })
                .filter_map(|k| points.get(k))
                .find(|p| free(p))
                .copied()
                .unwrap_or(points[half]);
            let tag = Rect::from_center_size(mid, size);
            let edge = if chosen == Some(Lead::Control(*place)) { t.control } else { t.control.gamma_multiply(0.5) };
            painter.rect_filled(tag, 3.0, t.bg);
            painter.rect_stroke(tag, 3.0, Stroke::new(1.0, edge), StrokeKind::Inside);
            painter.galley(tag.center() - galley.size() * 0.5, galley, t.control);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_node(
        &self,
        painter: &Painter,
        fx: FxId,
        board: &Board,
        b: &NodeBox,
        selected: bool,
        z: f32,
        readout: Option<&Readout>,
    ) {
        let t = &self.theme;
        let node = board.node(b.id);
        let on = node.is_none_or(|n| n.on);
        let kind = node.map(|n| &n.kind);
        let plugin = matches!(kind, Some(FxKind::Plugin { .. }));
        let colour = match kind {
            Some(FxKind::Builtin { name, .. }) => sort_colour(t, name),
            _ => t.faint,
        };
        let round = 5.0 * z;
        painter.rect_filled(b.rect, round, if on { t.panel } else { t.bg });
        let edge = if selected { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, if plugin { t.faint } else { t.line }) };
        // A stripe of its sort's colour along its top: the node's own shape, cut to its top,
        // so it has the node's corners; the edge, selected or not, is drawn over it.
        if node.is_some() {
            let top = Rect::from_min_size(b.rect.min, vec2(b.rect.width(), 4.0 * z));
            let clipped = painter.with_clip_rect(top.intersect(painter.clip_rect()));
            clipped.rect_filled(b.rect, round, if on { colour } else { colour.gamma_multiply(0.35) });
        }
        painter.rect_stroke(b.rect, round, edge, StrokeKind::Inside);
        let ink = if on { t.text } else { t.faint };
        let title = match b.id {
            IN => "In".to_string(),
            OUT => "Out".to_string(),
            _ => kind.map(node_title).unwrap_or_default(),
        };
        let room = b.rect.width() - if b.light.is_some() { 30.0 } else { 12.0 } * z;
        let galley = crate::scroll::fitted(painter, title, FontId::proportional(11.5 * z), ink, room);
        painter.galley(b.rect.min + vec2(7.0, 8.0) * z, galley, ink);
        let small = FontId::proportional(9.5 * z);
        let sub = match (b.id, kind) {
            (IN, _) => readout.map(|r| format!("{:.0} dB", r.get(dsp_board::IN_LEVEL).max(-99.0))),
            (OUT, _) => {
                readout.map(|r| format!("{:.0} dB", r.get(dsp_board::OUT_LEFT).max(r.get(dsp_board::OUT_RIGHT)).max(-99.0)))
            }
            (id, Some(FxKind::Plugin { .. })) => Some(self.plugin_node_line(fx, id)),
            (id, Some(FxKind::Builtin { name, .. })) => self.node_line(fx, id, name, board),
            _ => None,
        };
        if let Some(sub) = sub {
            let sub = sub.replace('-', "−");
            let galley = crate::scroll::fitted(painter, sub, small.clone(), t.dim, b.rect.width() - 12.0 * z);
            painter.galley(pos2(b.rect.left() + 7.0 * z, b.rect.bottom() - 8.0 * z - galley.size().y), galley, t.dim);
        }
        if let Some(light) = b.light {
            crate::kit::button::bypass(painter, t, light.center(), crate::kit::button::Bypass::Window, on);
        }
        // The ports: filled as loud as what goes through them, so the way the sound takes
        // is seen; around the output of what turns the sound down, how far it does.
        let levels = readout.map(dsp_board::ports).unwrap_or_default();
        let level = levels.iter().find(|(id, _)| *id == b.id).map(|(_, l)| *l);
        let ports = b.ins.iter().map(|p| (*p, 0)).chain(b.outs.iter().enumerate().map(|(k, p)| (*p, 1 + k.min(1))));
        let r = PORT_R * z.max(0.7);
        for (p, at) in ports {
            painter.circle_filled(p, r, t.bg);
            if let Some(ink) = level.and_then(|l| port_ink(t, l[at])) {
                painter.circle_filled(p, r - 0.6, ink);
            }
            painter.circle_stroke(p, r, Stroke::new(1.4, if selected { t.accent } else { t.dim }));
        }
        if let (Some(out), Some((open, cut))) = (b.outs.first(), self.node_dynamics(fx, b.id, kind, readout)) {
            draw_reduction(painter, t, *out, r, open, cut);
        }
        // Controls ◆, filled where they go out, hollow where they come in; MIDI ■ likewise.
        let edge = if selected { t.accent } else { t.control };
        let d = r * 0.95;
        let diamond = |p: Pos2, filled: bool| {
            let points = vec![p + vec2(0.0, -d), p + vec2(d, 0.0), p + vec2(0.0, d), p + vec2(-d, 0.0)];
            let fill = if filled { t.control } else { t.bg };
            painter.add(egui::Shape::convex_polygon(points, fill, Stroke::new(1.4, edge)));
        };
        // A node with more than one control names each beside its ◆.
        let names = board.all_ports(b.id).controls;
        for (k, p) in b.controls.iter().enumerate() {
            diamond(*p, true);
            if names.len() > 1 {
                let name = names[k].to_string();
                painter.text(*p - vec2(8.0 * z, 0.0), Align2::RIGHT_CENTER, name, FontId::proportional(9.0 * z), t.dim);
            }
        }
        for (_, p) in &b.cins {
            diamond(*p, false);
        }
        let square = |p: Pos2, filled: bool| {
            let rect = Rect::from_center_size(p, vec2(d, d) * 1.6);
            painter.rect_filled(rect, 1.5, if filled { t.midi } else { t.bg });
            painter.rect_stroke(rect, 1.5, Stroke::new(1.4, if selected { t.accent } else { t.midi }), StrokeKind::Inside);
        };
        if let Some(p) = b.midi_in {
            square(p, false);
        }
        if let Some(p) = b.midi_out {
            square(p, true);
        }
    }

    /// What a node that turns the sound down is doing: whether it lets the sound through
    /// (a gate open, none for a compressor) and by how many dB it turns it down now.
    fn node_dynamics(&self, fx: FxId, id: u32, kind: Option<&FxKind>, board: Option<&Readout>) -> Option<(Option<bool>, f32)> {
        use moody_dsp::fx::{compressor, gate, limiter};
        if id == IN {
            let on = self.find_fx(fx).and_then(|(_, s)| moody_core::board::value(&s, "gate")).is_some_and(|(_, v)| v >= 0.5);
            let r = board.filter(|_| on)?;
            return Some((Some(r.get(dsp_board::GATE_OPEN) >= 0.5), -r.get(dsp_board::GATE_GAIN)));
        }
        let Some(FxKind::Builtin { name, .. }) = kind else { return None };
        let r = self.engine.fx_node_readout(fx, id)?;
        match name.as_str() {
            "gate" => Some((Some(r.get(gate::OPEN) >= 0.5), -r.get(gate::GAIN))),
            "compressor" => Some((None, -r.get(compressor::REDUCTION))),
            "limiter" => Some((None, -r.get(limiter::REDUCTION))),
            _ => None,
        }
    }

    /// The editor of the plug-in on node `node` of the board `fx`, under the board's track.
    fn open_node_editor(&mut self, fx: FxId, node: &moody_model::board::Node) {
        let id = fx.of_node(node.id);
        let owner = self.find_fx(fx).map_or(String::new(), |(chain, _)| self.fx_place_name(chain, fx));
        let title = format!("{} — {owner}", node.kind.name());
        if !self.plugins.is_running(id) && !self.plugins.is_loading(id) {
            self.message = format!("“{}” does not run, so it has no editor to open", node.kind.name());
            return;
        }
        match self.plugins.open_editor(id, &title) {
            Ok(true) => {}
            Ok(false) => self.message = format!("“{}” has no editor window to open", node.kind.name()),
            Err(e) => self.message = e,
        }
    }

    /// What a plug-in's node says under its name: loading, why it does not run, or that it is one.
    fn plugin_node_line(&self, fx: FxId, node: u32) -> String {
        let id = fx.of_node(node);
        if self.plugins.is_loading(id) {
            return "loading…".into();
        }
        let slot = self.find_fx(fx).and_then(|(_, s)| s.board().node(node).map(|n| s.node_slot(n)));
        match slot.and_then(|s| self.plugins.why_missing(&s)) {
            Some(_) => "does not run".into(),
            None => "plug-in".into(),
        }
    }

    /// The line under a node's name: what it measures where that is worth seeing on the
    /// board (the tuner's note, the gate open or shut, the compressor's reduction), else its
    /// mode or model.
    fn node_line(&self, fx: FxId, id: u32, name: &str, board: &Board) -> Option<String> {
        let readout = self.engine.fx_node_readout(fx, id);
        let value = |key: &str| {
            let n = board.node(id)?;
            let FxKind::Builtin { params, .. } = &n.kind else { return None };
            let d = builtin_or_node(name)?.param(key)?;
            Some((d, params.get(key).copied().unwrap_or(d.default)))
        };
        let choice = |key: &str| value(key).map(|(d, v)| fxview::param_text(name, d, v));
        match name {
            "tuner" => {
                let r = readout?;
                let hz = r.get(moody_dsp::fx::tuner::HZ) as f64;
                if hz <= 0.0 {
                    return Some("—".into());
                }
                let (note, cents) = moody_dsp::fx::tuner::note_of(hz, 440.0);
                let (n, octave) = moody_dsp::fx::tuner::name_of(note);
                Some(format!("{n}{octave} {cents:+.0} ct"))
            }
            "gate" => readout.map(|r| if r.get(moody_dsp::fx::gate::OPEN) >= 0.5 { "open".into() } else { "shut".into() }),
            "compressor" => readout.map(|r| format!("GR {:.1}", r.get(0).min(0.0))),
            "split" => choice("mode"),
            "mix" => Some(format!("{} in", board.ports(id).1)),
            "amp" => choice("model"),
            "cab" => choice("response_a"),
            "octaver" | "wah" | "tremolo" => choice("mode"),
            "synth" => choice("wave"),
            // The first value that is not a switch or a choice: a chorus's rate, a drive's drive.
            _ => builtin_or_node(name)?
                .params
                .iter()
                .find(|d| !d.unit.stepped())
                .and_then(|d| value(d.name))
                .map(|(d, v)| format!("{} {}", d.title, fxview::param_text(name, d, v))),
        }
    }
}

/// A port's fill for a peak of `db`, in the colours of a level meter: green, brighter as
/// it is louder, from −60 dB; going over to the meter's hot colour from −6 dB to 0 dB; the
/// clip colour at 0 dB and above. None while it is silent.
fn port_ink(t: &crate::theme::Theme, db: f32) -> Option<Color32> {
    if db >= 0.0 {
        return Some(t.clip);
    }
    if db >= -6.0 {
        let u = (db + 6.0) / 6.0;
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * u).round() as u8;
        let (a, b) = (t.meter, t.meter_hot);
        return Some(Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b())));
    }
    let lit = ((db + 60.0) / 54.0).clamp(0.0, 1.0);
    (lit > 0.0).then(|| t.meter.gamma_multiply(0.25 + 0.75 * lit))
}

/// The ring around an output port: green while a gate lets the sound through, and an arc
/// in the accent, clockwise from the top, as far round as the sound is turned down (all
/// the way at 24 dB).
fn draw_reduction(painter: &Painter, t: &crate::theme::Theme, at: Pos2, port: f32, open: Option<bool>, cut: f32) {
    let ring = port + 3.2;
    const MOST_DB: f32 = 24.0;
    let track = match open {
        Some(true) => t.meter,
        _ => t.line,
    };
    painter.circle_stroke(at, ring, Stroke::new(1.4, track));
    let turn = (cut.max(0.0) / MOST_DB).min(1.0);
    if turn > 0.02 {
        let steps = (48.0 * turn).ceil().max(2.0) as usize;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * turn * i as f32 / steps as f32;
                at + vec2(a.cos(), a.sin()) * ring
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.2, t.accent)));
    }
}

/// How a board is played, shown over its graph while the pointer is on its ?.
fn draw_help(painter: &Painter, t: &crate::theme::Theme, canvas: Rect) {
    const LINES: &[&str] = &[
        "Drag a node to move it; click it to see its rows; ⌫ removes it",
        "Drag from an output ● to an input to wire them, or to the ground for a new node",
        "Pull a cable off an input to plug it in elsewhere, or let it go to remove it",
        "Click a cable to select it; ⌫ removes it",
        "Drag from a ◆ onto a node to move one of its values; drag a ◆ cable up or down for its amount",
        "Drag from a MIDI out ■ to a node that takes MIDI",
        "Click a light to switch a node; double-click the ground or a cable to add one",
        "Scroll or drag the ground to move around; pinch or ⌘-scroll to zoom; Fit shows it all",
    ];
    let font = FontId::proportional(11.0);
    let line_h = 17.0;
    let size = vec2(520.0, LINES.len() as f32 * line_h + 16.0);
    let rect = Rect::from_min_size(pos2(canvas.left() + 8.0, canvas.bottom() - size.y - 8.0), size);
    painter.rect_filled(rect, 5.0, t.panel);
    painter.rect_stroke(rect, 5.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    for (n, line) in LINES.iter().enumerate() {
        let at = pos2(rect.left() + 10.0, rect.top() + 8.0 + line_h * (n as f32 + 0.5));
        painter.text(at, Align2::LEFT_CENTER, *line, font.clone(), t.text);
    }
}

/// A node's name: its built-in's title, or the plug-in's name.
fn node_title(kind: &FxKind) -> String {
    match kind {
        FxKind::Builtin { name, .. } => builtin_or_node(name).map_or(name.clone(), |b| b.title.to_string()),
        FxKind::Plugin { name, .. } => name.clone(),
    }
}

/// The colour of a built-in's sort, as its pedal on the board.
fn sort_colour(t: &crate::theme::Theme, name: &str) -> Color32 {
    // The Modular's own: by what they give.
    if let Some(ports) = moody_model::board::module_ports(name) {
        return if ports.midi_in || ports.midi_out {
            t.midi
        } else if ports.outs == 0 {
            t.control
        } else {
            let [r, g, b] = t.palette(3);
            Color32::from_rgb(r, g, b)
        };
    }
    let sort = moody_dsp::fx::builtin(name).map_or("Route", |b| b.sort());
    let n = match sort {
        "Drive" => 0,
        "Modulation" => 4,
        "Delay" => 6,
        "Reverb" => 5,
        "Amp" => 1,
        "Filter" => 3,
        "Pitch" => 7,
        "Dynamics" => 2,
        "Equaliser" => 8,
        "Meter" => 9,
        _ => return t.dim,
    };
    let [r, g, b] = t.palette(n);
    Color32::from_rgb(r, g, b)
}
