//! Moody's built-in processors in the mixer: added from a strip, their pictures worked by
//! hand (an EQ's handles, its thumbnail), values typed in their rows, and what they
//! measure moving while the simulated device plays. No audio device is opened.

use crate::rig::*;
use eframe::egui::{self, Key, Modifiers, Pos2, Rect, vec2};
use moody_model::{FxId, FxKind};

const ALT: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: false, command: false };

/// The value a built-in on track `row`, place `n`, stores for `name`.
fn param(rig: &Rig, row: usize, n: usize, name: &str) -> Option<f64> {
    let FxKind::Builtin { params, .. } = &rig.tracks()[row].props.fx[n].kind else { panic!("not a built-in") };
    params.get(name).copied()
}

/// Opens the panel of the fx at place `n` on the strip of track `row`.
fn open(rig: &mut Rig, row: usize, n: usize) -> FxId {
    let (id, rect) = rig.strip(row).fx[n];
    rig.click(rect.center(), NONE);
    assert_eq!(rig.app.open_fx(), Some(id));
    id
}

/// A rig whose first track has these built-ins, with the mixer open.
fn with(test: &str, kinds: &[&str]) -> Rig {
    let mut rig = Rig::new(test);
    for kind in kinds {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
    }
    rig.open_mixer();
    rig
}

fn wheel(rig: &mut Rig, at: Pos2, dy: f32) {
    rig.move_to(at, NONE);
    let event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![egui::Event::PointerMoved(at), event], NONE);
}

#[test]
fn each_built_in_is_added_from_the_plus_row_and_opens_its_own_panel() {
    let mut rig = Rig::new("builtins-add");
    rig.open_mixer();
    let kinds = [
        ("EQ", "eq", "Frequency"),
        ("Compressor", "compressor", "Threshold"),
        ("Limiter", "limiter", "Ceiling"),
        ("Reverb", "reverb", "Decay"),
        ("Analyser", "analyser", "Slope"),
        ("Loudness", "loudness", "Integrated"),
        ("Gate", "gate", "Hysteresis"),
        ("Saturator", "saturator", "Drive"),
        ("Delay", "delay", "Feedback"),
        ("Tuner", "tuner", "Reference"),
        ("Shimmer", "shimmer", "Pitch"),
        ("Plate", "plate", "Bandwidth"),
        ("Spring", "spring", "Drip"),
        ("Gated reverb", "gated", "Threshold"),
        ("Reverse reverb", "reverse", "Curve"),
        ("Convolution", "convolution", "Stretch"),
        ("Cloud", "cloud", "Density"),
        ("Tape echo", "tape", "Flutter"),
        ("Pitch delay", "pitch_delay", "Pitch"),
        ("Reverse delay", "reverse_delay", "Smooth"),
        ("Multi-tap", "multi_tap", "Swing"),
        ("Granular delay", "granular_delay", "Scatter"),
        ("Stutter", "stutter", "Gate"),
        ("Overdrive", "overdrive", "Tight"),
        ("Distortion", "distortion", "Clip"),
        ("Fuzz", "fuzz", "Bias"),
        ("Chorus", "chorus", "Voices"),
        ("Flanger", "flanger", "Manual"),
        ("Phaser", "phaser", "Stages"),
        ("Vibrato", "vibrato", "Rise"),
        ("Tremolo", "tremolo", "Mode"),
        ("Amp", "amp", "Presence"),
        ("Cab", "cab", "Blend"),
        ("Wah", "wah", "Pedal"),
        ("Octaver", "octaver", "Sub 1"),
        ("Synth", "synth", "Cutoff"),
        ("Pedal board", "board", "Width"),
    ];
    for (n, (title, kind, shown)) in kinds.into_iter().enumerate() {
        rig.click(rig.strip(1).fx_add.center(), NONE);
        rig.text(title);
        rig.key(Key::Enter, NONE);
        let chain = &rig.tracks()[1].props.fx;
        assert_eq!(chain.len(), n + 1);
        assert_eq!(chain[n].kind, FxKind::builtin(kind));
        let id = chain[n].id;
        // Opened from its row, scrolled into sight first where the list is full.
        rig.app.session_mut().view_mut().selection.tracks.clear();
        let strip = rig.strip(1);
        let Some((_, row)) = strip.fx.iter().find(|(f, _)| *f == id).copied() else {
            continue;
        };
        rig.click(row.center(), NONE);
        let params = rig.mixer().params.expect("its panel is open");
        let texts = rig.texts_in(params.rect);
        assert!(texts.contains(&title.to_string()) && texts.contains(&shown.to_string()), "{title}: {texts:?}");
        assert!(params.view.is_some(), "{title} has a picture of its own");
        rig.key(Key::Escape, NONE);
    }
}

