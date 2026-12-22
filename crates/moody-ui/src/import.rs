//! "Import…" (I-7): audio and MIDI files brought in from the menu, as a drop brings them
//! in, at the playhead. The files the arguments name, or those the chooser gives; tests and
//! macros name them, so they never open a chooser.
//!
//! Where a file lands is decided here once (`Landing`), for the import and for the ghost
//! the timeline draws while files are dragged over it, so that the two cannot disagree.

use crate::app::App;
use crate::midifile::{FileTempo, Stretch, Tempo, bar_line, file_tempo, stretch, tempo_summary};
use crate::palette::Choice;
use eframe::egui;
use moody_engine::{Audio, decode};
use moody_model::smf::Song;
use moody_model::{Content, TrackId};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How long a ghost is while its file is still being read.
pub(crate) const UNKNOWN_SECS: f64 = 2.0;

/// What the chooser gave, taken on the next frame; what is known of the files being
/// dragged over the window, and their ghosts.
pub(crate) struct Imports {
    picked: Rc<RefCell<Vec<PathBuf>>>,
    ctx: Option<egui::Context>,
    /// Of each file being dragged over the window: read once per hover, off the frame.
    pub(crate) probes: HashMap<PathBuf, Probe>,
    probed: (Sender<Read>, Receiver<Read>),
    /// Where the files being dragged would land if let go now.
    pub(crate) ghosts: Vec<Ghost>,
    /// Files whose sound is being converted to a WAV in `audio/`, off the frame, and where
    /// each goes once it is (`moody_engine::decode`).
    converting: Vec<Converting>,
    converted: (Sender<Converted>, Receiver<Converted>),
}

/// A file being converted for an import: the WAV it is written to, and where it lands.
struct Converting {
    from: PathBuf,
    to: PathBuf,
    at: f64,
    track: Option<TrackId>,
}

/// The WAV a conversion wrote, or why it could not.
type Converted = (PathBuf, Result<(), String>);

/// A file read off the frame, and what it holds or why it cannot be imported.
type Read = (PathBuf, Result<Probe, String>);

impl Default for Imports {
    fn default() -> Self {
        Imports {
            picked: Rc::default(),
            ctx: None,
            probes: HashMap::new(),
            probed: channel(),
            ghosts: Vec::new(),
            converting: Vec::new(),
            converted: channel(),
        }
    }
}

/// What a file being dragged holds, as far as where it lands goes.
pub(crate) enum Probe {
    Reading,
    Audio(f64),
    Midi(Box<Song>),
    Refused,
}

/// What a file brings in where: an item on a track that is there, or on a new one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Landing {
    pub start: f64,
    pub len: f64,
    pub onto: Onto,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Onto {
    Track(TrackId),
    /// A new track of `name`: under `under`, or at the end of the song's tracks.
    New {
        name: String,
        under: Option<TrackId>,
    },
}

/// Where a file being dragged would land if let go now, on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    /// The file's name, which the ghost shows.
    pub name: String,
    /// The item's span: from its start to its end, over its track's own row.
    pub item: egui::Rect,
    /// The row of the new track it would be on, across header and lanes, and its name.
    pub row: Option<(egui::Rect, String)>,
}

