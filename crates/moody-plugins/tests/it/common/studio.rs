//! A project with the test plug-in installed, an engine on the simulated device and the
//! plug-in host between them, driven the way the window drives them each frame.

use super::*;
use moody_core::Session;
use moody_engine::{Audio, Drive, Engine, Media, sim};
use moody_model::*;
use moody_plugins::{Hosting, Plugins, ScanConfig};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

pub const RATE: u32 = sim::RATE;
pub const GAIN_ID: &str = "clap:moody.test.gain";

/// The test gain in one format: what `fx.add` calls it, and how its gain parameter's value
/// is told from the gain it makes (CLAP's is the gain; VST3's a quarter of it).
#[derive(Debug, Clone, Copy)]
pub struct Gain {
    pub key: &'static str,
    pub format: PluginFormat,
    per_gain: f64,
}

pub const CLAP: Gain = Gain { key: GAIN_ID, format: PluginFormat::Clap, per_gain: 1.0 };
pub const VST3: Gain = Gain { key: super::vst3::GAIN_KEY, format: PluginFormat::Vst3, per_gain: 0.25 };

impl Gain {
    /// The parameter's value that makes `gain`.
    pub fn value(&self, gain: f64) -> f64 {
        gain * self.per_gain
    }
}

pub struct Studio {
    pub plugins: Plugins,
    pub session: Session,
    pub engine: Engine,
    pub media: Media,
    /// A second of white noise; and of a constant 1.
    pub noise: SourceId,
    pub dc: SourceId,
    synced: Option<u64>,
    pub messages: Vec<String>,
    pub dirs: Vec<tempfile::TempDir>,
    /// Last, so that the plug-ins are let go of before it asks how the host behaved.
    pub plugin_dir: Bundles,
}

/// A second of something that never repeats, so that anything out of line shows.
fn noise() -> Vec<f32> {
    let mut x = 0x2545_f491_u32;
    (0..RATE)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32) * 2.0 - 1.0
        })
        .collect()
}

/// A scan of `dir` alone, cached in `cache`, through this package's helper.
pub fn config(dir: PathBuf, cache: PathBuf) -> ScanConfig {
    let mut config = ScanConfig::new(vec![dir], cache);
    config.helper = env!("CARGO_BIN_EXE_moody-scan").into();
    config.helper_args.clear();
    // No bundle here hangs: the timeout is only for a machine too busy to load one.
    config.timeout = Duration::from_secs(60);
    config
}

/// Both test plug-ins in their slow mode, which takes `SLOW_MS` over loading the library and
/// over making each instance, in a directory of their own. Their plug-ins are the same.
pub fn slow() -> Bundles {
    let dir = Bundles::new();
    bundle(dir.path(), "moody-slow");
    vst3_bundle(dir.path(), "moody-slow");
    dir
}

/// Both test plug-ins, CLAP and VST3, in a directory of their own.
pub fn both() -> Bundles {
    let (dir, _) = plugins();
    vst3_bundle(dir.path(), "moody-test");
    dir
}

impl Studio {
    /// Both test plug-ins installed, their scan done, and an empty project with its sources.
    pub fn new() -> Studio {
        Studio::with(both(), Session::new(Project::new()))
    }

    /// As `new`, with `session` as the project, its plug-ins loaded. The plug-ins live in
    /// `plugin_dir`.
    pub fn with(plugin_dir: Bundles, session: Session) -> Studio {
        let mut studio = Studio::opening(plugin_dir, session);
        studio.loaded();
        studio
    }

    /// Lets go of everything but the plug-ins' directory, which is handed back: a test
    /// that asks a bundle what it was told after the studio has gone keeps it.
    pub fn close(self) -> Bundles {
        let Studio { plugin_dir, .. } = self;
        plugin_dir
    }

    /// As `with`, after the first frame, while the project's plug-ins load.
    pub fn opening(plugin_dir: Bundles, session: Session) -> Studio {
        Studio::opening_in(plugin_dir, session, Hosting::InProcess)
    }

    /// As `opening`, with the plug-ins hosted as `hosting` says from the first on.
    pub fn opening_in(plugin_dir: Bundles, session: Session, hosting: Hosting) -> Studio {
        let cache = tempfile::tempdir().unwrap();
        let mut plugins = Plugins::new(config(plugin_dir.path().into(), cache.path().into()));
        plugins.set_hosting(hosting);
        plugins.wait_for_scan();
        let mut engine = Engine::simulated(Drive::Stepped);
        engine.set_fx_factory(plugins.factory());
        engine.open().unwrap();
        let mut studio = Studio {
            plugins,
            session,
            engine,
            media: Media::new(),
            noise: SourceId::new(),
            dc: SourceId::new(),
            synced: None,
            messages: Vec::new(),
            dirs: vec![cache],
            plugin_dir,
        };
        studio.add_sources();
        studio.frame();
        studio
    }

