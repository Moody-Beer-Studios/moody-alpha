//! Rendering items in place from the window (D-12). The selected items of each track are
//! rendered through its fx (`moody_engine::inplace::job`) in the background, as a freeze
//! is, with the plug-ins' own offline instances; meanwhile the project plays and can be
//! edited. The files go to `audio/` beside the recordings, named after the item. When they
//! are written they are read in the background too, and only then are they put in as a new
//! take, one undo step per track. A track changed meanwhile gets nothing, and the files go;
//! so does a cancelled render. A tail that rings over more of the track has that taken in,
//! and the run is rendered again.
//!
//! Progress shows in the track's `F` button, where a freeze shows its own, and a click on it
//! cancels, as `inplace.cancel` does.

use crate::app::App;
use crate::loader::Loaded;
use eframe::egui;
use moody_analysis::{Peaks, content_hash};
use moody_core::{Rendered, add_rendered, in_place_refusal};
use moody_engine::Audio;
use moody_engine::inplace::{self, Run};
use moody_engine::render::Outcome;
use moody_model::{Content, Source, SourceId, TrackId};
use moody_plugins::RenderTask;
use std::path::PathBuf;
use std::time::Duration;

/// What was read of a rendered file.
type Read = Result<(Audio, Peaks), String>;

/// A render in place under way for one track: rendering, then reading what it wrote.
pub(crate) struct InPlace {
    pub track: TrackId,
    runs: Vec<Run>,
    /// The track as it was when the render began.
    key: String,
    /// What the items are called after, one per run.
    names: Vec<String>,
    /// While it renders; none once the files are being read.
    task: Option<RenderTask>,
    /// The files written, as sources, with what was read of them.
    files: Vec<(Source, PathBuf, Option<Read>)>,
    rate: u32,
}

/// The window's renders in place.
#[derive(Default)]
pub(crate) struct InPlaces {
    pub jobs: Vec<InPlace>,
}

impl App {
    /// `item.render_in_place` and `inplace.cancel` (every render in place, or those of
    /// `tracks` from the `F` button).
    pub(crate) fn in_place_command(&mut self, id: &str, tracks: &[TrackId]) {
        match id {
            "item.render_in_place" => self.start_in_place(),
            // A flatten is rendered in the background too, and is stopped the same way.
            _ if tracks.is_empty() && self.cancel_flatten() => {}
            _ => {
                let running: Vec<TrackId> = self.inplace.jobs.iter().map(|j| j.track).collect();
                let tracks: Vec<TrackId> = running.into_iter().filter(|t| tracks.is_empty() || tracks.contains(t)).collect();
                if tracks.is_empty() {
                    self.message = "nothing is being rendered in place".into();
                }
                self.cancel_in_place(&tracks);
            }
        }
    }

    /// Whether items are being rendered in place.
    pub fn rendering_in_place(&self) -> bool {
        !self.inplace.jobs.is_empty()
    }

    /// How far the render in place of `track` is (0 to 1), while there is one.
    pub fn in_place_progress(&self, track: TrackId) -> Option<f32> {
        let job = self.inplace.jobs.iter().find(|j| j.track == track)?;
        Some(job.task.as_ref().map_or(1.0, |t| t.fraction() as f32))
    }

    /// Starts rendering the selected items in place, a
    /// job per track, from the project as it is now.
    fn start_in_place(&mut self) {
        let placed = self.selected_for_render();
        // Notes are rendered through the track's instrument with the rest of its chain.
        let audio: Vec<_> = placed.iter().filter(|p| !matches!(p.item.content, Content::Click(_))).collect();
        if audio.is_empty() {
            self.message = if placed.is_empty() {
                "select the items to render in place".into()
            } else {
                "click regions are not rendered in place".into()
            };
            return;
        }
        if self.loading() > 0 {
            self.message = "audio files are still loading: render in place when they are in".into();
            return;
        }
        let mut tracks: Vec<TrackId> = Vec::new();
        for p in &audio {
            if !tracks.contains(&p.track) {
                tracks.push(p.track);
            }
        }
        let mut notes = Vec::new();
        let mut todo = Vec::new();
        for track in tracks {
            let project = self.session.project();
            let Some(t) = project.track(track) else { continue };
            let name = t.props.name.clone();
            if self.inplace.jobs.iter().any(|j| j.track == track) {
                notes.push(format!("“{name}” is being rendered in place already"));
                continue;
            }
            if let Some(why) = inplace::refusal(project, track).or_else(|| in_place_refusal(&self.session, track)) {
                notes.push(why);
                continue;
            }
            let mine: Vec<_> = audio.iter().filter(|p| p.track == track).collect();
            let spans: Vec<(f64, f64)> = mine.iter().map(|p| (p.item.start, p.item.end())).collect();
            let runs: Vec<Run> = inplace::runs(t, &spans).into_iter().filter(|r| !inplace::rendered_already(t, *r)).collect();
            if runs.is_empty() {
                notes.push(format!("the items of “{name}” are rendered already"));
                continue;
            }
            // Each run is named after the first selected item in it, else the track.
            let names = runs
                .iter()
                .map(|r| {
                    let first = mine.iter().find(|p| p.item.start < r.to && p.item.end() > r.from);
                    first.and_then(|p| p.item.name.clone()).unwrap_or_else(|| name.clone())
                })
                .collect();
            todo.push((track, runs, names));
        }
        if todo.is_empty() {
            self.message = notes.join(" · ");
            return;
        }
        if self.ensure_store().is_none() {
            return;
        }
        self.store_plugin_states();
        for (track, runs, names) in todo {
            let key = self.session.project().track(track).map(|t| inplace::key(self.session.project(), t)).unwrap_or_default();
            // The rate it plays at, so that it plays back without a resampler.
            let project = self.session.project();
            let rate = self.engine.rate().or(project.record_rate).unwrap_or_else(|| moody_engine::render::project_rate(project));
            let mut job = InPlace { track, runs, key, names, task: None, files: Vec::new(), rate };
            if let Err(why) = self.render_runs(&mut job) {
                notes.push(why);
                continue;
            }
            notes.push(format!("rendering “{}” in place", self.track_name_of(track)));
            self.inplace.jobs.push(job);
        }
        self.message = notes.join(" · ");
    }