impl App {
    /// `paths` holds a path a line; empty, the chooser asks for them. They go at `at`
    /// seconds, else the playhead; onto the track `track` names, or new tracks for "none",
    /// else the selected track. `tempo` answers the question a MIDI file asks: "project"
    /// (over what is there, on the project's tempo), "file" (its tempo map overwriting the
    /// project's), "insert" (as new time, whole bars) or "insert-exact"; without it, it is
    /// asked.
    pub(crate) fn import_command(&mut self, args: &Value) {
        let paths: Vec<PathBuf> = args["paths"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();
        let tempo = match args["tempo"].as_str().unwrap_or_default() {
            "" => None,
            name => match Tempo::parse(name) {
                Some(tempo) => Some(tempo),
                None => {
                    let are = "\"project\", \"file\", \"insert\" or \"insert-exact\"";
                    return self.message = format!("tempo is {are}, not \"{name}\"");
                }
            },
        };
        let at = args["at"].as_f64().filter(|at| at.is_finite()).unwrap_or_else(|| self.cursor());
        let track = match args["track"].as_str().unwrap_or_default() {
            "" => self.selected_track(),
            "none" => None,
            id => match id.parse() {
                Ok(id) => Some(id),
                Err(_) => return self.message = format!("not a track id: {id}"),
            },
        };
        if !paths.is_empty() {
            return self.import_files(paths, at, track, tempo);
        }
        if self.finder {
            #[cfg(target_os = "macos")]
            if let Some(ctx) = self.imports.ctx.clone()
                && crate::picker::choose_files(
                    &ctx,
                    "Choose the audio and MIDI files to import at the playhead",
                    "Import",
                    &[&["wav", "wave", "mid", "midi", "smf"][..], &decode::extensions()].concat(),
                    self.imports.picked.clone(),
                )
            {
                return;
            }
        }
        self.message = "name the files to import, or drop them on the window".into();
    }

    /// The first selected track, from the top.
    fn selected_track(&self) -> Option<TrackId> {
        let selected = &self.session.view().selection.tracks;
        self.session.project().all_tracks().iter().map(|t| t.id).find(|id| selected.contains(id))
    }

    /// Each file at `at` on `track`, as a drop there puts it: an undo step each. A MIDI file
    /// with a tempo map of its own, or one that lands where the project goes on, is asked
    /// about first, unless `tempo` answers it or the project has nothing to keep
    /// (`takes_tempo_unasked`). The question stops the import until it is
    /// answered, and the answer goes for that file and every MIDI file after it, so that
    /// one import asks once at most. A file inserted as new time moves the place to the end
    /// of its time: the files after it follow it, in the order given.
    /// A REAPER project among them is opened instead (`open_reaper`), the rest left.
    pub(crate) fn import_files(&mut self, paths: Vec<PathBuf>, at: f64, track: Option<TrackId>, tempo: Option<Tempo>) {
        if let Some(rpp) = paths.iter().find(|p| crate::rpp::is_reaper_project(p)) {
            return self.open_reaper(rpp);
        }
        let mut at = at;
        for (n, path) in paths.iter().enumerate() {
            if tempo.is_none()
                && crate::midifile::is_midi_file(path)
                && !self.takes_tempo_unasked(path, at.max(0.0))
                && let Ok(song) = crate::midifile::read_song(path)
                && let Some((choices, question)) = self.tempo_question(path, &song, at.max(0.0))
            {
                let given = json!({
                    "paths": paths[n..].iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n"),
                    "at": at,
                    "track": track.map_or_else(|| "none".to_string(), |id| id.to_string()),
                });
                return self.ask_choice("project.import", given, "tempo", choices, question);
            }
            let how = tempo.unwrap_or_else(|| match self.takes_tempo_unasked(path, at.max(0.0)) {
                true => Tempo::Own,
                false => Tempo::Project,
            });
            match self.import_with(path, at, track, how) {
                Some(end) => at = end,
                // One that could not be inserted would leave the rest out of order.
                None if matches!(how, Tempo::Insert { .. }) && crate::midifile::is_midi_file(path) => return,
                None => {}
            }
        }
    }

    /// What to ask about the file `song` from `path` before it goes in at `at`, when there
    /// is something to ask: whether its tempo and signatures overwrite the project's (where
    /// they differ), and whether it is inserted as new time (where the project goes on
    /// after `at`). Only on a bar line, where a file's first bar can start. Keeping what
    /// is there is always first.
    fn tempo_question(&self, path: &Path, song: &Song, at: f64) -> Option<(Vec<Choice>, String)> {
        let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let project = self.tempo();
        let bar = bar_line(&project, at)?;
        let differs = match file_tempo(song, &project, at) {
            FileTempo::Differs { map, .. } => Some(map),
            FileTempo::Nothing => None,
            FileTempo::Refused(_) => return None,
        };
        let insert = stretch(song, &project, at).ok().filter(|_| self.goes_on_from(at, bar));
        let mut choices = Vec::new();
        let question = match &differs {
            Some(map) => {
                choices
                    .push(Choice::new("Keep the project's tempo and signatures", "project").noted(&tempo_summary(&project, bar)));
                let note = format!("{} from bar {}", tempo_summary(map, bar), bar + 1);
                choices.push(Choice::new("Overwrite with the file's tempo and signatures", "file").noted(&note));
                format!("“{file}” has a tempo map of its own · Enter chooses · Esc imports nothing")
            }
            None => {
                insert.as_ref()?;
                choices.push(Choice::new("Import over what is there", "project"));
                format!("The project goes on where “{file}” lands · Enter chooses · Esc imports nothing")
            }
        };
        if let Some(stretch) = insert {
            choices.extend(insert_choices(&stretch));
        }
        Some((choices, question))
    }

    /// Whether the MIDI file at `path` brings its tempo and signatures without being asked
    /// about: the project's map is still the one it was made with and nothing is at or
    /// after `at`, so there is nothing of the project's to keep.
    fn takes_tempo_unasked(&self, path: &Path, at: f64) -> bool {
        let project = self.tempo();
        project == moody_model::TempoMap::default()
            && crate::midifile::is_midi_file(path)
            && bar_line(&project, at).is_some_and(|bar| !self.goes_on_from(at, bar))
            && crate::midifile::read_song(path)
                .is_ok_and(|song| matches!(file_tempo(&song, &project, at), FileTempo::Differs { .. }))
    }

    /// Whether the project has something at or after `at` seconds, where `bar` starts, that
    /// inserting time there would move: items, tempo changes, signatures, key changes,
    /// sections or markers. The click is not counted: it goes on for as long as the song.
    fn goes_on_from(&self, at: f64, bar: u32) -> bool {
        let project = self.session.project();
        let (props, tempo) = (&project.props, &project.props.tempo);
        let beat = tempo.beat_of_bar(bar);
        let item = |i: &moody_model::Item| !matches!(i.content, Content::Click(_)) && i.end() > at + 1e-6;
        project.tracks_flat().iter().any(|(track, _)| track.items().any(item))
            || tempo.points().iter().any(|p| p.beat > 1e-6 && p.beat >= beat - 1e-6)
            || tempo.signatures().iter().any(|s| s.bar > 0 && s.bar >= bar)
            || props.keys.iter().any(|k| k.bar > 0 && k.bar >= bar)
            || props.sections.iter().any(|s| if s.is_marker() { s.start >= at - 1e-6 } else { s.end() > at + 1e-6 })
    }

    /// Where an audio file of `secs` lands at `at`: on `track`, else on a new track at the end.
    pub(crate) fn audio_landing(&self, path: &Path, secs: f64, at: f64, track: Option<TrackId>) -> Landing {
        let onto = match track.filter(|id| self.session.project().track(*id).is_some()) {
            Some(id) => Onto::Track(id),
            None => {
                Onto::New { name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), under: None }
            }
        };
        Landing { start: at.max(0.0), len: secs, onto }
    }