#[test]
fn dragging_an_eq_handle_sets_frequency_and_gain_as_one_undo_step() {
    let mut rig = with("builtins-eq-drag", &["eq"]);
    open(&mut rig, 0, 0);
    let handle = rig.app.eq_handle(1).expect("band 2 has a handle");
    rig.drag(handle, handle + vec2(40.0, -30.0), NONE);
    let (freq, gain) = (param(&rig, 0, 0, "freq_2").unwrap(), param(&rig, 0, 0, "gain_2").unwrap());
    assert!(freq > 300.0 && gain > 6.0, "{freq} Hz, {gain} dB");
    assert!((rig.app.eq_handle(1).unwrap() - (handle + vec2(40.0, -30.0))).length() < 1.0, "the handle follows the pointer");
    assert_eq!(rig.undo_title(), Some("Set fx parameters".into()));
    rig.key(Key::Z, CMD);
    assert_eq!((param(&rig, 0, 0, "freq_2"), param(&rig, 0, 0, "gain_2")), (None, None), "one step takes both back");

    // With ⌥ up and down is its Q, narrower upwards.
    rig.drag(handle, handle - vec2(0.0, 40.0), ALT);
    assert!(param(&rig, 0, 0, "q_2").unwrap() > 1.5, "{:?}", param(&rig, 0, 0, "q_2"));
    assert_eq!(param(&rig, 0, 0, "freq_2"), None);
    // The wheel over a handle sets its Q too, one step once the wheel rests.
    rig.key(Key::Z, CMD);
    for _ in 0..3 {
        wheel(&mut rig, handle, 40.0);
    }
    assert!(param(&rig, 0, 0, "q_2").unwrap() > 1.0);
    rig.wait(1.0);
    assert_eq!(rig.undo_title(), Some("Set fx parameter".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(param(&rig, 0, 0, "q_2"), None, "three turns of the wheel are one step");

    // A double click puts the band back as it came.
    rig.drag(handle, handle + vec2(-20.0, 20.0), NONE);
    rig.wait(1.0);
    let moved = rig.app.eq_handle(1).unwrap();
    rig.double_click(moved);
    assert_eq!((param(&rig, 0, 0, "freq_2"), param(&rig, 0, 0, "gain_2")), (Some(200.0), Some(0.0)));
}

#[test]
fn shift_pressed_and_let_go_while_dragging_an_eq_handle_makes_it_finer_from_there_without_a_jump() {
    let mut rig = with("builtins-eq-shift-mid-drag", &["eq"]);
    open(&mut rig, 0, 0);
    let handle = rig.app.eq_handle(1).expect("band 2 has a handle");
    // 10 right and 5 up plain, twice that with ⇧, and again plain: as 22 and 11 plain.
    let at = |rig: &Rig| rig.app.eq_handle(1).unwrap();
    let [down_was, down_is, up_was, up_is] = rig.drag_shift_mid_way(handle, vec2(10.0, -5.0), at);
    assert!((down_was - down_is).length() < 0.1 && (up_was - up_is).length() < 0.1, "⇧ pressed or let go moves nothing");
    assert!((down_was - (handle + vec2(10.0, -5.0))).length() < 1.0, "the plain part counted in full: {down_was:?}");
    assert!((at(&rig) - (handle + vec2(22.0, -11.0))).length() < 1.0, "{:?} from {handle:?}", at(&rig));
    assert_eq!(rig.undo_title(), Some("Set fx parameters".into()));
}

#[test]
fn a_band_types_row_steps_through_its_types_and_a_cut_moves_only_sideways() {
    let mut rig = with("builtins-eq-type", &["eq"]);
    open(&mut rig, 0, 0);
    let rows = rig.mixer().params.unwrap().rows;
    let (_, type_row) = rows.iter().find(|(name, _)| *name == "type_1").copied().unwrap();
    assert!(rig.texts_in(type_row).contains(&"Low shelf".to_string()), "{:?}", rig.texts_in(type_row));
    rig.click(type_row.center(), NONE);
    assert_eq!(param(&rig, 0, 0, "type_1"), Some(3.0));
    for _ in 0..5 {
        rig.click(type_row.center(), NONE);
    }
    assert_eq!(param(&rig, 0, 0, "type_1"), Some(0.0), "round to the first");
    assert!(rig.texts_in(type_row).contains(&"Low cut 12".to_string()));
    let handle = rig.app.eq_handle(0).unwrap();
    rig.drag(handle, handle + vec2(30.0, -30.0), NONE);
    assert!(param(&rig, 0, 0, "freq_1").unwrap() > 80.0);
    assert_eq!(param(&rig, 0, 0, "gain_1").unwrap_or(0.0), 0.0, "a cut has no gain to drag");
}

#[test]
fn the_eq_thumbnail_opens_the_strips_first_eq_or_adds_one() {
    let mut rig = with("builtins-thumb", &["utility"]);
    let thumb = rig.strip(0).eq;
    assert_eq!(rig.texts_in(thumb), ["+ EQ"]);
    rig.click(thumb.center(), NONE);
    let chain = &rig.tracks()[0].props.fx;
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].kind, FxKind::builtin("eq"), "at the head of the chain");
    let eq = chain[0].id;
    assert_eq!(rig.app.open_fx(), Some(eq), "and open");
    assert!(rig.texts_in(rig.strip(0).eq).is_empty(), "the thumbnail draws the curve now");
    rig.click(thumb.center(), NONE);
    assert_eq!(rig.app.open_fx(), None, "a second click closes it");
    rig.click(thumb.center(), NONE);
    assert_eq!(rig.app.open_fx(), Some(eq));
    assert_eq!(rig.tracks()[0].props.fx.len(), 2, "it opens the EQ there is, and adds no other");
    // The master's too.
    rig.click(rig.master().eq.center(), NONE);
    let master = &rig.app.session().project().props.master.fx;
    assert_eq!(master[0].kind, FxKind::builtin("eq"));
}

