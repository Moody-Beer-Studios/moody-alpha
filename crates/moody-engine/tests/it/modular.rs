//! The Modular as the engine runs it (design page `#modular`): a board with MIDI in, MIDI
//! to CV, its own nodes, control cables and MIDI cables, played as an instrument.

use moody_dsp::fx::Fx;
use moody_dsp::midi::MidiEvent;
use moody_engine::{board_param_id, make_builtin_slot};
use moody_model::board::{Board, Cable, IN, MidiCable, Node, OUT, Wire};
use moody_model::{FxKind, FxSlot};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 256;

fn node(id: u32, name: &str, params: &[(&str, f64)]) -> Node {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    Node { id, kind: FxKind::Builtin { name: name.into(), params }, on: true, x: 0.0, y: 0.0, file: None }
}

fn wire(from: u32, out: u8, to: u32, value: &str, amount: f64) -> Wire {
    Wire { from, out, to, value: value.into(), amount }
}

/// Made and set as the rack would: the values the plan sends, by the numbers it gives them.
fn make(graph: &Board) -> Box<dyn Fx> {
    graph.check().unwrap();
    let slot = FxSlot { board: Some(Box::new(graph.clone())), ..FxSlot::new(FxKind::builtin("board")) };
    let mut fx = make_builtin_slot(&slot).unwrap();
    fx.prepare(RATE, BLOCK);
    for n in &graph.nodes {
        if let FxKind::Builtin { params, .. } = &n.kind {
            for (k, v) in params {
                fx.set_param(board_param_id(graph, &Board::value_key(n.id, k)).unwrap(), *v);
            }
        }
    }
    for (place, w) in graph.wires.iter().enumerate() {
        fx.set_param(moody_dsp::fx::board::node_param(moody_dsp::fx::board::WIRES, place as u32), w.amount);
    }
    fx.reset();
    fx
}

/// `secs` of what it plays, the events placed in the blocks they fall in; no allocation
/// on the way, as on the audio thread.
fn play(fx: &mut dyn Fx, events: &[MidiEvent], secs: f64) -> Vec<f32> {
    let frames = (secs * RATE) as usize;
    let mut out = Vec::with_capacity(frames);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut block_events = Vec::with_capacity(64);
    let mut at = 0;
    while at < frames {
        let n = BLOCK.min(frames - at);
        block_events.clear();
        block_events.extend(
            events
                .iter()
                .filter(|e| (e.frame as usize) >= at && (e.frame as usize) < at + n)
                .map(|e| MidiEvent { frame: e.frame - at as u32, bytes: e.bytes }),
        );
        l[..n].fill(0.0);
        r[..n].fill(0.0);
        assert_no_alloc::assert_no_alloc(|| {
            fx.notes(&block_events, 0);
            fx.process(&mut l[..n], &mut r[..n]);
        });
        out.extend(l[..n].iter().zip(&r[..n]).map(|(a, b)| 0.5 * (a + b)));
        at += n;
    }
    out
}

fn frame(secs: f64) -> u32 {
    (secs * RATE) as u32
}

fn level_at(x: &[f32], freq: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = TAU * freq * i as f64 / RATE;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
    }
    20.0 * (2.0 * (re * re + im * im).sqrt() / x.len() as f64).max(1e-12).log10()
}

fn rms_db(x: &[f32]) -> f64 {
    let sum: f64 = x.iter().map(|v| (*v as f64).powi(2)).sum();
    10.0 * (sum / x.len().max(1) as f64).max(1e-24).log10()
}

fn hz(note: u8) -> f64 {
    440.0 * ((note as f64 - 69.0) / 12.0).exp2()
}

