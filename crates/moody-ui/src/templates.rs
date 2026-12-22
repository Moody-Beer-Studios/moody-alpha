//! Templates (`#templates` on the design page): projects kept in `Templates/` beside the
//! ideas, to start others from. *Save as template…* keeps the set-up, and the song and the
//! items as ticked; *New project* starts from one with the song and the tracks ticked;
//! *Import tracks…* brings tracks, and a song, from a template or a recent project into
//! the one open. What is done to the projects themselves is `moody_core::templates`.

use crate::app::App;
use crate::commands::Entry;
use crate::palette::Choice;
use crate::ticks::Tick;
use moody_core::templates::{self as core, drop_items, drop_song, drop_unused_sources, has_song, item_count, keep_tracks};
use moody_core::{Store, new_idea_dir};
use moody_model::{Project, Track, TrackId};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const NEW: &str = "project.new";
pub(crate) const SAVE: &str = "project.save_template";
pub(crate) const OPEN: &str = "project.open_template";
pub(crate) const REMOVE: &str = "project.remove_template";
pub(crate) const REVEAL: &str = "project.reveal_templates";
pub(crate) const IMPORT: &str = "track.import";
/// The setting naming the template a start without a project begins from.
pub(crate) const START_TEMPLATE: &str = "setting.start_template";
/// How that setting left empty is shown: the templates are asked for.
pub(crate) const ASK_WHICH: &str = "Ask which";

/// What *New project* offers before the templates: an empty idea, as without any.
const EMPTY: &str = "-";

/// The name alone, asked for first when saving.
const NAME_ONLY: &[moody_core::Param] = &[moody_core::Param::text("name", "What the template is called", None)];

/// The text of argument `name`, trimmed.
fn text<'a>(args: &'a Value, name: &str) -> &'a str {
    args[name].as_str().unwrap_or_default().trim()
}

/// Yes or no, when it is given: a tick gives a bool, a typed field a word.
fn yes(args: &Value, name: &str) -> Option<bool> {
    match &args[name] {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_lowercase().as_str() {
            "yes" | "y" | "true" | "on" | "1" => Some(true),
            "no" | "n" | "false" | "off" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// What a track is, beside its name in a list to tick.
fn kind(track: &Track, fed: &HashSet<TrackId>) -> String {
    if !track.children.is_empty() {
        "folder".into()
    } else if track.is_click() {
        "click".into()
    } else if track.takes_midi() {
        "MIDI".into()
    } else if let Some(input) = track.props.input.filter(|_| !track.props.no_input) {
        match input.count {
            1 => format!("audio · in {}", input.first),
            n => format!("audio · in {}–{}", input.first, input.first + n - 1),
        }
    } else if fed.contains(&track.id) {
        "bus".into()
    } else {
        "audio".into()
    }
}

/// A name made fit to be a folder's.
fn folder_name(name: &str) -> String {
    name.trim().chars().map(|c| if c.is_control() || "/\\:".contains(c) { '-' } else { c }).collect()
}

/// A file in `dir` named as `file` is, with a number added when that is taken.
fn free_name(dir: &Path, file: &Path) -> PathBuf {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "sound.wav".into());
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_string(), format!(".{ext}")),
        None => (name.clone(), String::new()),
    };
    (1..)
        .map(|n| if n == 1 { dir.join(&name) } else { dir.join(format!("{stem} ({n}){ext}")) })
        .find(|p| !p.exists())
        .unwrap_or_default()
}

impl App {
    /// Where templates are kept: `Templates/` beside the ideas.
    pub fn templates_dir(&self) -> PathBuf {
        self.ideas_dir.parent().map_or_else(|| self.ideas_dir.join("Templates"), |p| p.join("Templates"))
    }

