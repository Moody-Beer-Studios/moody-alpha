//! The pedal board's graph as the engine runs it: ways kept in time, splits that sum back,
//! lights that pass the sound.

use moody_dsp::fx::Fx;
use moody_engine::{board_param_id, make_builtin_slot};
use moody_model::board::{Board, Cable, IN, Node, OUT};
use moody_model::{FxKind, FxSlot};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

fn node(id: u32, name: &str, params: &[(&str, f64)]) -> Node {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    Node { id, kind: FxKind::Builtin { name: name.into(), params }, on: true, x: 0.0, y: 0.0, file: None }
}

/// A board of `nodes` and `cables`, made and set as the rack would: its values set after
/// it is prepared, each by the number the plan gives it.
fn board(nodes: Vec<Node>, cables: &[(u32, u8, u32, u8)], values: &[(&str, f64)]) -> (Box<dyn Fx>, Board) {
    let cables = cables.iter().map(|&(f, o, t, i)| Cable::new(f, o, t, i)).collect();
    let graph = Board { nodes, cables, ..Board::default() };
    graph.check().unwrap();
    let slot = FxSlot { board: Some(Box::new(graph.clone())), ..FxSlot::new(FxKind::builtin("board")) };
    let mut fx = make_builtin_slot(&slot).unwrap();
    fx.prepare(RATE, 512);
    for n in &graph.nodes {
        if let FxKind::Builtin { params, .. } = &n.kind {
            for (k, v) in params {
                fx.set_param(board_param_id(&graph, &Board::value_key(n.id, k)).unwrap(), *v);
            }
        }
        fx.set_param(board_param_id(&graph, &Board::value_key(n.id, "on")).unwrap(), if n.on { 1.0 } else { 0.0 });
    }
    for (k, v) in values {
        fx.set_param(board_param_id(&graph, k).unwrap_or_else(|| panic!("no {k}")), *v);
    }
    fx.reset();
    (fx, graph)
}

fn play(fx: &mut dyn Fx, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut a, mut b) = (l.to_vec(), r.to_vec());
    for (x, y) in a.chunks_mut(300).zip(b.chunks_mut(300)) {
        fx.process(x, y);
    }
    (a, b)
}

fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32) - 0.5
        })
        .collect()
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

#[test]
fn a_board_with_every_node_off_is_the_plain_sound_sample_for_sample() {
    let mut nodes = vec![node(2, "overdrive", &[]), node(3, "chorus", &[]), node(4, "fuzz", &[])];
    nodes.iter_mut().for_each(|n| n.on = false);
    let (mut fx, _) = board(nodes, &[(IN, 0, 2, 0), (2, 0, 3, 0), (3, 0, 4, 0), (4, 0, OUT, 0)], &[]);
    assert_eq!(fx.latency(), 0);
    let (l, r) = (noise(4800, 7), noise(4800, 9));
    let out = play(fx.as_mut(), &l, &r);
    assert!(out == (l, r), "not the plain sound");
}

#[test]
fn a_split_by_frequency_into_a_mix_sums_back_flat_within_a_tenth_of_a_db() {
    for slope in [0.0, 1.0] {
        let nodes = vec![node(2, "split", &[("mode", 1.0), ("crossover", 800.0), ("slope", slope)]), node(3, "mix", &[])];
        let cables = [(IN, 0, 2, 0), (2, 0, 3, 0), (2, 1, 3, 1), (3, 0, OUT, 0)];
        for hz in [100.0, 400.0, 800.0, 1600.0, 6400.0] {
            let (mut fx, _) = board(nodes.clone(), &cables, &[]);
            let s: Vec<f32> = (0..24_000).map(|i| (0.5 * (TAU * hz * i as f64 / RATE).sin()) as f32).collect();
            let (l, _) = play(fx.as_mut(), &s, &s);
            let db = level_at(&l[12_000..], hz) - level_at(&s[12_000..], hz);
            assert!(db.abs() < 0.1, "slope {slope}, {hz} Hz: {db:.3} dB");
        }
    }
}

#[test]
fn a_split_by_sides_or_by_mid_and_side_into_a_mix_is_the_sound_again() {
    for mode in [2.0, 3.0] {
        let nodes = vec![node(2, "split", &[("mode", mode)]), node(3, "mix", &[])];
        let (mut fx, _) = board(nodes, &[(IN, 0, 2, 0), (2, 0, 3, 0), (2, 1, 3, 1), (3, 0, OUT, 0)], &[]);
        let (l, r) = (noise(4800, 3), noise(4800, 5));
        let (a, b) = play(fx.as_mut(), &l, &r);
        let most = a.iter().zip(&l).chain(b.iter().zip(&r)).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(most < 1e-6, "mode {mode}: off by {most}");
    }
}