    /// Reads the files being dragged over the window that are not read yet, each on a
    /// thread of its own, and takes in what has been read. Forgets them once none is dragged.
    pub(crate) fn probe_hovered(&mut self, hovered: &[PathBuf]) {
        if hovered.is_empty() {
            self.imports.probes.clear();
            return;
        }
        while let Ok((path, (probe, refusal))) = self.imports.probed.1.try_recv().map(|(p, r)| (p, split(r))) {
            if let Some(slot) = self.imports.probes.get_mut(&path) {
                *slot = probe;
                if let Some(why) = refusal {
                    self.message = why;
                }
            }
        }
        for path in hovered {
            if self.imports.probes.contains_key(path) {
                continue;
            }
            self.imports.probes.insert(path.clone(), Probe::Reading);
            let (path, sender) = (path.clone(), self.imports.probed.0.clone());
            std::thread::spawn(move || {
                let read = probe(&path);
                sender.send((path, read)).ok();
            });
        }
    }

    /// The context the system's choosers are opened with, once a frame has run.
    #[cfg(target_os = "macos")]
    pub(crate) fn imports_ctx(&self) -> Option<egui::Context> {
        self.imports.ctx.clone()
    }

    pub(crate) fn tick_imports(&mut self, ctx: &egui::Context) {
        if self.imports.ctx.is_none() {
            self.imports.ctx = Some(ctx.clone());
        }
        let picked = std::mem::take(&mut *self.imports.picked.borrow_mut());
        if !picked.is_empty() {
            let (at, track) = (self.cursor(), self.selected_track());
            self.import_files(picked, at, track, None);
        }
        while let Ok((to, result)) = self.imports.converted.1.try_recv() {
            let Some(n) = self.imports.converting.iter().position(|c| c.to == to) else { continue };
            let done = self.imports.converting.remove(n);
            let name = file_name(&done.from);
            match result {
                Ok(()) => {
                    let sources = self.session.project().sources.len();
                    self.import_audio(&done.to, done.at, done.track);
                    if self.session.project().sources.len() > sources {
                        self.message = format!("imported the sound of “{name}” as audio/{}", file_name(&done.to));
                    }
                }
                Err(why) => self.message = why,
            }
        }
    }

