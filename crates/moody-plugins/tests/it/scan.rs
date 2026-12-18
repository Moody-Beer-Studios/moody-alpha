//! Scanning through the `moody-scan` helper: finding, caching, and surviving bad bundles, CLAP
//! and VST3.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::common::*;
use moody_plugins::{Outcome, PluginFormat, Scan, ScanConfig, ScanReport, load_cache};

fn config(dirs: Vec<PathBuf>, cache: &std::path::Path) -> ScanConfig {
    let mut config = ScanConfig::new(dirs, cache);
    config.helper = env!("CARGO_BIN_EXE_moody-scan").into();
    // `moody-scan` scans what it is given; only a binary serving as its own helper is told to.
    config.helper_args.clear();
    // Long enough that only a bundle that hangs runs into it, however busy the machine
    // (at 3 s the bundle that crashes, or the good one, was now and then said to hang).
    config.timeout = HANGS;
    config
}

/// How the test plug-ins' crash is told: they kill themselves outside Windows (`die`), and
/// abort on it.
const CRASH: &str = if cfg!(windows) { "0xC0000409 (abort)" } else { "signal 9" };

/// How long a bundle may take to load before it is said to hang, in these tests.
const HANGS: Duration = Duration::from_secs(15);

/// Polls as the app would each frame, checking that a poll never waits.
fn poll_to_end(mut scan: Scan) -> ScanReport {
    let deadline = Instant::now() + HANGS * 8;
    loop {
        let start = Instant::now();
        let finished = scan.poll().finished;
        assert!(start.elapsed() < Duration::from_millis(50), "a poll waited");
        if finished {
            return scan.report().unwrap().clone();
        }
        assert!(Instant::now() < deadline, "the scan did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_scan_finds_the_plugin_and_the_second_scan_opens_nothing() {
    let plugins = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    // In a vendor folder, as installers put them.
    std::fs::create_dir(plugins.path().join("Moody")).unwrap();
    let path = bundle(&plugins.path().join("Moody"), "moody-test");

    let first = poll_to_end(Scan::start(config(vec![plugins.path().into()], cache.path())));
    assert_eq!(first.helpers_spawned, 1);
    assert_eq!(first.bundles.len(), 1);
    assert_eq!(first.bundles[0].path, path);
    let ids: Vec<&str> = first.plugins().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        ["moody.test.gain", "moody.test.mono", "moody.test.synth", "moody.test.many"],
        "{:?}",
        first.bundles[0].outcome
    );
    assert_eq!(first.find("moody.test.gain").unwrap().audio_outputs[0].channels, 2);
    assert!(first.find("moody.test.synth").unwrap().is_instrument());

    let second = Scan::start(config(vec![plugins.path().into()], cache.path())).wait();
    assert_eq!(second.helpers_spawned, 0, "everything came from the cache");
    assert_eq!(second.bundles, first.bundles);
    assert_eq!(load_cache(cache.path()).unwrap().bundles, first.bundles);

    // A changed bundle is opened again.
    let binary = if cfg!(target_os = "macos") { path.join("Contents/MacOS/moody-test") } else { path.clone() };
    let file = std::fs::File::options().append(true).open(&binary).unwrap();
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
    drop(file);
    let third = Scan::start(config(vec![plugins.path().into()], cache.path())).wait();
    assert_eq!(third.helpers_spawned, 1);
    assert_eq!(third.plugins().count(), 4);
}

#[test]
fn bundles_that_crash_or_hang_are_marked_bad_and_the_rest_still_scan() {
    let plugins = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let good = bundle(plugins.path(), "moody-test");
    let crash = bundle(plugins.path(), "moody-test-crash");
    let hang = bundle(plugins.path(), "moody-test-hang");
    std::fs::write(plugins.path().join("broken.clap"), b"not a library").unwrap();

    let start = Instant::now();
    let report = poll_to_end(Scan::start(config(vec![plugins.path().into()], cache.path())));
    // The bundle that hangs costs its timeout once, not for ever.
    assert!(start.elapsed() < HANGS * 4);
    assert_eq!(report.helpers_spawned, 4);
    let outcome = |p: &PathBuf| &report.bundles.iter().find(|b| b.path == *p).unwrap().outcome;
    assert!(matches!(outcome(&good), Outcome::Plugins(p) if p.len() == 4), "{:?}", outcome(&good));
    match outcome(&crash) {
        Outcome::Bad(why) => assert!(why.contains("crashed") && why.contains(CRASH), "{why}"),
        other => panic!("{other:?}"),
    }
    match outcome(&hang) {
        Outcome::Bad(why) => assert!(why.contains("did not finish loading within 15 s"), "{why}"),
        other => panic!("{other:?}"),
    }
    match outcome(&plugins.path().join("broken.clap")) {
        Outcome::Bad(why) => assert!(why.contains("cannot load"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(report.bad().count(), 3);

    // Bad bundles are remembered too, so the next start-up does not hang on them again.
    let again = Scan::start(config(vec![plugins.path().into()], cache.path())).wait();
    assert_eq!(again.helpers_spawned, 0);
    assert_eq!(again.bad().count(), 3);
    let mut retry = config(vec![plugins.path().into()], cache.path());
    retry.retry_bad = true;
    retry.timeout = Duration::from_millis(500);
    assert_eq!(Scan::start(retry).wait().helpers_spawned, 3);
}

#[test]
fn the_helper_prints_its_result_as_json() {
    let (_dir, path) = plugins();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_moody-scan")).arg(&path).output().unwrap();
    assert!(out.status.success());
    let outcome: Outcome = serde_json::from_slice(&out.stdout).unwrap();
    assert!(matches!(outcome, Outcome::Plugins(p) if p.len() == 4));
}

#[test]
fn vst3_modules_are_scanned_cached_and_survive_crashes_and_hangs_beside_clap_bundles() {
    let plugins = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    std::fs::create_dir(plugins.path().join("Moody")).unwrap();
    // The scan makes no instance: this one dies if it is asked for any.
    let good = vst3_bundle(&plugins.path().join("Moody"), "moody-test-no-instances");
    let clap = bundle(plugins.path(), "moody-test");
    let crash = vst3_bundle(plugins.path(), "moody-test-crash");
    let hang = vst3_bundle(plugins.path(), "moody-test-hang");
    std::fs::write(plugins.path().join("broken.vst3"), b"not a library").unwrap();

    let start = Instant::now();
    let report = poll_to_end(Scan::start(config(vec![plugins.path().into()], cache.path())));
    // The bundle that hangs costs its timeout once, not for ever.
    assert!(start.elapsed() < HANGS * 4);
    assert_eq!(report.helpers_spawned, 5);
    let outcome = |p: &PathBuf| &report.bundles.iter().find(|b| b.path == *p).unwrap().outcome;
    assert!(matches!(outcome(&good), Outcome::Plugins(p) if p.len() == 4), "{:?}", outcome(&good));
    assert!(matches!(outcome(&clap), Outcome::Plugins(p) if p.len() == 4));
    match outcome(&crash) {
        Outcome::Bad(why) => assert!(why.contains("crashed") && why.contains(CRASH), "{why}"),
        other => panic!("{other:?}"),
    }
    match outcome(&hang) {
        Outcome::Bad(why) => assert!(why.contains("did not finish loading within 15 s"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(report.bad().count(), 3);
    let gain = report.get(PluginFormat::Vst3, crate::common::vst3::GAIN).unwrap();
    assert_eq!((gain.name.as_str(), gain.bundle.as_path()), ("Test Gain", good.as_path()));
    assert!(report.get(PluginFormat::Vst3, crate::common::vst3::SYNTH).unwrap().is_instrument());
    assert_eq!(report.get(PluginFormat::Clap, "moody.test.gain").unwrap().format, PluginFormat::Clap);

    let again = Scan::start(config(vec![plugins.path().into()], cache.path())).wait();
    assert_eq!(again.helpers_spawned, 0, "everything came from the cache");
    assert_eq!(again.bundles, report.bundles);
}

#[test]
fn a_cache_written_before_vst3_reads_as_clap() {
    let cache = tempfile::tempdir().unwrap();
    let old = r#"{"version":1,"bundles":[{"path":"/x.clap","size":1,"modified":2,"outcome":{"plugins":[{"bundle":"/x.clap",
        "id":"com.x","name":"X","vendor":"V","version":"1","description":"","features":[],"audio_inputs":[],
        "audio_outputs":[],"note_inputs":0,"note_outputs":0,"not_an_effect":null}]}}]}"#;
    std::fs::write(cache.path().join("clap-scan.json"), old).unwrap();
    let report = load_cache(cache.path()).unwrap();
    assert_eq!(report.find("com.x").unwrap().format, PluginFormat::Clap);
}