    /// The sources go in by hand, as in a session that opened a project holding them.
    fn add_sources(&mut self) {
        let have: Vec<SourceId> = self.session.project().sources.iter().map(|s| s.id).collect();
        let found = |name: &str| self.session.project().sources.iter().find(|s| s.path == name).map(|s| s.id);
        if let (Some(noise), Some(dc)) = (found("noise"), found("dc")) {
            (self.noise, self.dc) = (noise, dc);
        }
        for (id, name, samples) in [(self.noise, "noise", noise()), (self.dc, "dc", vec![1.0; RATE as usize])] {
            self.media.insert(id, Audio::new(RATE, vec![samples]));
            if !have.contains(&id) {
                let source = Source { id, path: name.into(), hash: String::new(), rate: RATE, channels: 1, frames: RATE as u64 };
                self.session.edit("Add source", |t| t.apply(Op::AddSource(source))).unwrap();
            }
        }
    }

    /// What the window does each frame: engine first, then the plug-ins, then the project
    /// to the engine when it changed.
    pub fn frame(&mut self) {
        self.engine.tick();
        let messages = self.plugins.tick(&mut self.session, &mut self.engine);
        self.messages.extend(messages);
        if self.synced != Some(self.session.revision()) {
            self.engine.set_project(self.session.project(), &self.media);
            self.synced = Some(self.session.revision());
        }
    }

    /// Plays (or idles, when stopped) `secs` on the device and runs a frame.
    pub fn wait(&mut self, secs: f64) -> Vec<f32> {
        let heard = self.engine.advance_heard(secs);
        self.frame();
        heard
    }

    /// Runs an action as the window does (plug-in states into the document first), and waits
    /// for the plug-ins it has the engine load.
    pub fn act(&mut self, id: &str, args: Value) {
        self.act_now(id, args);
        self.loaded();
    }

    /// As `act`, without waiting for plug-ins to load: the frame the window runs.
    pub fn act_now(&mut self, id: &str, args: Value) {
        self.plugins.store_states(&mut self.session);
        self.session.run(id, args).unwrap_or_else(|e| panic!("{id}: {e}"));
        self.frame();
    }

    /// Waits for the plug-ins being loaded, and runs the frame that puts them in the engine.
    pub fn loaded(&mut self) {
        self.plugins.wait_for_loads();
        self.frame();
    }

    /// A track playing `source` for a second, selected alone.
    pub fn track(&mut self, source: SourceId, change: impl FnOnce(&mut TrackProps)) -> TrackId {
        let mut track = Track::new("Track");
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let index = self.session.project().tracks.len();
        self.session
            .edit("Add track", |t| {
                t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index }, track })?;
                t.apply(Op::InsertItem { lane, item: Item::new(source, 0.0, 1.0, 0.0) })
            })
            .unwrap();
        self.session.view_mut().selection.tracks = [id].into();
        self.frame();
        id
    }

    /// Adds the CLAP test gain to `track` and returns its slot's id.
    pub fn add_gain(&mut self, track: TrackId) -> FxId {
        self.add(track, CLAP)
    }

    /// Adds the test gain of a format to `track` and returns its slot's id.
    pub fn add(&mut self, track: TrackId, gain: Gain) -> FxId {
        self.act("fx.add", json!({ "kind": gain.key, "track": track.to_string() }));
        self.fx(track).last().unwrap().id
    }

    pub fn fx(&self, track: TrackId) -> Vec<FxSlot> {
        self.session.project().track(track).unwrap().props.fx.clone()
    }

    pub fn value(&self, fx: FxId, param: u32) -> Option<f64> {
        self.plugins.param_value(fx, param)
    }

    /// The left channel of an offline render of the first second.
    pub fn render(&self) -> Vec<f32> {
        let out = self.plugins.render(self.session.project(), &self.media, RATE as f64, 0.0, 1.0);
        out.iter().step_by(2).copied().collect()
    }
}

/// The left channel of interleaved stereo.
pub fn left(heard: &[f32]) -> Vec<f32> {
    heard.iter().step_by(2).copied().collect()
}