    /// Imports the sound of `path`, which the engine cannot read as it is (an MP3, a video):
    /// converted to a WAV in the project's `audio/` off the frame, and imported from there
    /// once it is, at `at` on `track` as `import` would put it. The project then holds a
    /// file it can play wherever it is opened, as with a recording.
    pub(crate) fn import_converted(&mut self, path: &Path, at: f64, track: Option<TrackId>) {
        let Some(store) = self.ensure_store() else { return };
        let dir = store.audio_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.message = format!("{}: {e}", dir.display());
        }
        // Two conversions started together must not take the same free name.
        let mut to = decode::wav_path(&dir, path);
        let mut n = 2;
        while self.imports.converting.iter().any(|c| c.to == to) {
            let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            to = decode::wav_path(&dir, &path.with_file_name(format!("{stem} ({n})")));
            n += 1;
        }
        self.message = format!("converting the sound of “{}”…", file_name(path));
        let (from, sender, ctx) = (path.to_path_buf(), self.imports.converted.0.clone(), self.imports.ctx.clone());
        self.imports.converting.push(Converting { from: from.clone(), to: to.clone(), at, track });
        std::thread::spawn(move || {
            let result = decode::convert(&from, &to).map(|_| ()).map_err(|e| e.to_string());
            sender.send((to, result)).ok();
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    /// How many files are being converted for an import.
    pub(crate) fn converting(&self) -> usize {
        self.imports.converting.len()
    }

    /// Where the files being dragged would land, as the timeline last drew them.
    pub fn import_ghosts(&self) -> &[Ghost] {
        &self.imports.ghosts
    }

    /// Whether every file being dragged over the window has been read.
    pub fn hovered_read(&self) -> bool {
        !self.imports.probes.values().any(|p| matches!(p, Probe::Reading))
    }
}

/// The answers that insert a file as new time: rounded up to whole bars first, then its
/// exact length; one answer when the file is whole bars long as it is.
fn insert_choices(stretch: &Stretch) -> Vec<Choice> {
    let tempo = tempo_summary(&stretch.map, 0);
    let note = |exact: bool| format!("{} · {tempo}", stretch.says(exact));
    if stretch.is_whole() {
        return vec![Choice::new("Insert the file as new time: what follows moves later", "insert").noted(&note(false))];
    }
    vec![
        Choice::new("Insert the file as new time, rounded up to whole bars", "insert").noted(&note(false)),
        Choice::new("Insert the file as new time, at its exact length", "insert-exact").noted(&note(true)),
    ]
}

/// A refusal is said once, in the status line, as the import would say it.
fn split(read: Result<Probe, String>) -> (Probe, Option<String>) {
    match read {
        Ok(probe) => (probe, None),
        Err(why) => (Probe::Refused, Some(why)),
    }
}

/// What `path` holds, read as its import reads it.
fn probe(path: &Path) -> Result<Probe, String> {
    if crate::midifile::is_midi_file(path) {
        return crate::midifile::read_song(path).map(|song| Probe::Midi(Box::new(song)));
    }
    if decode::kind(path).is_some() {
        return decode::probe(path).map(|format| Probe::Audio(format.secs())).map_err(|e| e.to_string());
    }
    let (rate, _, frames) = Audio::probe_wav(path).map_err(|e| e.to_string())?;
    Ok(Probe::Audio(frames as f64 / rate as f64))
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