#[test]
fn a_value_is_typed_in_its_row() {
    let mut rig = with("builtins-type", &["eq"]);
    open(&mut rig, 0, 0);
    let rows = rig.mixer().params.unwrap().rows;
    let (_, freq) = rows.iter().find(|(name, _)| *name == "freq_1").copied().unwrap();
    let value = moody_ui::value_rect(freq).center();
    rig.click(value, NONE);
    assert_eq!(rig.app.level_typed(), Some("80.0 Hz"));
    rig.text("1.5k");
    rig.key(Key::Enter, NONE);
    assert_eq!(param(&rig, 0, 0, "freq_1"), Some(1500.0));
    assert!(rig.texts_in(freq).contains(&"1.50 kHz".to_string()));
    // Escape leaves it as it was; what cannot be read is said.
    rig.click(value, NONE);
    rig.text("200");
    rig.key(Key::Escape, NONE);
    assert_eq!(param(&rig, 0, 0, "freq_1"), Some(1500.0));
    rig.click(value, NONE);
    rig.text("loud");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.message().contains("not a value"), "{}", rig.app.message());
    assert_eq!(param(&rig, 0, 0, "freq_1"), Some(1500.0));
    // A drag along the row is on octaves: as far again doubles it again.
    let span = freq.width();
    let start = egui::pos2(freq.left() + 20.0, freq.top() + 24.0);
    rig.drag(start, start + vec2(span / 10.0, 0.0), NONE);
    let once = param(&rig, 0, 0, "freq_1").unwrap();
    assert!((once / 1500.0 - 2f64.powf(1000f64.log2() / 10.0)).abs() < 0.01, "{once}");
}

/// The text of the open panel's picture.
fn view_texts(rig: &Rig) -> Vec<String> {
    let params = rig.mixer().params.unwrap();
    rig.texts_in(params.view.unwrap())
}

/// The gain reduction a panel's picture shows, dB.
fn reduction(rig: &Rig) -> f64 {
    let texts = view_texts(rig);
    let text = texts.iter().find(|t| t.ends_with(" dB") && t.chars().next().is_some_and(|c| c == '−' || c == '0')).unwrap();
    text.trim_end_matches(" dB").replace('−', "-").parse().unwrap()
}

