//! Actions on a pedal board's graph (design page `#guitar`): its nodes, where they are,
//! the cables between them, their lights, and the values shown on its face. A node's values
//! are set as the board's (`fx.set_params` with `n3.drive=40`), so they are automated and
//! tied to MIDI as any other value is.
//!
//! A board is a Modular too (`#modular`): control cables carry a node's control onto a value
//! of another by an amount, MIDI cables carry notes, and a track can start from one as its
//! instrument (`modular_patch`).

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, always, edit};
use crate::args::{Args, Param};
use crate::mix::{chain_of, find_fx, fx_kind, set_chain};
use crate::session::Txn;
use moody_dsp::fx::{ParamDesc, builtin, builtin_or_node};
use moody_model::board::{
    BOARD, Board, Cable, Control, Exposed, IN, MOST_EXPOSED, MidiCable, Node, OUT, Tie, ValueKey, Wire, module_ports,
};
use moody_model::{AutoTarget, FxKind, FxSlot};

/// What `track.add_instrument` calls Moody's own Modular.
pub const MODULAR: &str = "modular";
/// What it calls a Modular that plays itself: a sequencer in the song's key, sending its
/// notes on to a second Modular, which hears it.
pub const MODULAR_SEQUENCER: &str = "modular_sequencer";

/// The grid nodes are placed on, points.
pub const GRID: f32 = 8.0;

