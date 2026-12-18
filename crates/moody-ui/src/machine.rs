//! What Moody remembers about this machine rather than what the user chose for their
//! work (that is `settings.toml`, see `settings.rs`): the measured round-trip latency of
//! each pair of devices (B-7), the devices chosen, the rate and buffer each output device
//! was last used at, the monitor section (X-8), how playback renders ahead (ARCHITECTURE
//! §7) and the projects opened last (S-12). None of it is in a project.

use moody_engine::{Choice, Listen, StopMode};
use moody_model::{FxKind, FxSlot};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// How far Dim lowers the monitors.
pub(crate) const DIM_DB: f64 = -20.0;

/// The monitor section (X-8): what the master's outputs hear, after the master, as this
/// machine is set. Never in a render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MonitorSection {
    /// The monitor level, apart from the master's fader.
    pub level_db: f64,
    pub dim: bool,
    pub mono: bool,
    /// Left and right the other way round.
    pub swap: bool,
    pub mute: bool,
}

impl Default for MonitorSection {
    fn default() -> Self {
        Self { level_db: 0.0, dim: false, mono: false, swap: false, mute: false }
    }
}

impl MonitorSection {
    /// What the engine applies.
    pub fn listen(&self) -> Listen {
        let dim = if self.dim { moody_dsp::db_to_gain(DIM_DB) } else { 1.0 };
        let level = if self.level_db <= crate::mixer::FLOOR_DB { 0.0 } else { moody_dsp::db_to_gain(self.level_db) };
        Listen { gain: if self.mute { 0.0 } else { level * dim }, mono: self.mono, swap: self.swap }
    }
}

pub(crate) struct Machine {
    path: PathBuf,
    /// Seconds, by device pair (see `pair`).
    round_trips: Map<String, Value>,
    pub devices: Choice,
    /// The rate and buffer each output device was last chosen at, by its name.
    per_device: Map<String, Value>,
    pub monitor: MonitorSection,
    /// The monitor fx (X-8): Moody's own only.
    pub monitor_fx: Vec<FxSlot>,
    /// How far ahead the tracks nothing live reaches are rendered, ms (0 off), or the
    /// engine's own; and what a stop does to them. A machine's: what it keeps up with.
    pub render_ahead: Option<u32>,
    pub stop_mode: StopMode,
    /// Project folders, the last opened first (S-12).
    recent: Vec<PathBuf>,
    /// Who writes comments on this computer (O-1): made once, so that a name can change.
    author: Option<String>,
}

/// How many projects the recent list keeps.
const RECENT: usize = 40;

/// The name a pair of devices is remembered under. The rates are part of it: a device's
/// latency in seconds is not the same at every rate.
pub(crate) fn pair(output: &str, out_rate: u32, input: &str, in_rate: u32) -> String {
    format!("{output} @ {out_rate} -> {input} @ {in_rate}")
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_string)
}