#[test]
fn what_built_ins_measure_moves_while_the_simulated_device_plays_and_stands_still_when_stopped() {
    let mut rig = Rig::simulated("builtins-readouts", vec![wav("builtins-readouts.wav")]);
    for kind in ["compressor", "analyser", "loudness"] {
        rig.on_track(0, "fx.add", serde_json::json!({ "kind": kind }));
    }
    let comp = rig.tracks()[0].props.fx[0].id.to_string();
    rig.app.session_mut().run("fx.set_param", serde_json::json!({ "fx": comp, "param": "threshold", "value": -40.0 })).unwrap();
    rig.open_mixer();

    // The compressor's gain reduction.
    open(&mut rig, 0, 0);
    assert_eq!(reduction(&rig), 0.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.3);
    let first = reduction(&rig);
    assert!(first < -10.0, "{first}");
    rig.key(Key::Space, NONE);
    // Stopped, the chain rings out: the compressor lets go as it does of any silence.
    rig.wait(1.0);
    assert_eq!(reduction(&rig), 0.0, "nothing is reduced while nothing plays");
    rig.wait(0.5);
    assert_eq!(reduction(&rig), 0.0);

    // The analyser's spectrum.
    open(&mut rig, 0, 1);
    rig.key(Key::Space, NONE);
    rig.wait(0.2);
    let (level, takes) = rig.app.open_spectrum().expect("the analyser shows a spectrum");
    rig.wait(0.2);
    let (_, later) = rig.app.open_spectrum().unwrap();
    assert!(level > -40.0 && later > takes, "{level} dB, {takes} then {later}");
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    let stopped = rig.app.open_spectrum().unwrap();
    rig.wait(0.5);
    rig.wait(0.5);
    assert_eq!(rig.app.open_spectrum().unwrap(), stopped, "a stopped spectrum stands still");

    // The loudness meter measured what played so far; its Reset starts it again, and it
    // reads anew as it plays, and stays when stopped.
    open(&mut rig, 0, 2);
    let view = rig.mixer().params.unwrap().view.unwrap();
    let button = moody_ui::loudness_reset(view);
    assert!(rig.texts_in(button).contains(&"Reset".to_string()));
    assert!(!view_texts(&rig).contains(&"—".to_string()), "{:?}", view_texts(&rig));
    rig.click(button.center(), NONE);
    rig.wait(0.1);
    assert_eq!(view_texts(&rig).iter().filter(|t| *t == "—").count(), 5, "{:?}", view_texts(&rig));
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    let playing = view_texts(&rig);
    let integrated = playing[playing.iter().position(|t| t == "Integrated").unwrap() + 2].clone();
    assert!(integrated.starts_with('−'), "{playing:?}");
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    let stopped = view_texts(&rig);
    rig.wait(0.5);
    assert_eq!(view_texts(&rig), stopped);
}

#[test]
fn a_multi_taps_pattern_is_made_in_its_picture() {
    let mut rig = with("builtins-multi-tap", &["multi_tap"]);
    open(&mut rig, 0, 0);
    let params = rig.mixer().params.unwrap();
    let texts = rig.texts_in(params.rect);
    assert!(texts.contains(&"7 taps · 1/16".to_string()), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("Step ") || t.starts_with("Side ")), "the steps are not rows: {texts:?}");

    // A click on an empty step puts a tap there, in the middle.
    let (cell, bar) = rig.app.tap_cell(1).unwrap();
    assert_eq!(bar, Rect::NOTHING);
    rig.click(cell.center(), NONE);
    assert_eq!((param(&rig, 0, 0, "step_2"), param(&rig, 0, 0, "side_2")), (Some(70.0), Some(0.0)));
    assert!(rig.texts_in(params.rect).contains(&"8 taps · 1/16".to_string()));

    // Dragged up, it is louder, as one undo step; let go where it was pressed, it is the same.
    let (_, bar) = rig.app.tap_cell(1).unwrap();
    let reach = rig.app.tap_cell(0).unwrap().1.height() / 0.9;
    rig.drag(bar.center(), bar.center() - vec2(0.0, 0.1 * reach), NONE);
    let level = param(&rig, 0, 0, "step_2").unwrap();
    assert!((level - 80.0).abs() < 1.0, "{level}");
    assert_eq!(rig.undo_title(), Some("Set fx parameter".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(param(&rig, 0, 0, "step_2"), Some(70.0));

    // ⇧-click: to the left, then the right, and its bar hangs down from the line.
    rig.click(bar.center(), SHIFT);
    assert_eq!(param(&rig, 0, 0, "side_2"), Some(1.0));
    rig.click(bar.center(), SHIFT);
    assert_eq!(param(&rig, 0, 0, "side_2"), Some(2.0));
    let (_, hung) = rig.app.tap_cell(1).unwrap();
    assert!(hung.top() >= bar.center().y - 1.0, "below the line: {hung:?} against {bar:?}");
    rig.look_at("pattern", rig.mixer().params.unwrap().view.unwrap());

    // A click on a tap takes it away.
    rig.click(hung.center(), NONE);
    assert_eq!(param(&rig, 0, 0, "step_2"), Some(0.0));
}