/// MIDI in → MIDI to CV → Osc → VCA → (Voices →) Out, the VCA's level from an envelope
/// that MIDI to CV's gate opens, the osc's pitch from its pitch.
fn synth(voices: f64, wave: f64) -> Board {
    let mut nodes = vec![
        node(2, "midi_in", &[]),
        node(3, "midi_cv", &[("voices", voices)]),
        node(4, "osc", &[("wave", wave)]),
        node(5, "env", &[("attack", 2.0), ("release", 50.0), ("sustain", 100.0)]),
        node(6, "vca", &[]),
    ];
    let mut cables = vec![Cable::new(4, 0, 6, 0)];
    if voices > 0.0 {
        nodes.push(node(7, "voices", &[]));
        cables.extend([Cable::new(6, 0, 7, 0), Cable::new(7, 0, OUT, 0)]);
    } else {
        cables.push(Cable::new(6, 0, OUT, 0));
    }
    Board {
        nodes,
        cables,
        wires: vec![wire(3, 0, 4, "pitch", 1.0), wire(3, 1, 5, "gate", 1.0), wire(5, 0, 6, "level", 1.0)],
        midi: vec![MidiCable { from: 2, to: 3 }],
        ..Board::default()
    }
}

#[test]
fn a_note_played_into_the_modular_sounds_at_its_pitch_and_stops_when_let_go() {
    let graph = synth(0.0, 3.0);
    assert!(graph.takes_notes());
    let mut fx = make(&graph);
    assert!(fx.takes_notes(), "a board with MIDI in is an instrument");
    let events = [MidiEvent::note_on(frame(0.1), 0, 69, 100), MidiEvent::note_off(frame(0.6), 0, 69, 0)];
    let out = play(fx.as_mut(), &events, 1.0);
    let at = |a: f64, b: f64| &out[(a * RATE) as usize..(b * RATE) as usize];
    assert!(rms_db(at(0.0, 0.09)) < -100.0, "silent before the note: {}", rms_db(at(0.0, 0.09)));
    let held = at(0.2, 0.5);
    let (a4, c4) = (level_at(held, 440.0), level_at(held, hz(60)));
    assert!(a4 > -12.0 && a4 > c4 + 30.0, "A4 {a4:.1} dB, C4 {c4:.1} dB");
    assert!(rms_db(at(0.9, 1.0)) < -80.0, "let go, it falls silent: {}", rms_db(at(0.9, 1.0)));
}

#[test]
fn three_voices_play_a_chord_and_mono_plays_only_the_last_note() {
    let chord = [MidiEvent::note_on(0, 0, 60, 100), MidiEvent::note_on(0, 0, 64, 100), MidiEvent::note_on(0, 0, 67, 100)];
    let mut poly = make(&synth(2.0, 3.0));
    let out = play(poly.as_mut(), &chord, 0.5);
    let held = &out[(0.2 * RATE) as usize..];
    for note in [60, 64, 67] {
        assert!(level_at(held, hz(note)) > -18.0, "note {note}: {:.1} dB", level_at(held, hz(note)));
    }
    let mut mono = make(&synth(0.0, 3.0));
    let out = play(mono.as_mut(), &chord, 0.5);
    let held = &out[(0.2 * RATE) as usize..];
    assert!(level_at(held, hz(67)) > -12.0);
    let (c, e) = (level_at(held, hz(60)), level_at(held, hz(64)));
    assert!(c < -35.0 && e < -35.0, "only the last note: C4 {c:.1} dB, E4 {e:.1} dB");
}

#[test]
fn a_mono_line_hands_back_to_the_note_still_held() {
    let mut fx = make(&synth(0.0, 3.0));
    let events = [
        MidiEvent::note_on(0, 0, 60, 100),
        MidiEvent::note_on(frame(0.3), 0, 67, 100),
        MidiEvent::note_off(frame(0.6), 0, 67, 0),
    ];
    let out = play(fx.as_mut(), &events, 1.0);
    let late = &out[(0.7 * RATE) as usize..];
    let (c, g) = (level_at(late, hz(60)), level_at(late, hz(67)));
    assert!(c > -12.0 && g < -35.0, "back to C4: C4 {c:.1} dB, G4 {g:.1} dB");
}