pub(crate) fn actions() -> Vec<ActionDef> {
    const FX: &str = "A pedal board's id";
    const ADD: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("kind", "A built-in, \"split\", \"mix\", or an installed plug-in (\"clap:<id>\", \"vst3:<class id>\")", None),
        Param::num("x", "Where it goes, points from the board's left", Some(0.0)),
        Param::num("y", "Where it goes, points from the board's top", Some(0.0)),
        Param::text(
            "into",
            "A cable to put it into, as \"from>to\" (\"2.1>5\" is output 1 of node 2 into node 5); empty is none",
            Some(""),
        ),
        Param::text(
            "from",
            "An output to wire into it, as a cable drawn to it (\"3\", \"2.1\", \"in\"); empty is none",
            Some(""),
        ),
        Param::text(
            "unplug",
            "A cable taken out in the same step, as \"from>to\": one pulled off its input; empty is none",
            Some(""),
        ),
    ];
    const NODE: &[Param] = &[Param::text("fx", FX, None), Param::num("node", "A node's number", None)];
    const MOVE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::num("node", "A node's number", None),
        Param::num("x", "Points from the board's left", None),
        Param::num("y", "Points from the board's top", None),
    ];
    const CABLE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("from", "An output: a node's number, and \".1\" for a Split's B; \"in\" is In", None),
        Param::text("to", "An input: a node's number, and \".1\" to \".3\" for a Mix's others; \"out\" is Out", None),
        Param::text(
            "unplug",
            "A cable taken out in the same step, as \"from>to\": one moved to another input; empty is none",
            Some(""),
        ),
    ];
    const UNPLUG: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("from", "The output it comes from; empty unplugs every cable into the input", Some("")),
        Param::text("to", "The input: a node's number, and \".1\" to \".3\" for a Mix's others; \"out\" is Out", None),
    ];
    const LIGHT: &[Param] = &[Param::text("fx", FX, None), Param::num("node", "A node's number", None)];
    const EXPOSE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("key", "The value: one of the board's own (\"in_gain\") or a node's (\"n3.drive\", \"n3.on\")", None),
    ];
    const TIE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("key", "The value: one of the board's own (\"in_gain\") or a node's (\"n3.drive\", \"n3.on\")", None),
        Param::text("control", "What plays it: \"cc 11\" or \"note 60\"", None),
        Param::num("channel", "The MIDI channel, 1 to 16", Some(1.0)),
        Param::text("port", "The port it comes in on; empty is any", Some("")),
    ];
    const RANGE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("key", "A value played by MIDI", None),
        Param::num("low", "Where a controller at 0 puts it, percent of its range", None),
        Param::num("high", "Where a controller at 127 puts it, percent of its range", None),
    ];
    const WIRE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("from", "A control: a node's number, and \".1\" for its second (MIDI to CV's gate)", None),
        Param::num("to", "The node whose value it moves", None),
        Param::text("value", "The value it moves (\"cutoff\", \"pitch\")", None),
        Param::num("amount", "How far, percent of the value's range (of octaves for a pitch), −100 to 100", Some(50.0)),
    ];
    const UNWIRE: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("from", "A control: a node's number, and \".1\" for its second", None),
        Param::num("to", "The node whose value it moves", None),
        Param::text("value", "The value it moves", None),
    ];
    const MIDI: &[Param] = &[
        Param::text("fx", FX, None),
        Param::num("from", "The node the MIDI comes from", None),
        Param::num("to", "The node it goes to", None),
    ];
    const RENAME: &[Param] = &[
        Param::text("fx", FX, None),
        Param::text("key", "An exposed value", None),
        Param::text("name", "Its name on the board's face; empty is its own", None),
    ];
    vec![
        edit("board.add_node", "Add a node to the pedal board", GLOBAL, ADD, always, add_node),
        edit("board.remove_node", "Remove a node from the pedal board", GLOBAL, NODE, always, remove_node),
        edit("board.move_node", "Move a node on the pedal board", GLOBAL, MOVE, always, |t, a| {
            let (x, y) = (snap(a.num("x")), snap(a.num("y")));
            with_board(t, a, |board| {
                let node = node_of(board, a.num("node"))?;
                (node.x, node.y) = (x, y);
                Ok(())
            })
        }),
        edit("board.connect", "Connect two nodes of the pedal board", GLOBAL, CABLE, always, |t, a| {
            with_board(t, a, |board| {
                let (from, out) = port(a.text("from"))?;
                let (to, input) = port(a.text("to"))?;
                if let Some((f, t)) = a.text("unplug").split_once('>') {
                    let ((from, out), (to, input)) = (port(f)?, port(t)?);
                    let before = board.cables.len();
                    board.cables.retain(|c| *c != Cable::new(from, out, to, input));
                    if board.cables.len() == before {
                        return Err(Error::Refused("no such cable on the board".into()));
                    }
                }
                connect(board, Cable::new(from, out, to, input))
            })
        }),
        edit("board.disconnect", "Unplug a cable on the pedal board", GLOBAL, UNPLUG, always, |t, a| {
            with_board(t, a, |board| {
                let (to, input) = port(a.text("to"))?;
                let from = match a.text("from").trim() {
                    "" => None,
                    text => Some(port(text)?),
                };
                let before = board.cables.len();
                board.cables.retain(|c| !(c.to == to && c.input == input && from.is_none_or(|f| (c.from, c.out) == f)));
                match board.cables.len() < before {
                    true => Ok(()),
                    false => Err(Error::Refused("no such cable on the board".into())),
                }
            })
        }),
        edit("board.wire", "Wire a control onto a value on the pedal board", GLOBAL, WIRE, always, |t, a| {
            let amount = amount_of(a)?;
            with_board(t, a, |board| {
                let w = wire_of(board, a)?;
                if let Some(old) = board.wires.iter_mut().find(|o| same_wire(o, &w)) {
                    old.amount = amount;
                    return Ok(());
                }
                if w.from == w.to || board.reaches(w.to, w.from) {
                    return Err(Error::Refused("that cable would go round in a loop".into()));
                }
                board.wires.push(Wire { amount, ..w });
                Ok(())
            })
        }),
        edit("board.unwire", "Unplug a control cable on the pedal board", GLOBAL, UNWIRE, always, |t, a| {
            with_board(t, a, |board| {
                let w = wire_of(board, a)?;
                let before = board.wires.len();
                board.wires.retain(|o| !same_wire(o, &w));
                match board.wires.len() < before {
                    true => Ok(()),
                    false => Err(Error::Refused("no such control cable on the board".into())),
                }
            })
        }),
        edit("board.connect_midi", "Send MIDI from one node of the pedal board to another", GLOBAL, MIDI, always, |t, a| {
            let cable = MidiCable { from: a.num("from") as u32, to: a.num("to") as u32 };
            with_board(t, a, |board| {
                if board.midi.contains(&cable) {
                    return Err(Error::Refused("those two are joined already".into()));
                }
                if cable.from == cable.to || board.reaches(cable.to, cable.from) {
                    return Err(Error::Refused("that cable would go round in a loop".into()));
                }
                if !board.all_ports(cable.from).midi_out || !board.all_ports(cable.to).midi_in {
                    return Err(Error::Refused("MIDI goes from a node that gives it to one that takes it".into()));
                }
                board.midi.push(cable);
                Ok(())
            })
        }),
        edit("board.disconnect_midi", "Unplug a MIDI cable on the pedal board", GLOBAL, MIDI, always, |t, a| {
            let cable = MidiCable { from: a.num("from") as u32, to: a.num("to") as u32 };
            with_board(t, a, |board| {
                let before = board.midi.len();
                board.midi.retain(|m| *m != cable);
                match board.midi.len() < before {
                    true => Ok(()),
                    false => Err(Error::Refused("no such MIDI cable on the board".into())),
                }
            })
        }),
        edit("board.toggle_node", "Switch a node of the pedal board on or off", GLOBAL, LIGHT, always, |t, a| {
            with_board(t, a, |board| {
                let id = node_of(board, a.num("node"))?.id;
                let n = board.node_mut(id).expect("found above");
                n.on = !n.on;
                Ok(())
            })
        }),
        edit("board.toggle_exposed", "Show a value on the pedal board's face, or take it off", GLOBAL, EXPOSE, always, |t, a| {
            let key = a.text("key").trim().to_string();
            with_board(t, a, |board| {
                desc_of(board, &key)?;
                if let Some(at) = board.exposed.iter().position(|e| e.key == key) {
                    board.exposed.remove(at);
                    return Ok(());
                }
                if board.exposed.len() >= MOST_EXPOSED {
                    return Err(Error::Refused(format!("a board shows {MOST_EXPOSED} values at most")));
                }
                board.exposed.push(Exposed { key, name: None });
                Ok(())
            })
        }),
        edit("board.tie_midi", "Play a value of the pedal board by MIDI", GLOBAL, TIE, always, |t, a| {
            let key = a.text("key").trim().to_string();
            let control = Control::parse(a.text("control"))
                .ok_or_else(|| Error::Refused(format!("not a controller or a note: \"{}\"", a.text("control"))))?;
            let channel = a.num("channel").round();
            if !(1.0..=16.0).contains(&channel) {
                return Err(Error::Refused("a MIDI channel is 1 to 16".into()));
            }
            let port = a.text("port").trim().to_string();
            with_board(t, a, |board| {
                desc_of(board, &key)?;
                // One tie for a value, and one value for a message.
                board.ties.retain(|t| t.key != key && !(t.control == control && t.channel == channel as u8 && t.port == port));
                board.ties.push(Tie { key, port, channel: channel as u8, control, low: 0.0, high: 1.0 });
                Ok(())
            })
        }),
        edit("board.untie_midi", "Stop playing a value of the pedal board by MIDI", GLOBAL, EXPOSE, always, |t, a| {
            let key = a.text("key").trim().to_string();
            with_board(t, a, |board| {
                let before = board.ties.len();
                board.ties.retain(|t| t.key != key);
                match board.ties.len() < before {
                    true => Ok(()),
                    false => Err(Error::Refused(format!("{key} is not played by MIDI"))),
                }
            })
        }),
        edit("board.set_midi_range", "Set how far MIDI moves a value of the pedal board", GLOBAL, RANGE, always, |t, a| {
            let key = a.text("key").trim().to_string();
            let (low, high) = ((a.num("low") / 100.0).clamp(0.0, 1.0), (a.num("high") / 100.0).clamp(0.0, 1.0));
            with_board(t, a, |board| {
                let tie = board
                    .ties
                    .iter_mut()
                    .find(|t| t.key == key)
                    .ok_or_else(|| Error::Refused(format!("{key} is not played by MIDI")))?;
                (tie.low, tie.high) = (low, high);
                Ok(())
            })
        }),
        edit("board.rename_exposed", "Name a value on the pedal board's face", GLOBAL, RENAME, always, |t, a| {
            let (key, name) = (a.text("key").trim().to_string(), a.text("name").trim().to_string());
            with_board(t, a, |board| {
                let e = board
                    .exposed
                    .iter_mut()
                    .find(|e| e.key == key)
                    .ok_or_else(|| Error::Refused(format!("{key} is not shown")))?;
                e.name = (!name.is_empty()).then_some(name);
                Ok(())
            })
        }),
    ]
}