fn whole(v: &Value, key: &str) -> Option<u32> {
    v.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

impl Machine {
    /// Reads the file at `path`. A missing or unreadable one gives an empty record, and
    /// whatever in it cannot be read is left as if it were not there.
    pub fn load(path: &Path) -> Self {
        let read = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let read = read.unwrap_or(Value::Null);
        let object = |key: &str| read.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
        let devices = read.get("devices").map_or_else(Choice::default, |d| Choice {
            output: text(d, "output"),
            input: text(d, "input"),
            rate: whole(d, "rate"),
            buffer: whole(d, "buffer"),
        });
        let m = read.get("monitor").cloned().unwrap_or(Value::Null);
        let flag = |key: &str| m.get(key).and_then(Value::as_bool).unwrap_or(false);
        let level = m.get("level_db").and_then(Value::as_f64).filter(|db| db.is_finite()).unwrap_or(0.0);
        let monitor = MonitorSection {
            level_db: level.clamp(crate::mixer::FLOOR_DB, crate::mixer::TOP_DB),
            dim: flag("dim"),
            mono: flag("mono"),
            swap: flag("swap"),
            mute: flag("mute"),
        };
        let monitor_fx: Vec<FxSlot> =
            read.get("monitor_fx").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
        // A plug-in written there by hand is not hosted on the monitors.
        let monitor_fx = monitor_fx.into_iter().filter(|s| matches!(s.kind, FxKind::Builtin { .. })).collect();
        let playback = read.get("playback").cloned().unwrap_or(Value::Null);
        let render_ahead = whole(&playback, "render_ahead_ms").filter(|ms| *ms <= 1_000);
        let stop_mode = match text(&playback, "stop").as_deref() {
            Some("ring_out") => StopMode::RingOut,
            _ => StopMode::Instant,
        };
        let recent = read.get("recent_projects").and_then(Value::as_array).cloned().unwrap_or_default();
        let recent = recent.iter().filter_map(Value::as_str).map(PathBuf::from).take(RECENT).collect();
        Self {
            path: path.to_path_buf(),
            round_trips: object("round_trips"),
            devices,
            per_device: object("per_device"),
            monitor,
            monitor_fx,
            render_ahead,
            stop_mode,
            recent,
            author: text(&read, "comment_author"),
        }
    }

    /// The id comments written here carry; made and written down the first time.
    pub fn author(&mut self) -> moody_model::AuthorId {
        if let Some(id) = self.author.as_deref().and_then(|a| a.parse().ok()) {
            return id;
        }
        let id = moody_model::AuthorId::new();
        self.author = Some(id.to_string());
        // Unwritten, it lasts this run, and the comments of this run keep one author.
        let _ = self.save();
        id
    }

    pub fn round_trip(&self, pair: &str) -> Option<f64> {
        self.round_trips.get(pair)?.as_f64()
    }

    /// Remembers a measurement and writes the file.
    pub fn set_round_trip(&mut self, pair: &str, secs: f64) -> Result<(), String> {
        self.round_trips.insert(pair.to_string(), json!(secs));
        self.save()
    }

    /// The rate and buffer `device` was last chosen at.
    pub fn device_settings(&self, device: &str) -> (Option<u32>, Option<u32>) {
        let Some(d) = self.per_device.get(device) else { return (None, None) };
        (whole(d, "rate"), whole(d, "buffer"))
    }

    /// Remembers the devices chosen, and the rate and buffer of the output among them
    /// under `device`, the output device they go with; writes the file.
    pub fn set_devices(&mut self, devices: Choice, device: Option<&str>) -> Result<(), String> {
        if let Some(device) = device {
            self.per_device.insert(device.to_string(), json!({ "rate": devices.rate, "buffer": devices.buffer }));
        }
        self.devices = devices;
        self.save()
    }

    pub fn set_monitor(&mut self, monitor: MonitorSection) -> Result<(), String> {
        self.monitor = monitor;
        self.save()
    }

    pub fn set_monitor_fx(&mut self, fx: Vec<FxSlot>) -> Result<(), String> {
        self.monitor_fx = fx;
        self.save()
    }

    /// Remembers how playback renders ahead; writes the file.
    pub fn set_playback(&mut self, render_ahead: Option<u32>, stop_mode: StopMode) -> Result<(), String> {
        (self.render_ahead, self.stop_mode) = (render_ahead, stop_mode);
        self.save()
    }

    /// The project folders opened last, the latest first, as far as they are still there.
    pub fn recent(&self) -> Vec<PathBuf> {
        self.recent.iter().filter(|dir| moody_core::Store::is_project(dir)).cloned().collect()
    }

    /// The project folder opened last, whether or not it is still there.
    pub fn last_opened(&self) -> Option<&Path> {
        self.recent.first().map(PathBuf::as_path)
    }

    /// Puts `dir` first among the recent projects; writes the file.
    pub fn opened(&mut self, dir: &Path) -> Result<(), String> {
        self.moved(dir, dir)
    }

    /// The project that was at `from` is at `to` now, and is the latest; writes the file.
    pub fn moved(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.recent.retain(|dir| dir != from && dir != to);
        self.recent.insert(0, to.to_path_buf());
        self.recent.truncate(RECENT);
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("{}: {e}", self.path.display());
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let (d, m) = (&self.devices, &self.monitor);
        let whole = json!({
            "round_trips": self.round_trips,
            "devices": { "output": d.output, "input": d.input, "rate": d.rate, "buffer": d.buffer },
            "per_device": self.per_device,
            "monitor": { "level_db": m.level_db, "dim": m.dim, "mono": m.mono, "swap": m.swap, "mute": m.mute },
            "monitor_fx": self.monitor_fx,
            "playback": {
                "render_ahead_ms": self.render_ahead,
                "stop": if self.stop_mode == StopMode::RingOut { "ring_out" } else { "at_once" },
            },
            "recent_projects": self.recent,
            "comment_author": self.author,
        });
        let text = serde_json::to_string_pretty(&whole).unwrap_or_default();
        std::fs::write(&self.path, text + "\n").map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("moody-machine-{}-{name}", std::process::id())).join("deep").join("settings.json")
    }

    #[test]
    fn measurements_are_kept_per_device_pair_across_runs() {
        let path = file("pairs");
        let helix = pair("Helix", 48_000, "Helix", 48_000);
        let mut machine = Machine::load(&path);
        assert_eq!(machine.round_trip(&helix), None);
        machine.set_round_trip(&helix, 0.004354).unwrap();
        let again = Machine::load(&path);
        assert_eq!(again.round_trip(&helix), Some(0.004354));
        assert_eq!(again.round_trip(&pair("Helix", 44_100, "Helix", 44_100)), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn the_devices_each_device_s_rate_the_monitor_section_and_rendering_ahead_are_kept_across_runs() {
        let path = file("devices");
        let mut machine = Machine::load(&path);
        assert_eq!((machine.devices.clone(), machine.monitor), (Choice::default(), MonitorSection::default()));
        machine.set_round_trip("a", 0.01).unwrap();
        let helix = Choice { output: Some("Helix".into()), input: Some("Helix".into()), rate: Some(96_000), buffer: Some(128) };
        machine.set_devices(helix.clone(), Some("Helix")).unwrap();
        machine.set_devices(Choice { output: Some("Speakers".into()), ..Choice::default() }, Some("Speakers")).unwrap();
        let monitor = MonitorSection { level_db: -6.0, dim: true, mono: false, swap: true, mute: false };
        machine.set_monitor(monitor).unwrap();
        let eq = FxSlot::new(FxKind::Builtin { name: "eq".into(), params: [("gain_2".to_string(), -3.0)].into() });
        let plugin = FxSlot::new(FxKind::plugin(moody_model::PluginFormat::Clap, "com.x", "X"));
        machine.set_monitor_fx(vec![eq.clone(), plugin]).unwrap();
        assert_eq!((machine.render_ahead, machine.stop_mode), (None, StopMode::Instant), "the engine's own");
        machine.set_playback(Some(100), StopMode::RingOut).unwrap();
        let again = Machine::load(&path);
        assert_eq!((again.render_ahead, again.stop_mode), (Some(100), StopMode::RingOut));
        assert_eq!(again.monitor_fx, [eq], "Moody's own only");
        assert_eq!(again.devices.output.as_deref(), Some("Speakers"));
        assert_eq!(again.device_settings("Helix"), (Some(96_000), Some(128)));
        assert_eq!(again.device_settings("Speakers"), (None, None));
        assert_eq!((again.monitor, again.round_trip("a")), (monitor, Some(0.01)));
        assert!((monitor.listen().gain - 0.0501).abs() < 1e-4, "−6 dB and dimmed by 20 dB");
        assert_eq!(MonitorSection { mute: true, ..monitor }.listen().gain, 0.0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn recent_projects_come_latest_first_once_each_and_only_while_they_are_there() {
        let path = file("recent");
        let dir = path.parent().unwrap().to_path_buf();
        let project = |name: &str| {
            let store = moody_core::Store::create(&dir.join(name)).unwrap();
            store.save(&moody_model::Project::new()).unwrap();
            store.dir().to_path_buf()
        };
        let (a, b, gone) = (project("A"), project("B"), project("Gone"));
        let mut machine = Machine::load(&path);
        for opened in [&a, &gone, &b, &a] {
            machine.opened(opened).unwrap();
        }
        let moved = dir.join("A moved");
        std::fs::rename(&a, &moved).unwrap();
        machine.moved(&a, &moved).unwrap();
        std::fs::remove_dir_all(&gone).unwrap();
        assert_eq!(Machine::load(&path).recent(), [moved, b]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