#[test]
fn an_lfo_on_a_cable_moves_a_built_in_fx_and_its_amount_changes_without_making_the_board_again() {
    // In → utility → Out; a square LFO at 1 Hz moves utility's gain.
    let graph = Board {
        nodes: vec![node(2, "lfo", &[("shape", 3.0), ("rate", 1.0)]), node(3, "utility", &[("gain", -30.0)])],
        cables: vec![Cable::new(IN, 0, 3, 0), Cable::new(3, 0, OUT, 0)],
        wires: vec![wire(2, 0, 3, "gain", 0.25)],
        ..Board::default()
    };
    let mut fx = make(&graph);
    let tone: Vec<f32> = (0..(2.0 * RATE) as usize).map(|i| (0.5 * (TAU * 220.0 * i as f64 / RATE).sin()) as f32).collect();
    let run = |fx: &mut dyn Fx| {
        let (mut l, mut r) = (tone.clone(), tone.clone());
        for (a, b) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
            fx.process(a, b);
        }
        let first = rms_db(&l[(0.1 * RATE) as usize..(0.4 * RATE) as usize]);
        let second = rms_db(&l[(0.6 * RATE) as usize..(0.9 * RATE) as usize]);
        (first, second)
    };
    let (up, down) = run(fx.as_mut());
    assert!((up - down).abs() > 30.0, "the gain moves by a quarter of its 84 dB each way: {up:.1} against {down:.1}");
    fx.set_param(moody_dsp::fx::board::node_param(moody_dsp::fx::board::WIRES, 0), 0.0);
    let (a, b) = run(fx.as_mut());
    assert!((a - b).abs() < 0.5, "with no amount it stays: {a:.1} against {b:.1}");
}

#[test]
fn a_board_refuses_cables_between_ports_its_nodes_do_not_have() {
    let mut graph = synth(0.0, 0.0);
    graph.check().unwrap();
    let ok = graph.clone();
    graph.wires.push(wire(4, 0, 6, "pan", 0.5));
    assert!(graph.check().is_err(), "an osc gives no control");
    graph = ok.clone();
    graph.midi.push(MidiCable { from: 2, to: 4 });
    assert!(graph.check().is_err(), "an osc takes no MIDI");
    graph = ok.clone();
    graph.cables.push(Cable::new(IN, 0, 4, 0));
    assert!(graph.check().is_err(), "an osc takes no sound");
    graph = ok.clone();
    graph.wires.push(wire(5, 0, 3, "glide", 0.5));
    assert!(graph.check().is_err(), "an envelope back into MIDI to CV that opens it loops");
    let order = ok.order().unwrap();
    let place = |id: u32| order.iter().position(|n| *n == id).unwrap();
    assert!(place(2) < place(3) && place(3) < place(4) && place(5) < place(6), "{order:?}");
}

#[test]
fn a_control_cable_s_amount_is_not_part_of_the_shape_but_where_it_goes_is() {
    let a = synth(0.0, 0.0);
    let mut b = a.clone();
    b.wires[0].amount = 0.5;
    assert_eq!(a.shape(), b.shape());
    b.wires[0].value = "fm".into();
    assert_ne!(a.shape(), b.shape());
}

#[test]
fn quantize_s_scales_are_the_song_s_and_a_pitch_goes_to_the_nearest_note_the_lower_of_two() {
    use moody_dsp::fx::modular::{quantize, quantized};
    for (name, mask) in quantize::SCALES[1..].iter().zip(quantize::MASKS) {
        let Some(scale) = moody_model::Scale::parse(name) else { continue };
        let steps = scale.steps().iter().fold(0u16, |m, s| m | 1 << s);
        assert_eq!(steps, mask, "{name}");
    }
    let minor = quantize::MASKS[1];
    // D minor: D E F G A B♭ C.
    let d = |s: f64| quantized(s, 2, minor);
    assert_eq!([d(0.0), d(1.0), d(2.0), d(3.0), d(6.0), d(11.0), d(-1.0)], [0.0, 0.0, 2.0, 2.0, 5.0, 10.0, -2.0]);
    assert_eq!(quantized(1.0, 0, 0), 1.0, "no notes is every note");
}