/// A control cable's amount from percent, held to −100 to 100.
fn amount_of(a: &Args) -> Result<f64, Error> {
    let amount = a.num("amount");
    if !amount.is_finite() {
        return Err(Error::Refused("an amount is a number".into()));
    }
    Ok(amount.clamp(-100.0, 100.0) / 100.0)
}

/// The control cable `a` names (its amount 0): from a control the node has, onto a value of
/// a built-in or one of the Modular's own.
fn wire_of(board: &Board, a: &Args) -> Result<Wire, Error> {
    let (from, out) = port(a.text("from"))?;
    let to = a.num("to") as u32;
    let value = a.text("value").trim().to_string();
    let controls = board.all_ports(from).controls;
    if board.node(from).is_none() || controls.is_empty() {
        return Err(Error::Refused(format!("node {from} gives no control")));
    }
    if out as usize >= controls.len() {
        let has = if controls.len() == 1 { "one control".to_string() } else { format!("{} controls", controls.len()) };
        return Err(Error::Refused(format!("node {from} has {has}")));
    }
    if value == "on" {
        return Err(Error::Refused("a light is switched, not moved".into()));
    }
    desc_of(board, &Board::value_key(to, &value))?;
    Ok(Wire { from, out, to, value, amount: 0.0 })
}