#[test]
fn two_ways_of_different_latency_meet_in_time_and_a_click_comes_out_once() {
    // A limiter (which looks ahead) on one way, nothing on the other, mixed.
    let nodes = vec![node(2, "limiter", &[("ceiling", 0.0)]), node(3, "mix", &[("level_1", -6.0206), ("level_2", -6.0206)])];
    let (mut fx, _) = board(nodes, &[(IN, 0, 2, 0), (2, 0, 3, 0), (IN, 0, 3, 1), (3, 0, OUT, 0)], &[]);
    let latency = fx.latency();
    assert!(latency > 0, "the limiter looks ahead");
    let mut click = vec![0.0f32; 9600];
    click[100] = 0.5;
    let (l, _) = play(fx.as_mut(), &click, &click);
    let heard: Vec<(usize, f32)> = l.iter().copied().enumerate().filter(|(_, v)| v.abs() > 0.01).collect();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].0, 100 + latency);
    assert!((heard[0].1 - 0.5).abs() < 0.01, "{heard:?}");
}

#[test]
fn a_node_switched_off_is_held_back_by_its_latency_so_the_ways_still_meet() {
    let mut limiter = node(2, "limiter", &[]);
    limiter.on = false;
    let (mut fx, _) =
        board(vec![limiter, node(3, "mix", &[])], &[(IN, 0, 2, 0), (2, 0, 3, 0), (IN, 0, 3, 1), (3, 0, OUT, 0)], &[]);
    let mut click = vec![0.0f32; 4800];
    click[10] = 0.25;
    let (l, _) = play(fx.as_mut(), &click, &click);
    let heard: Vec<usize> = (0..l.len()).filter(|i| l[*i].abs() > 0.01).collect();
    assert_eq!(heard, [10 + fx.latency()]);
}

#[test]
fn in_and_out_rows_set_its_gain_channels_width_and_pan() {
    let (mut fx, _) = board(Vec::new(), &[(IN, 0, OUT, 0)], &[("in_gain", 6.0206), ("in_channels", 2.0), ("out_level", -6.0206)]);
    let (l, r) = (noise(480, 1), noise(480, 2));
    let (a, b) = play(fx.as_mut(), &l, &r);
    // Left of the input on both sides, as loud as it came in.
    assert!(a.iter().zip(&l).chain(b.iter().zip(&l)).all(|(x, y)| (x - y).abs() < 1e-5));
    let (mut fx, _) = board(Vec::new(), &[(IN, 0, OUT, 0)], &[("width", 0.0), ("pan", 100.0)]);
    let (a, b) = play(fx.as_mut(), &l, &r);
    assert!(a.iter().all(|x| *x == 0.0), "panned right");
    assert!(b.iter().zip(l.iter().zip(&r)).all(|(x, (p, q))| (x - 0.5 * (p + q)).abs() < 1e-5), "the middle, on the right");
}

#[test]
fn ins_gate_shuts_what_is_quiet_and_lets_a_note_through() {
    let (mut fx, _) = board(Vec::new(), &[(IN, 0, OUT, 0)], &[("gate", 1.0), ("gate_threshold", -40.0)]);
    let hiss: Vec<f32> = noise(48_000, 4).iter().map(|v| v * 0.001).collect();
    let (a, _) = play(fx.as_mut(), &hiss, &hiss);
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    assert!(rms(&a[24_000..]) < rms(&hiss[24_000..]) * 0.01, "hiss shut out");
    let note: Vec<f32> = noise(48_000, 4).iter().map(|v| v * 0.5).collect();
    let (b, _) = play(fx.as_mut(), &note, &note);
    assert!(rms(&b[24_000..]) > rms(&note[24_000..]) * 0.9, "a note goes through");
}

#[test]
fn a_nodes_values_reach_it_through_the_board() {
    // A fuzz turned to nothing but its level is silence.
    let (mut fx, graph) = board(vec![node(2, "utility", &[])], &[(IN, 0, 2, 0), (2, 0, OUT, 0)], &[]);
    fx.set_param(board_param_id(&graph, "n2.gain").unwrap(), -60.0);
    fx.reset();
    let s = noise(9600, 11);
    let (a, _) = play(fx.as_mut(), &s, &s);
    assert!(a[4800..].iter().all(|v| v.abs() < 1e-3));
    assert_eq!(board_param_id(&graph, "n2.nothing"), None);
    assert_eq!(board_param_id(&graph, "n7.gain"), None);
}

/// Halves what comes in: a stand-in for a plug-in.
struct Half;