    /// The selected items, with their tracks.
    fn selected_for_render(&self) -> Vec<Placed> {
        let selection = &self.session.view().selection;
        let project = self.session.project();
        let mut out = Vec::new();
        for (track, _) in project.tracks_flat() {
            for item in track.lanes.iter().flat_map(|l| &l.items) {
                if selection.items.contains(&item.id) {
                    out.push(Placed { track: track.id, item: item.clone() });
                }
            }
        }
        out
    }

    /// Starts the render of `job`'s runs, to new files in `audio/`.
    fn render_runs(&mut self, job: &mut InPlace) -> Result<(), String> {
        let store = self.store().cloned().ok_or("the project has no folder")?;
        let mut paths: Vec<PathBuf> = Vec::new();
        for name in &job.names {
            let mut path = store.recording_path(&format!("{name} rendered")).map_err(|e| e.to_string())?;
            // Two runs named alike in the same minute: the files are not there yet to say so.
            let mut n = 2;
            while paths.contains(&path) {
                let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                path.set_file_name(format!("{} ({n}).wav", stem.trim_end_matches(&format!(" ({})", n - 1))));
                n += 1;
            }
            paths.push(path);
        }
        let render = inplace::job(self.session.project(), job.track, &job.runs, &paths, job.rate, &self.media)?;
        job.task = Some(RenderTask::start(&self.plugins, render, true));
        job.files.clear();
        Ok(())
    }

    pub(crate) fn track_name_of(&self, track: TrackId) -> String {
        self.session.project().track(track).map(|t| t.props.name.clone()).unwrap_or_default()
    }

    fn cancel_in_place(&mut self, tracks: &[TrackId]) {
        for job in self.inplace.jobs.iter_mut().filter(|j| tracks.contains(&j.track)) {
            if let Some(task) = &mut job.task {
                task.cancel();
            }
        }
        // Written and being read: the files go now, and what is read of them is let go.
        let (gone, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.inplace.jobs).into_iter().partition(|j| j.task.is_none() && tracks.contains(&j.track));
        self.inplace.jobs = kept;
        for job in gone {
            let name = self.track_name_of(job.track);
            remove_files(&job);
            self.message = format!("Rendering “{name}” in place cancelled");
        }
    }