fn same_wire(a: &Wire, b: &Wire) -> bool {
    (a.from, a.out, a.to, &a.value) == (b.from, b.out, b.to, &b.value)
}

/// The Modular a new instrument track starts from: MIDI in, MIDI to CV, a saw through a low
/// pass into a VCA, each opened by an envelope the gate starts.
pub fn modular_patch() -> Board {
    let node = |id: u32, name: &str, params: &[(&str, f64)], x: f32, y: f32| {
        let params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        Node { id, kind: FxKind::Builtin { name: name.into(), params }, on: true, x, y, file: None }
    };
    let wire = |from: u32, out: u8, to: u32, value: &str, amount: f64| Wire { from, out, to, value: value.into(), amount };
    Board {
        nodes: vec![
            node(2, "midi_in", &[], 24.0, 24.0),
            node(3, "midi_cv", &[], 184.0, 24.0),
            node(4, "osc", &[], 392.0, 24.0),
            node(5, "filter", &[("cutoff", 400.0), ("resonance", 25.0)], 552.0, 24.0),
            node(6, "vca", &[("output", -12.0)], 712.0, 24.0),
            node(7, "env", &[("decay", 400.0), ("sustain", 20.0)], 392.0, 200.0),
            node(8, "env", &[], 552.0, 200.0),
        ],
        cables: vec![Cable::new(4, 0, 5, 0), Cable::new(5, 0, 6, 0), Cable::new(6, 0, OUT, 0)],
        wires: vec![
            wire(3, 0, 4, "pitch", 1.0),
            wire(3, 1, 7, "gate", 1.0),
            wire(3, 1, 8, "gate", 1.0),
            wire(7, 0, 5, "cutoff", 0.4),
            wire(8, 0, 6, "level", 1.0),
        ],
        midi: vec![MidiCable { from: 2, to: 3 }],
        ..Board::default()
    }
}

