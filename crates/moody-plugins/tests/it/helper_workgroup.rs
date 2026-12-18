//! The audio thread of a helper in the workgroup of the device that plays: it joins the one
//! it is handed, leaves it for another or for none, joins again after its helper was loaded
//! again, and its helper still ends cleanly. No test opens a device, so the workgroups here
//! are made without one, and given to `Plugins` in place of the engine's device's. What the
//! blocks cost through a helper is counted on the way.

use crate::common::studio::*;
use crate::common::*;
use crate::helper::{behaved, bits, bundle_of, helper_of, hosted, runs, signal, studio_in_helpers, until};
use moody_core::Session;
use moody_model::*;
use moody_plugins::{Fx, PluginHandle, Workgroup, helpers_crashed};
use std::time::Duration;

macro_rules! both {
    ($clap:ident, $vst3:ident, $body:ident) => {
        #[test]
        fn $clap() {
            $body(CLAP)
        }

        #[test]
        fn $vst3() {
            $body(VST3)
        }
    };
}

fn workgroup(name: &str) -> Workgroup {
    Workgroup::without_device(name).expect("this system has workgroups")
}

#[test]
fn the_audio_thread_of_a_helper_joins_the_workgroup_it_is_handed_leaves_it_for_another_and_ends_cleanly() {
    let (_dir, bundle) = plugins();
    let (a, b) = (workgroup("moody-test-a"), workgroup("moody-test-b"));
    assert!(a.same(&a.clone()) && !a.same(&b));
    let mut here = PluginHandle::load(&bundle, "moody.test.gain").unwrap();
    let mut there = hosted(&bundle, "moody.test.gain");
    let (mut dry, mut wet) = (here.take_fx().unwrap(), there.take_fx().unwrap());
    dry.prepare(48000.0, 256);
    wet.prepare(48000.0, 256);
    // What it plays is the same in a workgroup and out of one.
    let mut frames = 0u32;
    let mut same = |dry: &mut moody_plugins::PluginFx, wet: &mut moody_plugins::PluginFx| {
        let x: Vec<f32> = (0..256).map(|i| ((frames + i) as f32 * 0.37).sin()).collect();
        frames += 256;
        let (mut l, mut r, mut l2, mut r2) = (x.clone(), x.clone(), x.clone(), x);
        dry.process(&mut l, &mut r);
        wet.process(&mut l2, &mut r2);
        bits(&l) == bits(&l2) && bits(&r) == bits(&r2)
    };
    assert!(same(&mut dry, &mut wet));
    assert!(!there.in_workgroup() && there.workgroup_joined() == 0);
    // Handed one, its audio thread joins it, between blocks.
    there.join_workgroup(Some(&a), 1);
    until("it has joined the first", || there.workgroup_joined() == 1);
    assert!(there.in_workgroup());
    assert!(same(&mut dry, &mut wet));
    // Handed another, it leaves the first and joins that: a thread is in one at a time.
    there.join_workgroup(Some(&b), 2);
    assert!(!there.in_workgroup() || there.workgroup_joined() == 2);
    until("it has joined the second", || there.workgroup_joined() == 2);
    assert!(there.in_workgroup());
    assert!(same(&mut dry, &mut wet));
    // Handed none, it leaves.
    there.join_workgroup(None, 3);
    until("it has left", || there.workgroup_joined() == 0);
    assert!(!there.in_workgroup());
    assert!(same(&mut dry, &mut wet));
    // In one again, its helper is let go of: the thread leaves before it ends, or the
    // helper would end by a trap.
    there.join_workgroup(Some(&a), 4);
    until("it has joined again", || there.in_workgroup());
    assert!(same(&mut dry, &mut wet));
    behaved(&there, &bundle);
    assert_eq!(there.param_value(PARAM_THREAD_ERRORS), Some(0.0));
    let pid = there.helper_pid().unwrap();
    drop((there, wet));
    until("its helper has ended", || !runs(pid));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(helpers_crashed(), 0, "a helper ended by a signal that was not a kill");
    // One in this process has no helper thread to put anywhere.
    here.join_workgroup(Some(&a), 5);
    assert!(!here.in_workgroup() && here.block_costs().is_none());
}

both!(
    in_a_project_every_helper_follows_the_workgroup_that_plays_also_one_loaded_again_after_a_death,
    in_a_project_every_vst3_helper_follows_the_workgroup_that_plays_also_one_loaded_again_after_a_death,
    follows
);

