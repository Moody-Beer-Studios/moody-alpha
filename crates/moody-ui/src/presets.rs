//! Track presets (DESIGN §6) as the window has them: a file each in `track-presets/` in the
//! config folder, read again whenever one is saved, added or removed, and given to the
//! session, whose actions make tracks of them. The window saves and removes them.

use crate::app::App;
use crate::palette::Choice;
use moody_model::TrackPreset;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Default)]
pub(crate) struct TrackPresetFiles {
    /// By name, each with its file.
    list: Vec<(PathBuf, TrackPreset)>,
    pub problems: Vec<String>,
    /// The files and when each was last changed, as of the last look, and when that was.
    seen: Vec<(PathBuf, Option<SystemTime>)>,
    checked: f64,
}

/// The presets of `dir` by name, and what could not be read: "track-presets/<file>: why".
fn load(dir: &Path) -> (Vec<(PathBuf, TrackPreset)>, Vec<String>) {
    let (mut list, mut problems) = (Vec::new(), Vec::new());
    for path in files(dir) {
        let file = format!("track-presets/{}", path.file_name().and_then(|n| n.to_str()).unwrap_or_default());
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| TrackPreset::from_json(&text)) {
            Ok(preset) if list.iter().any(|(_, p): &(PathBuf, TrackPreset)| p.name == preset.name) => {
                problems.push(format!("{file}: another file has a preset called \"{}\"", preset.name))
            }
            Ok(preset) => list.push((path, preset)),
            Err(why) => problems.push(format!("{file}: {why}")),
        }
    }
    list.sort_by_key(|(_, p)| p.name.to_lowercase());
    (list, problems)
}

/// The `.json` files of `dir`, by name.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    out.sort();
    out
}

fn stamps(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    files(dir).into_iter().map(|p| (p.clone(), std::fs::metadata(&p).and_then(|m| m.modified()).ok())).collect()
}

/// A file name for a preset's name: what no file system takes becomes a dash.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    format!("{}.json", safe.trim_start_matches('.'))
}

impl App {
    pub(crate) fn track_presets_dir(&self) -> PathBuf {
        self.config_dir().join("track-presets")
    }

    /// Reads the presets, again or for the first time, and tells the session.
    pub(crate) fn load_track_presets(&mut self) {
        let dir = self.track_presets_dir();
        self.track_presets.seen = stamps(&dir);
        let (list, problems) = load(&dir);
        self.session.set_track_presets(list.iter().map(|(_, p)| p.clone()).collect());
        self.track_presets.list = list;
        self.track_presets.problems = problems;
    }

    /// A preset saved, added or taken away outside the window is there at once.
    pub(crate) fn watch_track_presets(&mut self, now: f64) {
        if (now - self.track_presets.checked).abs() >= 0.5 {
            self.track_presets.checked = now;
            if stamps(&self.track_presets_dir()) != self.track_presets.seen {
                self.load_track_presets();
            }
        }
    }

    /// The presets there are, by name.
    pub fn track_presets(&self) -> Vec<&TrackPreset> {
        self.track_presets.list.iter().map(|(_, p)| p).collect()
    }

    /// What in the preset files could not be used: "track-presets/<file>: why".
    pub fn track_preset_problems(&self) -> &[String] {
        &self.track_presets.problems
    }

    pub(crate) fn track_preset_command(&mut self, id: &str, args: &Value) {
        let name = args["name"].as_str().or_else(|| args["preset"].as_str()).unwrap_or_default().trim().to_string();
        self.message = match id {
            "track.save_preset" => self.save_track_preset(&name),
            _ => self.remove_track_preset(&name),
        }
        .unwrap_or_else(|e| e);
    }

    /// Keeps the set-up of the first selected track as the preset `name`, in place of one
    /// of that name.
    fn save_track_preset(&mut self, name: &str) -> Result<String, String> {
        if name.is_empty() {
            return Err("a track preset needs a name".into());
        }
        let project = self.session.project();
        let selected = &self.session.view().selection.tracks;
        let flat = project.tracks_flat();
        let Some(track) = flat.iter().map(|(t, _)| t.id).find(|id| selected.contains(id)) else {
            return Err("select the track whose set-up to keep".into());
        };
        // What the plug-ins hold now, not what they were opened with.
        self.store_plugin_states();
        let project = self.session.project();
        let preset = TrackPreset::of(name, project.track(track).expect("a selected track exists"), project);
        let old = self.track_presets.list.iter().find(|(_, p)| p.name == name).map(|(path, _)| path.clone());
        let dir = self.track_presets_dir();
        let path = old.clone().unwrap_or_else(|| dir.join(file_name(name)));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            // Written beside it and moved over it, so that a failed write leaves the old one.
            let part = path.with_extension("json.part");
            std::fs::write(&part, preset.to_json())?;
            std::fs::rename(&part, &path)
        };
        write().map_err(|e| format!("the track preset \"{name}\" could not be saved: {e}"))?;
        self.load_track_presets();
        Ok(match old {
            Some(_) => format!("track preset “{name}” replaced"),
            None => format!("track preset “{name}” saved"),
        })
    }

    fn remove_track_preset(&mut self, name: &str) -> Result<String, String> {
        let Some((path, _)) = self.track_presets.list.iter().find(|(_, p)| p.name == name) else {
            return Err(format!("there is no track preset called \"{name}\""));
        };
        std::fs::remove_file(path).map_err(|e| format!("the track preset \"{name}\" could not be removed: {e}"))?;
        self.load_track_presets();
        Ok(format!("track preset “{name}” removed"))
    }

    /// The presets to choose from, each with its fx beside it.
    pub(crate) fn track_preset_choices(&self) -> Vec<Choice> {
        let choice = |p: &TrackPreset| {
            let slot = |f: &moody_model::PresetFx| moody_model::FxSlot::new(f.kind.clone());
            let fx: Vec<String> = p.fx.iter().map(|f| crate::mixer::slot_title(&slot(f))).collect();
            let note = if fx.is_empty() { "no fx".to_string() } else { fx.join(" · ") };
            Choice { title: p.name.clone(), note, value: p.name.clone() }
        };
        self.track_presets.list.iter().map(|(_, p)| choice(p)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_no_file_system_takes_becomes_a_file_name() {
        assert_eq!(file_name("Amp: lead/clean"), "Amp- lead-clean.json");
        assert_eq!(file_name(".hidden"), "hidden.json");
    }
}
