//! A pedal board's graph (design page `#guitar`): the fx it holds, each a node with a
//! place, and the cables between them. The board is a built-in ("board") whose own values
//! (In's and Out's rows) are its parameters; the graph is the slot's `board`. A node's values
//! are the board's too, named `n<node>.<value>` (`n3.drive`, `n3.on`), so that they are set,
//! automated and tied to MIDI as any other value of the slot is.
//!
//! A board is a Modular too (design page `#modular`): beside the sound cables it has control
//! cables (`Wire`), which carry a node's control onto a value of another by an amount, and
//! MIDI cables, and nodes of the Modular's own (`MODULES`).

use crate::{Error, FxKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The node every board starts from, its input, and the one it ends in. Neither is in
/// `nodes`: they are always there, and have no kind.
pub const IN: u32 = 0;
pub const OUT: u32 = 1;

/// The built-in's name.
pub const BOARD: &str = "board";

/// The most inputs a Mix takes, and the most values a board shows on its face.
pub const MIX_INPUTS: u8 = 4;
pub const MOST_EXPOSED: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Board {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cables: Vec<Cable>,
    /// The values shown on the board's face, in the order they were exposed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exposed: Vec<Exposed>,
    /// The values a MIDI controller or note plays, one tie each: kept with the board, so a
    /// rig and its foot controller travel together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ties: Vec<Tie>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wires: Vec<Wire>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi: Vec<MidiCable>,
}

impl Default for Board {
    /// In straight to Out.
    fn default() -> Self {
        Board {
            nodes: Vec::new(),
            cables: vec![Cable::new(IN, 0, OUT, 0)],
            exposed: Vec::new(),
            ties: Vec::new(),
            wires: Vec::new(),
            midi: Vec::new(),
        }
    }
}

/// A control cable: control `out` of node `from` moves value `value` of node `to` by
/// `amount` (−1 to 1: of the value's range, or octaves of a pitch). Many onto one value sum.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub from: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub out: u8,
    pub to: u32,
    pub value: String,
    pub amount: f64,
}

/// A MIDI cable: what node `from` gives goes to node `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiCable {
    pub from: u32,
    pub to: u32,
}

/// What a node can be cabled by: its sound inputs and outputs, its controls out by name,
/// and whether it takes and gives MIDI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ports {
    pub ins: u8,
    pub outs: u8,
    pub controls: &'static [&'static str],
    pub midi_in: bool,
    pub midi_out: bool,
}

impl Ports {
    const fn sound(ins: u8, outs: u8) -> Self {
        Ports { ins, outs, controls: &[], midi_in: false, midi_out: false }
    }
}

/// The Modular's own nodes, by built-in name, and their ports.
pub const MODULES: &[(&str, Ports)] = &[
    ("osc", Ports::sound(0, 1)),
    ("noise", Ports::sound(0, 1)),
    ("filter", Ports::sound(1, 1)),
    ("vca", Ports::sound(1, 1)),
    ("env", Ports { controls: &["out"], ..Ports::sound(0, 0) }),
    ("lfo", Ports { controls: &["out"], ..Ports::sound(0, 0) }),
    ("random", Ports { controls: &["out"], ..Ports::sound(0, 0) }),
    ("slew", Ports { controls: &["out"], ..Ports::sound(0, 0) }),
    ("follower", Ports { controls: &["level"], ..Ports::sound(1, 1) }),
    ("voices", Ports::sound(1, 1)),
    ("midi_in", Ports { midi_out: true, ..Ports::sound(0, 0) }),
    ("midi_cv", Ports { controls: &["pitch", "gate", "velocity", "wheel", "pressure"], midi_in: true, ..Ports::sound(0, 0) }),
    ("sequencer", Ports { controls: &["pitch", "gate"], ..Ports::sound(0, 0) }),
    ("quantize", Ports { controls: &["out"], ..Ports::sound(0, 0) }),
    ("cv_midi", Ports { midi_out: true, ..Ports::sound(0, 0) }),
    ("midi_out", Ports { midi_in: true, ..Ports::sound(0, 0) }),
];

/// The ports of a Modular's own node called `name`.
pub fn module_ports(name: &str) -> Option<Ports> {
    MODULES.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// One fx on the board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// From 2 up, never used twice on one board.
    pub id: u32,
    /// A built-in (a Split and a Mix are built-ins of the board's only) or a plug-in, with
    /// its values.
    pub kind: FxKind,
    /// Switched off, it passes what comes in.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub on: bool,
    /// Where it is drawn, points from the board's top left.
    pub x: f32,
    pub y: f32,
    /// A file it plays from, as a slot's (a cab's response, an amp's capture).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

fn yes() -> bool {
    true
}

fn is_yes(on: &bool) -> bool {
    *on
}

/// A cable from an output of one node to an input of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cable {
    pub from: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub out: u8,
    pub to: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub input: u8,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

impl Cable {
    pub fn new(from: u32, out: u8, to: u32, input: u8) -> Self {
        Cable { from, out, to, input }
    }
}

/// A value on the board's face: a key as `Board::value_key` writes it, and a name of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exposed {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A value of the board played by MIDI: a controller moves it from `low` to `high` (parts
/// of its range, 0 to 1); a note, or a controller on a switch, turns it over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tie {
    pub key: String,
    /// The port it comes in on; empty is any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub port: String,
    /// 1 to 16.
    pub channel: u8,
    pub control: Control,
    #[serde(default, skip_serializing_if = "is_none_low")]
    pub low: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub high: f64,
}