/// The Modular of `MODULAR_SEQUENCER`: a sequencer's pitch put on the song's key plays a
/// saw through a low pass and a VCA, each opened by an envelope its gate starts; the same
/// pitch and gate, an octave down, leave as notes for another track.
pub fn sequencer_patch() -> Board {
    let node = |id: u32, name: &str, params: &[(&str, f64)], x: f32, y: f32| {
        let params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        Node { id, kind: FxKind::Builtin { name: name.into(), params }, on: true, x, y, file: None }
    };
    let wire = |from: u32, out: u8, to: u32, value: &str, amount: f64| Wire { from, out, to, value: value.into(), amount };
    // A line over two bars of 1/16s that Quantize keeps in key, whatever the key is.
    const LINE: [f64; 16] = [0.0, 7.0, 12.0, 3.0, 10.0, 7.0, 15.0, 12.0, 0.0, 7.0, 14.0, 5.0, 12.0, 10.0, 7.0, 3.0];
    let mut steps: Vec<(String, f64)> = vec![("steps".into(), 15.0), ("gate".into(), 45.0), ("swing".into(), 12.0)];
    steps.extend(LINE.iter().enumerate().map(|(k, p)| (format!("pitch_{}", k + 1), *p)));
    // Two rests make it breathe.
    steps.extend([("on_6".to_string(), 0.0), ("on_14".to_string(), 0.0)]);
    let steps: Vec<(&str, f64)> = steps.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    Board {
        nodes: vec![
            node(2, "sequencer", &steps, 24.0, 24.0),
            node(3, "quantize", &[], 24.0, 200.0),
            node(4, "osc", &[("pitch", -12.0)], 392.0, 24.0),
            node(5, "filter", &[("cutoff", 500.0), ("resonance", 45.0)], 552.0, 24.0),
            node(6, "vca", &[("output", -14.0)], 712.0, 24.0),
            node(7, "env", &[("attack", 2.0), ("decay", 180.0), ("sustain", 0.0)], 552.0, 200.0),
            node(8, "env", &[("attack", 2.0), ("decay", 220.0), ("sustain", 30.0), ("release", 80.0)], 712.0, 200.0),
            node(9, "cv_midi", &[("pitch", -12.0)], 200.0, 200.0),
            node(10, "midi_out", &[], 392.0, 200.0),
        ],
        cables: vec![Cable::new(4, 0, 5, 0), Cable::new(5, 0, 6, 0), Cable::new(6, 0, OUT, 0)],
        wires: vec![
            wire(2, 0, 3, "input", 1.0),
            wire(3, 0, 4, "pitch", 1.0),
            wire(2, 1, 7, "gate", 1.0),
            wire(2, 1, 8, "gate", 1.0),
            wire(7, 0, 5, "cutoff", 0.5),
            wire(8, 0, 6, "level", 1.0),
            wire(3, 0, 9, "pitch", 1.0),
            wire(2, 1, 9, "gate", 1.0),
        ],
        midi: vec![MidiCable { from: 9, to: 10 }],
        ..Board::default()
    }
}

fn snap(v: f64) -> f32 {
    ((v.max(0.0) as f32) / GRID).round() * GRID
}

/// "3" or "3.1", "in" or "out".
fn port(text: &str) -> Result<(u32, u8), Error> {
    let text = text.trim();
    let (node, port) = text.split_once('.').unwrap_or((text, "0"));
    let node = match node {
        "in" => IN,
        "out" => OUT,
        n => n.parse().map_err(|_| Error::Refused(format!("not a node: \"{text}\"")))?,
    };
    Ok((node, port.parse().map_err(|_| Error::Refused(format!("not a port: \"{text}\"")))?))
}

fn node_of(board: &mut Board, n: f64) -> Result<&mut Node, Error> {
    let id = n as u32;
    board.node_mut(id).ok_or_else(|| Error::Refused(format!("the board has no node {id}")))
}

/// A cable that joins what is there, at most once, and makes no loop.
fn connect(board: &mut Board, cable: Cable) -> Result<(), Error> {
    if board.cables.contains(&cable) {
        return Err(Error::Refused("those two are joined already".into()));
    }
    if cable.from == cable.to || board.reaches(cable.to, cable.from) {
        return Err(Error::Refused("that cable would go round in a loop".into()));
    }
    board.cables.push(cable);
    if let Err(e) = checked(board) {
        board.cables.pop();
        return Err(e);
    }
    Ok(())
}

/// A board that does not hold together, said as a refusal.
fn checked(board: &Board) -> Result<(), Error> {
    board.check().map_err(|e| match e {
        moody_model::Error::Invalid(why) => Error::Refused(why),
        e => e.into(),
    })
}

/// Runs `change` on the board `a` names and keeps what it made of it.
fn with_board(t: &mut Txn, a: &Args, change: impl FnOnce(&mut Board) -> Result<(), Error>) -> Result<(), Error> {
    let (chain, at) = find_fx(t, a.text("fx"))?;
    let mut fx = chain_of(t, chain);
    let slot = &mut fx[at];
    if !is_board(slot) {
        return Err(Error::Refused("that fx is not a pedal board".into()));
    }
    let mut board = slot.board().into_owned();
    change(&mut board)?;
    checked(&board)?;
    slot.board = Some(Box::new(board));
    set_chain(t, chain, fx)
}