impl Fx for Half {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().chain(r.iter_mut()).for_each(|x| *x *= 0.5);
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

#[test]
fn a_plug_in_on_the_board_is_an_instance_of_the_racks_made_once_and_waited_for() {
    use moody_engine::{Audio, FxFactory, KernelCache, Media, Quality, Rack, compile_in, render};
    use moody_model::{Item, Op, Parent, Project, Source, SourceId, Track, TrackSlot};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    // The plug-in is not loaded at the first compile, and is at the second.
    let (asked, made) = (Rc::new(Cell::new(0u32)), Rc::new(Cell::new(0u32)));
    let factory: FxFactory = {
        let (asked, made) = (asked.clone(), made.clone());
        Rc::new(move |slot: &FxSlot| match &slot.kind {
            FxKind::Plugin { .. } => {
                asked.set(asked.get() + 1);
                (asked.get() > 1).then(|| {
                    made.set(made.get() + 1);
                    Box::new(Half) as Box<dyn Fx>
                })
            }
            FxKind::Builtin { .. } => make_builtin_slot(slot),
        })
    };
    let mut project = Project::new();
    let mut media = Media::new();
    let source = SourceId::new();
    let frames = RATE as usize;
    let s =
        Source { id: source, path: String::new(), hash: String::new(), rate: RATE as u32, channels: 1, frames: frames as u64 };
    Op::AddSource(s).apply(&mut project).unwrap();
    media.insert(source, Audio::new(RATE as u32, vec![vec![0.5; frames]]));
    let plugin = Node {
        id: 2,
        kind: FxKind::plugin(moody_model::PluginFormat::Clap, "test.half", "Half"),
        on: true,
        x: 0.0,
        y: 0.0,
        file: None,
    };
    let graph =
        Board { nodes: vec![plugin], cables: vec![Cable::new(IN, 0, 2, 0), Cable::new(2, 0, OUT, 0)], ..Board::default() };
    let mut track = Track::new("Guitar");
    track.props.fx.push(FxSlot { board: Some(Box::new(graph)), ..FxSlot::new(FxKind::builtin("board")) });
    let lane = track.lanes[0].id;
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track }.apply(&mut project).unwrap();
    Op::InsertItem { lane, item: Item::new(source, 0.0, 1.0, 0.0) }.apply(&mut project).unwrap();
    let mut rack = Rack::new(factory);
    let mut kernels = KernelCache::default();
    let mut level = || {
        let plan = compile_in(&project, &media, RATE, Quality::Offline, &mut kernels, &mut rack);
        render(Arc::new(plan), 0.0, 1.0)[frames]
    };
    let loading = level();
    let loaded = level();
    let again = level();
    assert!(loading > 0.0 && (loaded / loading - 0.5).abs() < 1e-3, "{loading} then {loaded}");
    assert_eq!(again, loaded);
    assert_eq!(made.get(), 1, "the plug-in is made once and kept");
}

#[test]
fn the_board_measures_the_sound_at_each_node_s_ports_and_a_way_not_taken_is_silent() {
    // A Split by sides: the left goes through a utility at −12 dB, the right is not wired
    // past the split; a sine on the left only.
    let nodes = vec![node(2, "split", &[("mode", 2.0)]), node(3, "utility", &[("gain", -12.0)])];
    let (mut fx, _) = board(nodes, &[(IN, 0, 2, 0), (2, 0, 3, 0), (3, 0, OUT, 0)], &[]);
    let l: Vec<f32> = (0..9600).map(|k| 0.5 * (TAU * 440.0 * k as f64 / RATE).sin() as f32).collect();
    let r = vec![0.0; l.len()];
    play(fx.as_mut(), &l, &r);
    let ports = moody_dsp::fx::board::ports(&fx.readout().unwrap());
    let at = |id: u32| ports.iter().find(|(n, _)| *n == id).unwrap().1;
    let half = 20.0 * 0.5f32.log10();
    assert!((at(IN)[1] - half).abs() < 0.5, "In's output: {:?}", at(IN));
    assert!((at(2)[0] - half).abs() < 0.5, "into the split: {:?}", at(2));
    assert!((at(2)[1] - half).abs() < 0.5 && at(2)[2] < -90.0, "its left way loud, its right silent: {:?}", at(2));
    assert!((at(3)[1] - (half - 12.0)).abs() < 0.5, "the utility gives 12 dB less: {:?}", at(3));
    assert!((at(OUT)[0] - (half - 12.0)).abs() < 0.5, "into Out: {:?}", at(OUT));
}

#[test]
fn a_node_that_nothing_feeds_does_not_take_in_s_place() {
    // A chorus on the board wired to nothing: In still plays first, and the sound reaches Out.
    let nodes = vec![node(2, "utility", &[]), node(3, "chorus", &[])];
    let (mut fx, g) = board(nodes, &[(IN, 0, 2, 0), (2, 0, OUT, 0)], &[]);
    let order = g.order().unwrap();
    assert_eq!((order[0], *order.last().unwrap()), (IN, OUT), "{order:?}");
    let l: Vec<f32> = (0..9600).map(|k| 0.5 * (TAU * 440.0 * k as f64 / RATE).sin() as f32).collect();
    let (a, _) = play(fx.as_mut(), &l, &l.clone());
    assert_eq!(a, l, "the sound, sample for sample");
    let ports = moody_dsp::fx::board::ports(&fx.readout().unwrap());
    assert!(ports.iter().find(|(n, _)| *n == 3).unwrap().1.iter().all(|db| *db < -90.0), "the chorus hears nothing");
}
