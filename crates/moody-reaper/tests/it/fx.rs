//! Effects: plug-ins with their state, and Reaper's own effects as built-ins, checked
//! against what REAPER showed for them (`stock.txt`, written by `stock.lua` with `stock.rpp`).

use crate::import::{named, open};
use moody_model::{FxKind, FxSlot, PluginFormat, base64};
use std::collections::BTreeMap;

fn params(slot: &FxSlot) -> (&str, &BTreeMap<String, f64>) {
    match &slot.kind {
        FxKind::Builtin { name, params } => (name, params),
        other => panic!("not a built-in: {other:?}"),
    }
}

/// What REAPER showed for a parameter of an effect, as a number.
fn shown(effect: &str, param: &str) -> f64 {
    let text = std::fs::read_to_string(crate::import::dir().join("stock.txt")).unwrap();
    text.lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|v| v[0] == effect && v[1] == param)
        .and_then(|v| v[2].trim_start_matches('+').parse().ok())
        .unwrap_or_else(|| panic!("REAPER showed nothing for {effect} {param}"))
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Equal to what REAPER shows, which it rounds to its last digit.
fn close(got: f64, want: f64, what: &str) {
    let tol = (want.abs() * 0.01).max(0.06);
    assert!((got - want).abs() <= tol, "{what}: {got} against REAPER's {want}");
}

#[test]
fn reapers_own_effects_become_built_ins_set_as_reaper_showed_them() {
    let imported = open("stock");
    let fx = &named(&imported.project, "Stock").props.fx;
    let names: Vec<&str> = fx.iter().map(|s| params(s).0).collect();
    assert_eq!(names, ["compressor", "gate", "limiter", "eq", "delay", "reverb"]);
    let p = |n: usize, name: &str| *params(&fx[n]).1.get(name).unwrap_or_else(|| panic!("{} has no {name}", names[n]));

    close(p(0, "threshold"), shown("ReaComp", "Threshold"), "compressor threshold");
    close(p(0, "ratio"), shown("ReaComp", "Ratio"), "ratio");
    close(p(0, "attack"), shown("ReaComp", "Attack"), "attack");
    close(p(0, "release"), shown("ReaComp", "Release"), "release");
    close(p(0, "sidechain_hp"), shown("ReaComp", "Hipass"), "detector high-pass");
    close(p(0, "knee"), shown("ReaComp", "Knee"), "knee");
    close(p(0, "auto_makeup"), shown("ReaComp", "Auto Make Up Gain"), "auto make-up");

    close(p(1, "threshold"), shown("ReaGate", "Threshold"), "gate threshold");
    close(p(1, "attack"), shown("ReaGate", "Attack"), "gate attack");
    close(p(1, "release"), shown("ReaGate", "Release"), "gate release");
    close(p(1, "hold"), shown("ReaGate", "Hold"), "hold");
    close(p(1, "key_lp"), shown("ReaGate", "Lowpass"), "key low-pass");
    close(p(1, "key_hp"), shown("ReaGate", "Hipass"), "key high-pass");
    close(p(1, "range"), shown("ReaGate", "Noise level"), "range");
    close(p(1, "hysteresis"), -shown("ReaGate", "Hysteresis"), "hysteresis");

    close(p(2, "input"), -shown("ReaLimit", "Threshold"), "limiter input");
    close(p(2, "ceiling"), shown("ReaLimit", "Ceiling"), "ceiling");
    close(p(2, "release"), shown("ReaLimit", "Release"), "limiter release");

    close(p(3, "gain_1"), shown("ReaEQ", "Gain-Low Shelf"), "low shelf gain");
    close(p(3, "freq_2"), shown("ReaEQ", "Freq-Band 2"), "band 2 frequency");
    close(p(3, "gain_2"), shown("ReaEQ", "Gain-Band 2"), "band 2 gain");
    let w = 2f64.powf(shown("ReaEQ", "BW-Band 2"));
    close(p(3, "q_2"), w.sqrt() / (w - 1.0), "band 2 Q from its bandwidth");
    // The high shelf was switched off; the high-pass is off as ReaEQ starts; Moody's sixth is spare.
    assert_eq!([p(3, "on_1"), p(3, "on_4"), p(3, "on_5"), p(3, "on_6")], [1.0, 0.0, 0.0, 0.0]);

    // Three eighth notes are a dotted quarter, which follows the tempo; at 100 bpm 900 ms.
    assert_eq!(p(4, "note"), 10.0);
    close(p(4, "time"), 900.0, "delay time");
    close(p(4, "feedback"), 100.0 * amp(shown("ReaDelay", "1: Feedback")), "feedback");
    close(p(4, "high_cut"), shown("ReaDelay", "1: Lowpass"), "delay high cut");
    close(p(4, "low_cut"), shown("ReaDelay", "1: Hipass"), "delay low cut");
    let (wet, dry) = (amp(shown("ReaDelay", "Wet")), amp(shown("ReaDelay", "Dry")));
    close(p(4, "mix"), 100.0 * wet / (wet + dry), "delay mix");

    close(p(5, "size"), shown("ReaVerbate", "Room size"), "room size");
    close(p(5, "damping"), shown("ReaVerbate", "Dampening"), "damping");
    close(p(5, "width"), 100.0 * shown("ReaVerbate", "Width"), "width");
    close(p(5, "predelay"), shown("ReaVerbate", "Delay"), "pre-delay");
    close(p(5, "high_cut"), shown("ReaVerbate", "Lowpass"), "reverb high cut");
    close(p(5, "low_cut"), shown("ReaVerbate", "Hipass"), "reverb low cut");
    let (wet, dry) = (amp(shown("ReaVerbate", "Wet")), amp(shown("ReaVerbate", "Dry")));
    close(p(5, "mix"), 100.0 * wet / (wet + dry), "reverb mix");

    for line in ["ReaComp", "ReaGate", "ReaLimit", "ReaEQ", "ReaDelay", "ReaVerbate"] {
        assert!(
            imported.report.iter().any(|l| l.starts_with(&format!("{line} on Stock comes across as"))),
            "{:#?}",
            imported.report
        );
    }
}