pub fn is_board(slot: &FxSlot) -> bool {
    matches!(&slot.kind, FxKind::Builtin { name, .. } if name == BOARD)
}

fn add_node(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let text = a.text("kind").trim();
    let kind = match text {
        "split" | "mix" => FxKind::builtin(text),
        _ if module_ports(text).is_some() => FxKind::builtin(text),
        BOARD => return Err(Error::Refused("a board does not go inside a board".into())),
        _ => fx_kind(t, text)?,
    };
    let into = a.text("into").trim().to_string();
    let from = match a.text("from").trim() {
        "" => None,
        text => Some(port(text)?),
    };
    let unplug = a.text("unplug").trim().to_string();
    let (x, y) = (snap(a.num("x")), snap(a.num("y")));
    with_board(t, a, |board| {
        let id = board.next_id();
        board.nodes.push(Node { id, kind, on: true, x, y, file: None });
        if !unplug.is_empty() {
            let (f, t) = unplug.split_once('>').ok_or_else(|| Error::Refused(format!("not a cable: \"{unplug}\"")))?;
            let ((f, o), (t, i)) = (port(f)?, port(t)?);
            let before = board.cables.len();
            board.cables.retain(|c| (c.from, c.out, c.to, c.input) != (f, o, t, i));
            if board.cables.len() == before {
                return Err(Error::Refused(format!("no cable {unplug} on the board")));
            }
        }
        if let Some((f, o)) = from {
            connect(board, Cable::new(f, o, id, 0))?;
        }
        if !into.is_empty() {
            let (from, to) = into.split_once('>').ok_or_else(|| Error::Refused(format!("not a cable: \"{into}\"")))?;
            let ((from, out), (to, input)) = (port(from)?, port(to)?);
            let at = board
                .cables
                .iter()
                .position(|c| (c.from, c.out, c.to, c.input) == (from, out, to, input))
                .ok_or_else(|| Error::Refused(format!("no cable {into} on the board")))?;
            board.cables.remove(at);
            board.cables.push(Cable::new(from, out, id, 0));
            board.cables.push(Cable::new(id, 0, to, input));
        }
        Ok(())
    })
}

/// Takes a node away; what fed it then feeds what it fed, so the way stays whole, and its
/// lanes and the values it showed on the face go with it.
fn remove_node(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let fx_id = find_fx(t, a.text("fx")).map(|(chain, at)| chain_of(t, chain)[at].id)?;
    let id = a.num("node") as u32;
    with_board(t, a, |board| {
        node_of(board, id as f64)?;
        let ins: Vec<(u32, u8)> = board.cables.iter().filter(|c| c.to == id).map(|c| (c.from, c.out)).collect();
        let outs: Vec<(u32, u8)> = board.cables.iter().filter(|c| c.from == id).map(|c| (c.to, c.input)).collect();
        board.nodes.retain(|n| n.id != id);
        board.cables.retain(|c| c.from != id && c.to != id);
        board.wires.retain(|w| w.from != id && w.to != id);
        board.midi.retain(|m| m.from != id && m.to != id);
        // A Split's two ways or a Mix's many make no single way to keep.
        if ins.len() == 1 && !outs.is_empty() {
            for (to, input) in outs {
                let cable = Cable::new(ins[0].0, ins[0].1, to, input);
                if !board.cables.contains(&cable) {
                    board.cables.push(cable);
                }
            }
        }
        let prefix = format!("n{id}.");
        board.exposed.retain(|e| !e.key.starts_with(&prefix));
        board.ties.retain(|t| !t.key.starts_with(&prefix));
        Ok(())
    })?;
    let prefix = format!("n{id}.");
    crate::automation::drop_targets(
        t,
        |target| matches!(target, AutoTarget::Param { fx, param } if *fx == fx_id && param.starts_with(&prefix)),
    )
}