fn follows(g: Gain) {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    let bundle = bundle_of(&s, g);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    // The simulated device has no workgroup: nothing is joined.
    assert!(s.engine.workgroup().is_none());
    for _ in 0..5 {
        s.wait(0.02);
    }
    assert!(!s.plugins.in_workgroup(fx));
    // A device with one plays (here: one handed over in its place).
    let (a, b) = (workgroup("moody-test-a"), workgroup("moody-test-b"));
    s.plugins.use_workgroup(Some(a.clone()));
    until("its helper's audio thread is in it", || {
        s.wait(0.02);
        s.plugins.in_workgroup(fx)
    });
    // Another plug-in arrives: its helper joins too.
    let other = s.add(track, g);
    until("the new helper's audio thread is in it", || {
        s.wait(0.02);
        s.plugins.in_workgroup(other)
    });
    // Another device plays: both follow.
    s.plugins.use_workgroup(Some(b));
    s.frame();
    assert!(!s.plugins.in_workgroup(fx) || s.plugins.with_handle(fx, |h| h.workgroup_joined()) == Some(2));
    until("both are in the other", || {
        s.wait(0.02);
        s.plugins.in_workgroup(fx) && s.plugins.in_workgroup(other)
    });
    assert_eq!(s.plugins.with_handle(fx, |h| h.workgroup_joined()), Some(2));
    // Its helper dies and it is loaded again: the new helper's audio thread joins.
    let pid = helper_of(&s, fx).unwrap();
    signal(pid, libc::SIGKILL);
    until("it runs again in a new helper, in the workgroup", || {
        s.wait(0.02);
        helper_of(&s, fx).is_some_and(|new| new != pid) && s.plugins.in_workgroup(fx)
    });
    assert!(s.plugins.in_workgroup(other));
    // Nothing plays through a device any more: they leave.
    s.plugins.use_workgroup(None);
    until("both have left", || {
        s.wait(0.02);
        [fx, other].iter().all(|fx| s.plugins.with_handle(*fx, |h| h.workgroup_joined()) == Some(0))
    });
    assert!(!s.plugins.in_workgroup(fx) && !s.plugins.in_workgroup(other));
    s.messages.clear();
    for fx in [fx, other] {
        s.plugins.with_handle(fx, |h| behaved(h, &bundle));
        assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    }
    assert!(s.messages.is_empty(), "{:?}", s.messages);
}

#[test]
fn what_the_blocks_cost_through_each_helper_is_counted_and_can_be_printed() {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    let track = s.track(s.noise, |_| {});
    let (a, b) = (s.add(track, CLAP), s.add(track, VST3));
    s.plugins.use_workgroup(Some(workgroup("moody-test")));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    until("the CLAP plug-in's helper is in the workgroup", || {
        s.wait(0.05);
        s.plugins.in_workgroup(a)
    });
    s.plugins.with_handle(a, |h| h.block_costs());
    s.wait(0.5);
    // Counted for every block that went across, by Moody's audio thread and the helper's.
    let costs = s.plugins.with_handle(a, |h| h.block_costs()).flatten().expect("it is in a helper");
    assert!(costs.blocks >= 20, "{costs:?}");
    let second = Duration::from_secs(1);
    assert!(costs.work > Duration::ZERO && costs.work <= costs.work_worst && costs.work_worst < second, "{costs:?}");
    assert!(costs.hop > Duration::ZERO && costs.hop <= costs.hop_worst && costs.hop_worst < second, "{costs:?}");
    // Asked again at once, there is next to nothing since.
    let since = s.plugins.with_handle(a, |h| h.block_costs()).flatten().unwrap();
    assert!(since.blocks < 5 && since.work_worst <= costs.work_worst.max(second), "{since:?}");
    // What `MOODY_HOST_LOG` prints: the callback, then a line for each helper.
    s.wait(0.5);
    let lines = s.plugins.host_log(&s.engine);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines.iter().all(|l| l.starts_with("moody-host: ")), "{lines:?}");
    assert!(lines[0].contains("callback") && lines[0].contains("frames at 48000 Hz"), "{}", lines[0]);
    // The callback's blocks are those since the last line, as the helpers' are.
    let callbacks = |lines: &[String]| -> u64 {
        lines[0].split(": ").nth(2).and_then(|rest| rest.split(' ').next()).and_then(|n| n.parse().ok()).unwrap()
    };
    assert!(callbacks(&lines) >= 20 && lines[0].contains("µs a block"), "{}", lines[0]);
    assert!(callbacks(&s.plugins.host_log(&s.engine)) < 5, "asked again at once, next to nothing was played since");
    let of = |fx: FxId| format!("helper {}", helper_of(&s, fx).unwrap());
    let line = |fx: FxId| lines.iter().find(|l| l.contains(&of(fx))).unwrap_or_else(|| panic!("{lines:?}"));
    assert!(line(a).contains("“Test Gain”") && line(a).contains("in the device's workgroup"), "{}", line(a));
    for fx in [a, b] {
        let blocks: u64 =
            line(fx).split(": ").nth(2).and_then(|rest| rest.split(' ').next()).and_then(|n| n.parse().ok()).unwrap();
        assert!(blocks >= 20, "{}", line(fx));
        assert!(line(fx).contains("work ") && line(fx).contains("hop ") && line(fx).contains("µs worst"), "{}", line(fx));
    }
    // Without the variable nothing is printed: the counts just stand until asked for.
    assert_eq!(moody_plugins::HOST_LOG_ENV, "MOODY_HOST_LOG");
}