#[test]
fn every_parameter_the_import_sets_is_one_the_built_in_has_and_in_its_range() {
    for name in ["stock", "fx"] {
        let imported = open(name);
        for t in imported.project.all_tracks() {
            for slot in &t.props.fx {
                let FxKind::Builtin { name, params } = &slot.kind else { continue };
                let builtin = moody_dsp::fx::builtin(name).unwrap_or_else(|| panic!("no built-in {name}"));
                for (param, value) in params {
                    let desc = builtin.param(param).unwrap_or_else(|| panic!("{name} has no {param}"));
                    assert!((desc.min..=desc.max).contains(value), "{name} {param} {value}");
                }
            }
        }
    }
}

#[test]
fn a_vst3_or_clap_plug_in_comes_across_with_its_own_state_and_bypass() {
    let imported = open("fx");
    let fx = &named(&imported.project, "Effects").props.fx;
    let kinds: Vec<String> = fx.iter().map(|s| s.kind.key()).collect();
    assert_eq!(kinds, ["eq", "compressor", "vst3:ABCDEF019182FAEB566D624153465854", "clap:org.surge-synth-team.surge-xt-fx"]);
    assert_eq!(fx.iter().map(|s| s.bypass).collect::<Vec<_>>(), [false, true, false, false]);
    assert!(imported.report.iter().any(|l| l.contains("delay/delay") && l.contains("JS")), "{:#?}", imported.report);
    assert!(imported.report.iter().any(|l| l.contains("automation of VST3: Surge XT Effects")), "{:#?}", imported.report);

    let state = |s: &FxSlot| match &s.kind {
        FxKind::Plugin { format, name, state, .. } => {
            assert_eq!(name, "Surge XT Effects");
            (*format, base64::decode(state.as_deref().unwrap()).unwrap())
        }
        _ => panic!("not a plug-in"),
    };
    let (format, vst3) = state(&fx[2]);
    assert_eq!(format, PluginFormat::Vst3);
    let (_, clap) = state(&fx[3]);
    // Moody's VST3 state: its magic and version, then the component's and the controller's.
    assert_eq!(&vst3[..5], b"MVS3\x01");
    let len = u32::from_le_bytes(vst3[5..9].try_into().unwrap()) as usize;
    let component = &vst3[9..9 + len];
    // Surge XT's VST3 component keeps what its CLAP twin keeps, and a little of its own after.
    assert!(clap.starts_with(b"VC2!") && component.starts_with(&clap), "{:?}", &component[..16]);
    assert_eq!(vst3.len(), 9 + len + 4, "the controller's part is empty");
}