    /// Each frame: moves the renders on, and starts reading what they wrote.
    pub(crate) fn tick_in_place(&mut self, ctx: &egui::Context) {
        if self.inplace.jobs.is_empty() {
            return;
        }
        let may_load = self.plugins.loading().is_none();
        let mut ended = Vec::new();
        for (n, job) in self.inplace.jobs.iter_mut().enumerate() {
            let Some(task) = &mut job.task else { continue };
            task.tick(may_load);
            if task.is_done() {
                let results: Vec<_> = task.results().iter().map(|r| r.clone().map(|r| (r.outcome, r.path))).collect();
                ended.push((n, results));
            }
        }
        for (n, results) in ended.into_iter().rev() {
            let name = self.track_name_of(self.inplace.jobs[n].track);
            let written: Vec<PathBuf> =
                results.iter().filter_map(|r| r.as_ref().filter(|(o, _)| *o == Outcome::Wrote).map(|(_, p)| p.clone())).collect();
            if written.len() == results.len() {
                let mut files = Vec::new();
                for path in written {
                    match content_hash(&path) {
                        Ok(hash) => {
                            let id = SourceId::new();
                            let source =
                                self.store().map_or_else(|| path.to_string_lossy().into_owned(), |s| s.source_path(&path));
                            let source = Source { id, path: source, hash: hash.clone(), rate: 0, channels: 0, frames: 0 };
                            let folder = self.store().map(|s| s.dir().to_path_buf());
                            self.loader.load(id, path.clone(), hash, folder.as_deref());
                            files.push((source, path, None));
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&path);
                            self.message = format!("“{name}” is not rendered in place: {e}");
                        }
                    }
                }
                let job = &mut self.inplace.jobs[n];
                job.task = None;
                job.files = files;
                if job.files.len() != results.len() {
                    let job = self.inplace.jobs.remove(n);
                    remove_files(&job);
                }
                continue;
            }
            for path in &written {
                let _ = std::fs::remove_file(path);
            }
            self.inplace.jobs.remove(n);
            let failed = results.iter().find_map(|r| match r {
                Some((Outcome::Failed(why), _)) => Some(why.clone()),
                _ => None,
            });
            self.message = match failed {
                Some(why) => format!("“{name}” is not rendered in place: {why}"),
                None => format!("Rendering “{name}” in place cancelled"),
            };
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    /// A rendered file that has been read; when all of its job's are, the job ends. Gives
    /// back what is not one.
    pub(crate) fn take_rendered(&mut self, loaded: Loaded) -> Result<(), Loaded> {
        let found = self.inplace.jobs.iter().position(|j| j.files.iter().any(|(s, _, _)| s.id == loaded.id));
        let Some(n) = found else { return Err(loaded) };
        let job = &mut self.inplace.jobs[n];
        if let Some(file) = job.files.iter_mut().find(|(s, _, _)| s.id == loaded.id) {
            file.2 = Some(loaded.result);
        }
        if job.files.iter().all(|f| f.2.is_some()) {
            let job = self.inplace.jobs.remove(n);
            self.finish_in_place(job);
        }
        Ok(())
    }

    /// Puts the files of `job` in as a new take, one undo step, when the track is as it was;
    /// renders again when a tail rings over more of the track.
    fn finish_in_place(&mut self, mut job: InPlace) {
        let name = self.track_name_of(job.track);
        let project = self.session.project();
        let fits = project.track(job.track).is_some_and(|t| inplace::key(project, t) == job.key);
        if !fits {
            remove_files(&job);
            if project.track(job.track).is_some() {
                self.message = format!("“{name}” changed while it was being rendered in place: nothing was changed");
            }
            return;
        }
        let mut read = Vec::new();
        for (source, path, result) in std::mem::take(&mut job.files) {
            match result {
                Some(Ok((audio, peaks))) => read.push((source, path, audio, peaks)),
                Some(Err(why)) => {
                    read.iter().for_each(|(_, p, _, _): &(Source, PathBuf, Audio, Peaks)| drop(std::fs::remove_file(p)));
                    let _ = std::fs::remove_file(&path);
                    self.message = format!("“{name}” is not rendered in place: {why}");
                    return;
                }
                None => return,
            }
        }
        let lens: Vec<f64> = job.runs.iter().zip(&read).map(|(run, (_, _, audio, _))| inplace::heard_len(audio, *run)).collect();
        let track = self.session.project().track(job.track).expect("it fits").clone();
        if let Some(more) = inplace::grow(&track, &job.runs, &lens) {
            for (_, path, _, _) in &read {
                let _ = std::fs::remove_file(path);
            }
            // A run that took in another keeps the name of the first.
            job.names = more
                .iter()
                .map(|r| {
                    let was = job.runs.iter().position(|o| o.from >= r.from - 1e-9 && o.from < r.to);
                    was.map_or_else(|| name.clone(), |i| job.names[i].clone())
                })
                .collect();
            job.runs = more;
            match self.render_runs(&mut job) {
                Ok(()) => {
                    self.message = format!("the tail of “{name}” rings over what comes next: rendering that with it");
                    self.inplace.jobs.push(job);
                }
                Err(why) => self.message = why,
            }
            return;
        }
        let paths: Vec<PathBuf> = read.iter().map(|(_, path, _, _)| path.clone()).collect();
        let mut rendered = Vec::new();
        for ((run, (mut source, _, audio, peaks)), (len, item)) in job.runs.iter().zip(read).zip(lens.into_iter().zip(&job.names))
        {
            (source.rate, source.channels, source.frames) = (audio.rate, audio.channels.len() as u16, audio.frames() as u64);
            let id = source.id;
            self.peaks.insert(id, peaks);
            self.media.insert(id, audio);
            if let Some(audio) = self.media.get(id).cloned() {
                self.analyser.analyse(id, source.hash.clone(), audio);
            }
            rendered.push(Rendered { track: job.track, source, start: run.from, len, name: item.clone() });
        }
        self.synced = None;
        let title = format!("Render “{name}” in place");
        match add_rendered(&mut self.session, &title, rendered) {
            Ok(_) => self.message = format!("rendered “{name}” in place: a new take, the one heard"),
            Err(e) => {
                // Refused (its edit group was resumed meanwhile, say): nothing is left behind.
                paths.iter().for_each(|p| drop(std::fs::remove_file(p)));
                self.message = e.to_string();
            }
        }
    }
}

/// An item with its track.
struct Placed {
    track: TrackId,
    item: moody_model::Item,
}

/// Removes the files a job wrote.
fn remove_files(job: &InPlace) {
    for (_, path, _) in &job.files {
        let _ = std::fs::remove_file(path);
    }
}