/// What MIDI message a tie listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Cc(u8),
    Note(u8),
}

impl Control {
    /// "CC 11", "Note 60".
    pub fn text(self) -> String {
        match self {
            Control::Cc(n) => format!("CC {n}"),
            Control::Note(n) => format!("Note {n}"),
        }
    }

    /// From "cc 11" or "note 60", as the board's actions take it.
    pub fn parse(text: &str) -> Option<Control> {
        let (kind, n) = text.trim().split_once(' ')?;
        let n: u8 = n.trim().parse().ok().filter(|n| *n < 128)?;
        match kind.to_ascii_lowercase().as_str() {
            "cc" => Some(Control::Cc(n)),
            "note" => Some(Control::Note(n)),
            _ => None,
        }
    }
}

fn is_none_low(x: &f64) -> bool {
    *x == 0.0
}

fn one() -> f64 {
    1.0
}

fn is_one(x: &f64) -> bool {
    *x == 1.0
}

/// What a node's key says it is: a board's own value, or a node's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKey<'a> {
    Own(&'a str),
    Node(u32, &'a str),
}

impl Board {
    /// The key of a node's value: `n3.drive`, and `n3.on` for its light.
    pub fn value_key(node: u32, value: &str) -> String {
        format!("n{node}.{value}")
    }

    /// What `key` names.
    pub fn parse_key(key: &str) -> ValueKey<'_> {
        key.strip_prefix('n')
            .and_then(|rest| rest.split_once('.'))
            .and_then(|(n, v)| Some(ValueKey::Node(n.parse().ok()?, v)))
            .unwrap_or(ValueKey::Own(key))
    }

    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// An id no node has.
    pub fn next_id(&self) -> u32 {
        self.nodes.iter().map(|n| n.id + 1).max().unwrap_or(2).max(2)
    }

    /// How many outputs and inputs a node of `kind` has: a Split two outputs, a Mix as many
    /// inputs as are wired and one more, up to four; In no inputs, Out no outputs.
    pub fn ports(&self, id: u32) -> (u8, u8) {
        let p = self.all_ports(id);
        (p.outs, p.ins)
    }

    /// Every port of a node: its sound ones as `ports`, its controls and MIDI.
    pub fn all_ports(&self, id: u32) -> Ports {
        match id {
            IN => Ports::sound(0, 1),
            OUT => Ports::sound(1, 0),
            _ => match self.node(id) {
                Some(n) if matches!(n.kind, FxKind::Builtin { .. }) => match n.kind.name() {
                    "split" => Ports::sound(1, 2),
                    "mix" => {
                        let wired = self.cables.iter().filter(|c| c.to == id).map(|c| c.input + 1).max().unwrap_or(0);
                        Ports::sound((wired + 1).clamp(2, MIX_INPUTS), 1)
                    }
                    name => module_ports(name).unwrap_or(Ports::sound(1, 1)),
                },
                _ => Ports::sound(1, 1),
            },
        }
    }

    /// Every cable of any kind as (from, to): what runs after what.
    fn edges(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let sound = self.cables.iter().map(|c| (c.from, c.to));
        let wires = self.wires.iter().map(|w| (w.from, w.to));
        sound.chain(wires).chain(self.midi.iter().map(|m| (m.from, m.to)))
    }

    /// Whether the board sends MIDI out of it, for another track to play.
    pub fn sends_midi(&self) -> bool {
        self.nodes.iter().any(|n| n.kind.name() == "midi_out" && matches!(n.kind, FxKind::Builtin { .. }))
    }

    /// Whether the board plays notes: it has a MIDI in.
    pub fn takes_notes(&self) -> bool {
        self.nodes.iter().any(|n| n.kind.name() == "midi_in" && matches!(n.kind, FxKind::Builtin { .. }))
    }

    /// Whether `to` is reached from `from` along the cables: a cable from `to` back to
    /// `from` would then loop.
    pub fn reaches(&self, from: u32, to: u32) -> bool {
        let mut seen = vec![from];
        let mut at = 0;
        while at < seen.len() {
            let node = seen[at];
            if node == to {
                return true;
            }
            for (_, to) in self.edges().filter(|(f, _)| *f == node) {
                if !seen.contains(&to) {
                    seen.push(to);
                }
            }
            at += 1;
        }
        false
    }

    /// The nodes in an order that runs each after all that feed it; `None` when the cables
    /// loop.
    pub fn order(&self) -> Option<Vec<u32>> {
        let ids: Vec<u32> = [IN].into_iter().chain(self.nodes.iter().map(|n| n.id)).chain([OUT]).collect();
        let mut feeding: BTreeMap<u32, usize> = ids.iter().map(|id| (*id, 0)).collect();
        for (_, to) in self.edges() {
            if let Some(n) = feeding.get_mut(&to) {
                *n += 1;
            }
        }
        let mut ready: Vec<u32> = ids.iter().copied().filter(|id| feeding[id] == 0).collect();
        let mut out = Vec::new();
        while let Some(id) = ready.pop() {
            out.push(id);
            for (_, to) in self.edges().filter(|(f, _)| *f == id) {
                if let Some(n) = feeding.get_mut(&to) {
                    *n -= 1;
                    if *n == 0 {
                        ready.push(to);
                    }
                }
            }
        }
        if out.len() != ids.len() {
            return None;
        }
        // In plays first and Out last, as the board runs them, even beside a node that
        // nothing feeds: In takes nothing in and Out gives nothing out, so both are free to.
        out.retain(|id| *id != IN && *id != OUT);
        out.insert(0, IN);
        out.push(OUT);
        Some(out)
    }

    /// A board's cables join nodes it has, at ports they have, once each, without a loop;
    /// its nodes' ids are their own; its values are numbers.
    pub fn check(&self) -> Result<(), Error> {
        for (n, node) in self.nodes.iter().enumerate() {
            if node.id < 2 || self.nodes[..n].iter().any(|o| o.id == node.id) {
                return Err(Error::Invalid(format!("node {} is on the board twice or has In's or Out's id", node.id)));
            }
            if let FxKind::Builtin { params, .. } = &node.kind
                && let Some((p, _)) = params.iter().find(|(_, v)| !v.is_finite())
            {
                return Err(Error::Invalid(format!("the value {p} of node {} is not a number", node.id)));
            }
        }
        for (n, c) in self.cables.iter().enumerate() {
            let has = |id: u32| id == IN || id == OUT || self.node(id).is_some();
            if !has(c.from) || !has(c.to) {
                return Err(Error::Invalid("a cable joins a node the board does not have".into()));
            }
            let inputs =
                if self.node(c.to).is_some_and(|n| n.kind.name() == "mix") { MIX_INPUTS } else { self.all_ports(c.to).ins };
            if c.out >= self.ports(c.from).0 || c.input >= inputs || c.to == IN {
                return Err(Error::Invalid("a cable joins a port the node does not have".into()));
            }
            if self.cables[..n].contains(c) {
                return Err(Error::Invalid("a cable is on the board twice".into()));
            }
        }
        for (n, w) in self.wires.iter().enumerate() {
            if self.node(w.to).is_none() || (w.out as usize) >= self.all_ports(w.from).controls.len() {
                return Err(Error::Invalid("a control cable joins a port the board does not have".into()));
            }
            if !w.amount.is_finite() || w.value.is_empty() {
                return Err(Error::Invalid("a control cable has no value or no amount".into()));
            }
            if self.wires[..n].iter().any(|o| (o.from, o.out, o.to, &o.value) == (w.from, w.out, w.to, &w.value)) {
                return Err(Error::Invalid("a control cable is on the board twice".into()));
            }
        }
        for (n, m) in self.midi.iter().enumerate() {
            if !self.all_ports(m.from).midi_out || !self.all_ports(m.to).midi_in {
                return Err(Error::Invalid("a MIDI cable joins a port the board does not have".into()));
            }
            if self.midi[..n].contains(m) {
                return Err(Error::Invalid("a MIDI cable is on the board twice".into()));
            }
        }
        if self.order().is_none() {
            return Err(Error::Invalid("the board's cables loop".into()));
        }
        Ok(())
    }

    /// What tells two boards' graphs apart, whatever their values: the same shape is served
    /// by the same running instance.
    pub fn shape(&self) -> String {
        let mut s = String::new();
        for n in &self.nodes {
            s.push_str(&format!("{}:{}:{};", n.id, n.kind.key(), n.file.as_deref().unwrap_or("")));
        }
        s.push('|');
        for c in &self.cables {
            s.push_str(&format!("{}.{}>{}.{};", c.from, c.out, c.to, c.input));
        }
        // A control cable's amount is a value: it changes without a new instance.
        s.push('|');
        for w in &self.wires {
            s.push_str(&format!("{}.{}~{}.{};", w.from, w.out, w.to, w.value));
        }
        for m in &self.midi {
            s.push_str(&format!("{}:{};", m.from, m.to));
        }
        s
    }
}