/// What a board's value `key` is: its desc, and the title it is known by ("Overdrive ›
/// Drive", "In › Gain").
pub fn desc_of(board: &Board, key: &str) -> Result<(&'static ParamDesc, String), Error> {
    match Board::parse_key(key) {
        ValueKey::Own(name) => {
            let desc =
                builtin(BOARD).and_then(|b| b.param(name)).ok_or_else(|| Error::Refused(format!("a board has no \"{name}\"")))?;
            Ok((desc, format!("{} › {}", desc.group, desc.title)))
        }
        ValueKey::Node(id, value) => {
            let node = board.node(id).ok_or_else(|| Error::Refused(format!("the board has no node {id}")))?;
            let FxKind::Builtin { name, .. } = &node.kind else {
                return Err(Error::Refused("a plug-in's values are set in the plug-in".into()));
            };
            let known = builtin_or_node(name).ok_or_else(|| Error::Refused(format!("this Moody has no built-in \"{name}\"")))?;
            if value == "on" {
                return Ok((&ON, format!("{} › On", known.title)));
            }
            let desc = known.param(value).ok_or_else(|| {
                let names: Vec<&str> = known.params.iter().map(|p| p.name).collect();
                Error::Refused(format!("{} has the values {}, not \"{value}\"", known.title, names.join(", ")))
            })?;
            let title = match desc.group {
                "" => desc.title.to_string(),
                group => format!("{group} {}", desc.title),
            };
            Ok((desc, format!("{} › {title}", known.title)))
        }
    }
}

/// A node's light, as a value.
static ON: ParamDesc = ParamDesc::new(moody_dsp::fx::board::ON, "on", "On", 0.0, 1.0, 1.0, moody_dsp::fx::Unit::Toggle);

/// Sets a board's value `key`, held to its range: one of its own in the slot's values, a
/// node's in the node, a light as the node's `on`.
pub(crate) fn set_value(slot: &mut FxSlot, key: &str, value: f64) -> Result<(), Error> {
    let mut board = slot.board().into_owned();
    let (desc, _) = desc_of(&board, key)?;
    let mut value = value.clamp(desc.min, desc.max);
    if desc.unit.stepped() {
        value = value.round();
    }
    match Board::parse_key(key) {
        ValueKey::Own(name) => {
            if let FxKind::Builtin { params, .. } = &mut slot.kind {
                params.insert(name.to_string(), value);
            }
            return Ok(());
        }
        ValueKey::Node(id, "on") => board.node_mut(id).expect("found by desc_of").on = value >= 0.5,
        ValueKey::Node(id, name) => {
            if let FxKind::Builtin { params, .. } = &mut board.node_mut(id).expect("found by desc_of").kind {
                params.insert(name.to_string(), value);
            }
        }
    }
    slot.board = Some(Box::new(board));
    Ok(())
}

/// A board's value `key` as it is set (or its default), with its desc: what a control of it
/// shows when it is not automated.
pub fn value(slot: &FxSlot, key: &str) -> Option<(&'static ParamDesc, f64)> {
    let board = slot.board();
    let (desc, _) = desc_of(&board, key).ok()?;
    let value = match Board::parse_key(key) {
        ValueKey::Own(name) => match &slot.kind {
            FxKind::Builtin { params, .. } => params.get(name).copied(),
            FxKind::Plugin { .. } => None,
        },
        ValueKey::Node(id, "on") => board.node(id).map(|n| if n.on { 1.0 } else { 0.0 }),
        ValueKey::Node(id, name) => match &board.node(id)?.kind {
            FxKind::Builtin { params, .. } => params.get(name).copied(),
            FxKind::Plugin { .. } => None,
        },
    };
    Some((desc, value.unwrap_or(desc.default)))
}

/// Every value of a board that can be automated: its own, then each node's light and values,
/// with the titles they are known by.
pub fn keys(slot: &FxSlot) -> Vec<(String, String)> {
    let board = slot.board();
    let own = builtin(BOARD).map(|b| b.params).unwrap_or_default().iter().map(|d| d.name.to_string());
    let nodes = board.nodes.iter().flat_map(|n| {
        let values = match &n.kind {
            FxKind::Builtin { name, .. } => builtin_or_node(name).map(|b| b.params).unwrap_or_default(),
            FxKind::Plugin { .. } => &[],
        };
        std::iter::once(Board::value_key(n.id, "on")).chain(values.iter().map(|d| Board::value_key(n.id, d.name)))
    });
    own.chain(nodes).filter_map(|key| desc_of(&board, &key).ok().map(|(_, title)| (key, title))).collect()
}