    /// The templates there are, by name, the one changed last first.
    pub fn templates(&self) -> Vec<(String, PathBuf)> {
        let Ok(dirs) = fs::read_dir(self.templates_dir()) else { return Vec::new() };
        let mut found: Vec<(std::time::SystemTime, String, PathBuf)> = dirs
            .flatten()
            .map(|e| e.path())
            .filter(|dir| dir.is_dir() && Store::is_project(dir))
            .map(|dir| {
                let when = fs::metadata(&dir).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                (when, name, dir)
            })
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, name, dir)| (name, dir)).collect()
    }

    /// The templates as the palette offers them, what each holds beside it.
    fn template_choices(&self) -> Vec<Choice> {
        let line = |dir: &Path| {
            let Ok((_, p)) = Store::open(dir) else { return "cannot be read".to_string() };
            let mut said = vec![format!("{} tracks", core::track_count(&p))];
            match has_song(&p) {
                true => said.push(core::song_summary(&p)),
                false => said.push("no song".into()),
            }
            if item_count(&p) > 0 {
                said.push("with items".into());
            }
            said.join(" · ")
        };
        self.templates().into_iter().map(|(name, dir)| Choice::new(name, dir.to_string_lossy()).noted(&line(&dir))).collect()
    }

    /// The template or project at `from`: a template by its name, or a project's folder.
    fn template_at(&mut self, from: &str) -> Option<(Store, Project)> {
        let named = self.templates().into_iter().find(|(name, _)| name.eq_ignore_ascii_case(from)).map(|(_, dir)| dir);
        let dir = named.unwrap_or_else(|| PathBuf::from(from));
        match Store::open(&dir) {
            Ok(opened) => Some(opened),
            Err(e) => {
                self.message = format!("{from}: {e}");
                None
            }
        }
    }

    /// The rows to tick for the tracks of `project`, each with its colour and what it is.
    fn track_ticks(&self, project: &Project, on: bool) -> Vec<Tick> {
        // A bus is a track that others send to.
        let fed: HashSet<TrackId> = project.all_tracks().iter().flat_map(|t| t.props.sends.iter().map(|s| s.to)).collect();
        let flat = project.tracks_flat();
        let rows = flat.iter().copied().enumerate().map(|(n, (track, depth))| {
            let mut tick =
                Tick::member(track.props.name.clone(), track.id.to_string(), depth).noted(kind(track, &fed)).ticked(on);
            let [r, g, b] = self.theme.track_colour(&flat, n);
            tick.colour = Some(eframe::egui::Color32::from_rgb(r, g, b));
            tick
        });
        let mut rows: Vec<Tick> = rows.collect();
        if let Some(first) = rows.first_mut() {
            first.apart = true;
        }
        rows
    }

    /// The tracks named in `tracks`: ids by commas, "-" for none.
    fn chosen_tracks(tracks: &str) -> HashSet<TrackId> {
        tracks.split(',').filter_map(|id| id.trim().parse().ok()).collect()
    }

    /// `project.new`: an empty idea, or with templates there, one started from the template
    /// chosen with the song and the tracks ticked.
    pub(crate) fn new_project_command(&mut self, args: &Value) {
        let template = text(args, "template");
        if template == EMPTY || (template.is_empty() && self.templates().is_empty()) {
            return self.new_project();
        }
        if template.is_empty() {
            let mut choices = vec![Choice::new("Empty", EMPTY).noted("a new idea, as without templates")];
            choices.extend(self.template_choices());
            return self.ask_choice(NEW, json!({}), "template", choices, "Start from".into());
        }
        let Some((store, mut project)) = self.template_at(template) else { return };
        let name = store.name();
        let tracks = text(args, "tracks");
        if tracks.is_empty() {
            let mut rows = Vec::new();
            if has_song(&project) {
                rows.push(Tick::arg("The song", "song", "the song", true).noted(core::song_summary(&project)));
            }
            rows.extend(self.track_ticks(&project, true));
            return self.ask_ticks(NEW, json!({ "template": name }), "tracks", rows, "Start with".into(), "tracks");
        }
        let all = core::track_count(&project);
        if tracks != "all" {
            keep_tracks(&mut project, &Self::chosen_tracks(tracks));
        }
        let song = yes(args, "song").unwrap_or(true) && has_song(&project);
        if !song {
            drop_song(&mut project);
        }
        drop_unused_sources(&mut project);
        if !self.put_away() {
            return;
        }
        let kept = core::track_count(&project);
        let copy = store.copy_to(&new_idea_dir(&self.ideas_dir), &project);
        if let Ok((copy, _)) = &copy {
            // A template's conversations are not the new song's.
            let _ = fs::remove_file(copy.dir().join("comments.jsonl"));
        }
        self.open_copied(copy, "Started");
        if !self.message.starts_with("cannot") {
            let song = if song { "its song" } else { "no song" };
            self.message = format!("A new idea from “{name}”: {kept} of {all} tracks, {song}");
        }
    }

    /// `project.save_template`: the project as a template, under `name`, keeping the song and
    /// the items as asked. A name that is taken is asked about once more.
    pub(crate) fn save_template_command(&mut self, args: &Value) {
        let name = folder_name(text(args, "name"));
        if name.is_empty() {
            let entry = Entry { id: SAVE, title: "Save as template", also: "", params: NAME_ONLY, enabled: true, via: None };
            return self.run_or_ask(entry, json!({}));
        }
        let project = self.session.project();
        let (Some(song), Some(items)) = (yes(args, "song"), yes(args, "items")) else {
            let items_here = item_count(project);
            let mut rows = vec![
                Tick {
                    title: "Tracks, fx and routing".into(),
                    note: "always kept".into(),
                    on: true,
                    fixed: true,
                    ..Default::default()
                },
                Tick::arg("The song", "song", "the song", has_song(project)).noted(match has_song(project) {
                    true => core::song_summary(project),
                    false => "none: a new project's 120 bpm, 4/4".into(),
                }),
            ];
            if items_here > 0 {
                rows.push(Tick::arg("Items", "items", "items", false).noted(format!("{items_here}, with their recordings")));
            } else {
                rows.push(Tick::arg("Items", "items", "items", false).noted("there are none"));
            }
            let question = format!("What “{name}” keeps");
            return self.ask_ticks(SAVE, json!({ "name": name }), "", rows, question, "");
        };
        // The Mac's disks ignore case: a name that differs only in case is the same folder.
        let taken = self.templates().into_iter().find(|(n, _)| n.to_lowercase() == name.to_lowercase()).map(|(_, dir)| dir);
        let dir = self.templates_dir().join(&name);
        if taken.is_some() && yes(args, "replace") != Some(true) {
            let given = json!({ "name": name, "song": song, "items": items });
            let choices = vec![Choice::new("Replace", "yes").noted("the template as it is now; Esc keeps it")];
            return self.ask_choice(SAVE, given, "replace", choices, format!("“{name}” is a template already"));
        }
        if let Some(why) = self.read_only() {
            return self.message = why;
        }
        self.write();
        let mut project = self.session.project().clone();
        if !items {
            drop_items(&mut project);
        }
        if !song {
            drop_song(&mut project);
        }
        drop_unused_sources(&mut project);
        if let Some(old) = taken
            && let Err(e) = fs::remove_dir_all(&old)
        {
            return self.message = format!("cannot replace the template: {e}");
        }
        let saved = match self.store().cloned() {
            Some(store) => store.copy_to(&dir, &project).map(|(copy, _)| copy),
            None => Store::create(&dir).and_then(|copy| copy.save(&project).map(|()| copy)),
        };
        match saved {
            Ok(copy) => {
                let _ = fs::remove_file(copy.dir().join("comments.jsonl"));
                let tracks = core::track_count(&project);
                let song = if song { "the song" } else { "no song" };
                let items = if items { "its items" } else { "no items" };
                self.message = format!("Saved as the template “{name}”: {tracks} tracks, {song}, {items}");
            }
            Err(e) => self.message = format!("cannot save the template: {e}"),
        }
    }

    /// `project.open_template`: the template, opened as a project to change it.
    pub(crate) fn open_template_command(&mut self, args: &Value) {
        let name = text(args, "name");
        let Some((_, dir)) = self.templates().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) else {
            return self.message = match self.templates().is_empty() {
                true => "there are no templates yet: Save as template… makes one".into(),
                false => format!("there is no template “{name}”"),
            };
        };
        self.open_project(&dir);
    }

    /// `project.remove_template`: its folder to the Trash, where there is one to put it in.
    pub(crate) fn remove_template_command(&mut self, args: &Value) {
        let name = text(args, "name");
        let Some((name, dir)) = self.templates().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) else {
            return self.message = format!("there is no template “{name}”");
        };
        if self.store().is_some_and(|s| s.dir() == dir) {
            return self.message = format!("“{name}” is open: open another project first");
        }
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let trash = home.join(".Trash");
        if !cfg!(target_os = "macos") || !trash.is_dir() {
            return self.message = format!("remove its folder by hand: {}", dir.display());
        }
        match fs::rename(&dir, free_name(&trash, &dir)) {
            Ok(()) => self.message = format!("The template “{name}” is in the Trash"),
            Err(e) => self.message = format!("cannot move “{name}” to the Trash: {e}"),
        }
    }

    /// `project.reveal_templates`: the folder of the templates, in the Finder.
    pub(crate) fn reveal_templates(&mut self) {
        let dir = self.templates_dir();
        if let Err(e) = fs::create_dir_all(&dir) {
            return self.message = format!("cannot make {}: {e}", dir.display());
        }
        self.reveal(dir);
    }

    /// `track.import`: tracks, and the song, of a template or a project, into this one.
    pub(crate) fn import_tracks_command(&mut self, args: &Value) {
        let from = text(args, "from");
        if from.is_empty() {
            let mut choices = self.template_choices();
            choices.extend(self.recent_choices());
            if choices.is_empty() {
                return self.message = "no template or other project to import tracks from yet".into();
            }
            return self.ask_choice(IMPORT, json!({}), "from", choices, "Tracks from".into());
        }
        let Some((store, mut project)) = self.template_at(from) else { return };
        let template = store.dir().parent().is_some_and(|p| p == self.templates_dir());
        let name = store.name();
        let tracks = text(args, "tracks");
        if tracks.is_empty() {
            let mut rows = Vec::new();
            if has_song(&project) {
                let note = format!("{} · in place of this one's", core::song_summary(&project));
                rows.push(Tick::arg("Its song", "song", "its song", false).noted(note));
            }
            rows.extend(self.track_ticks(&project, false));
            if item_count(&project) > 0 {
                let mut items =
                    Tick::arg("With their items", "items", "their items", !template).noted("the recordings copied in");
                items.apart = true;
                rows.push(items);
            }
            let given = json!({ "from": store.dir().to_string_lossy() });
            return self.ask_ticks(IMPORT, given, "tracks", rows, "Tracks to import".into(), "tracks");
        }
        let keep = Self::chosen_tracks(tracks);
        if yes(args, "items") != Some(true) {
            drop_items(&mut project);
        }
        // What comes: the tracks kept, and the sounds they play.
        let mut coming = project.clone();
        keep_tracks(&mut coming, &keep);
        let song = yes(args, "song").unwrap_or(false) && has_song(&project);
        if !song && coming.tracks.is_empty() {
            return self.message = "nothing to import: tick a track or the song".into();
        }
        // The recordings come into this project's folder: nothing points outside it.
        if !coming.sources.is_empty() {
            let Some(here) = self.ensure_store() else { return };
            let audio = here.audio_dir();
            if let Err(e) = fs::create_dir_all(&audio) {
                return self.message = format!("cannot make {}: {e}", audio.display());
            }
            for source in project.sources.iter_mut().filter(|s| coming.sources.iter().any(|c| c.id == s.id)) {
                if self.session.project().sources.iter().any(|s| s.hash == source.hash) {
                    continue;
                }
                let file = store.resolve(&source.path);
                let to = free_name(&audio, &file);
                if fs::hard_link(&file, &to).is_err()
                    && let Err(e) = fs::copy(&file, &to)
                {
                    return self.message = format!("cannot copy {}: {e}", file.display());
                }
                source.path = here.source_path(&to);
            }
        }
        let count = coming.tracks.len();
        let title = match count {
            0 => format!("Take the song of “{name}”"),
            1 => format!("Import a track from “{name}”"),
            n => format!("Import {n} tracks from “{name}”"),
        };
        let before: HashSet<moody_model::SourceId> = self.session.project().sources.iter().map(|s| s.id).collect();
        let result = self.session.edit(&title, |t| core::import(t, &project, &keep, song));
        match result {
            Ok(done) => {
                // The sounds new here are loaded, as an imported file's is.
                let store = self.store().cloned();
                let added: Vec<_> = self.session.project().sources.iter().filter(|s| !before.contains(&s.id)).cloned().collect();
                for source in added {
                    if let Some(store) = &store {
                        self.loader.load(source.id, store.resolve(&source.path), source.hash.clone(), Some(store.dir()));
                    }
                }
                let mut said = title.replace("Import", "Imported").replace("Take the", "Took the");
                if song && count > 0 {
                    said.push_str(" with its song");
                }
                for (track, to) in &done.lost_sends {
                    said.push_str(&format!("; the send of “{track}” to “{to}” was left out: no track of that name here"));
                }
                self.message = said;
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    /// Escape on a list to tick goes back to the question before it.
    pub(crate) fn ticks_escaped(&mut self, id: &str, _given: &Value) {
        match id {
            NEW => self.new_project_command(&json!({})),
            IMPORT => self.import_tracks_command(&json!({})),
            _ => {}
        }
    }

    /// The templates to choose from, for opening and removing one, and for the one a start
    /// begins from (after "Ask which", the setting left empty).
    pub(crate) fn template_name_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        let names = self.templates().into_iter().map(|(name, _)| Choice::new(name.clone(), name));
        match (id, param) {
            (OPEN | REMOVE, "name") => Some(names.collect()),
            (START_TEMPLATE, "value") => {
                let ask = Choice::new(ASK_WHICH, "").noted("the templates to choose from, as ⌘N asks");
                Some(std::iter::once(ask).chain(names).collect())
            }
            _ => None,
        }
    }
}
