//! Flatten from the window (C-5; DESIGN §7): one item of what the selected pieces of each
//! track played. Audio is rendered in the background (`moody_engine::flatten::job`, a job
//! per track, no fx in it) to files in `audio/` beside the recordings, which are then read
//! in the background too; only then do the new items come in place of the pieces, all
//! tracks in one undo step (`moody_core::flatten`). MIDI needs no file, so a selection of
//! MIDI alone is flattened at once. A track changed meanwhile refuses the whole step, and
//! the files go; so do those of a cancelled flatten (`inplace.cancel`).

use crate::app::App;
use crate::loader::Loaded;
use eframe::egui;
use moody_analysis::{Peaks, content_hash};
use moody_core::{FlattenPlan, Flattened, flatten, flatten_plan};
use moody_engine::Audio;
use moody_engine::render::Outcome;
use moody_model::{Source, SourceId};
use moody_plugins::RenderTask;
use std::path::PathBuf;
use std::time::Duration;

/// What was read of a rendered file.
type Read = Result<(Audio, Peaks), String>;

/// A flatten under way: rendering, then reading what it wrote.
pub(crate) struct Flattening {
    plan: FlattenPlan,
    /// One for each `Flatten` of the plan, while they render; empty once the files are read.
    tasks: Vec<RenderTask>,
    paths: Vec<PathBuf>,
    /// The files written, as sources, in the plan's order, with what was read of them.
    files: Vec<(Source, Option<Read>)>,
    rate: u32,
}

impl App {
    /// Whether a flatten is rendering or reading its files.
    pub fn flattening(&self) -> bool {
        self.flatten.is_some()
    }

    /// `item.flatten`: the selected pieces of every track become one item of what they
    /// played.
    pub(crate) fn start_flatten(&mut self) {
        if self.flatten.is_some() {
            return self.message = "the selection is being flattened already".into();
        }
        let plan = match flatten_plan(&self.session) {
            Ok(plan) => plan,
            Err(e) => return self.message = e.to_string(),
        };
        if plan.audio.is_empty() {
            return self.finish_flatten(plan, Vec::new(), &[]);
        }
        if self.loading() > 0 {
            return self.message = "audio files are still loading: flatten when they are in".into();
        }
        let Some(store) = self.ensure_store() else { return };
        // The rate it plays at, so that it plays back without a resampler.
        let project = self.session.project();
        let rate = self.engine.rate().or(project.record_rate).unwrap_or_else(|| moody_engine::render::project_rate(project));
        let mut job = Flattening { plan, tasks: Vec::new(), paths: Vec::new(), files: Vec::new(), rate };
        for f in &job.plan.audio {
            let mut path = match store.recording_path(&format!("{} flat", f.name)) {
                Ok(path) => path,
                Err(e) => return self.message = e.to_string(),
            };
            // Two named alike in the same second: the files are not there yet to say so.
            let mut n = 2;
            while job.paths.contains(&path) {
                let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                path.set_file_name(format!("{} ({n}).wav", stem.trim_end_matches(&format!(" ({})", n - 1))));
                n += 1;
            }
            match moody_engine::flatten::job(self.session.project(), f.track, &f.flat, &path, rate, &self.media) {
                Ok(render) => job.tasks.push(RenderTask::start(&self.plugins, render, true)),
                Err(why) => {
                    job.tasks.iter_mut().for_each(RenderTask::cancel);
                    return self.message = why;
                }
            }
            job.paths.push(path);
        }
        self.message = "flattening the selection".into();
        self.flatten = Some(job);
    }

    /// Stops a flatten under way; false when there is none.
    pub(crate) fn cancel_flatten(&mut self) -> bool {
        let Some(mut job) = self.flatten.take() else { return false };
        job.tasks.iter_mut().for_each(RenderTask::cancel);
        if job.tasks.is_empty() {
            remove(&job.paths);
        } else {
            // Until the renders have let go of their files, which `tick_flatten` sees to.
            job.plan.audio.clear();
            self.flatten = Some(job);
        }
        self.message = "Flatten cancelled".into();
        true
    }

    /// Each frame: moves the renders on, and starts reading what they wrote.
    pub(crate) fn tick_flatten(&mut self, ctx: &egui::Context) {
        let may_load = self.plugins.loading().is_none();
        let Some(job) = &mut self.flatten else { return };
        ctx.request_repaint_after(Duration::from_millis(50));
        if job.tasks.is_empty() {
            return;
        }
        job.tasks.iter_mut().for_each(|task| task.tick(may_load));
        if !job.tasks.iter().all(RenderTask::is_done) {
            return;
        }
        let results: Vec<Option<Outcome>> =
            job.tasks.iter().map(|task| task.results().first().cloned().flatten().map(|r| r.outcome)).collect();
        let mut job = self.flatten.take().expect("it was just there");
        job.tasks.clear();
        let failed = results.iter().find_map(|r| match r {
            Some(Outcome::Failed(why)) => Some(why.clone()),
            _ => None,
        });
        if job.plan.audio.is_empty() || results.iter().any(|r| *r != Some(Outcome::Wrote)) {
            remove(&job.paths);
            if let Some(why) = failed {
                self.message = format!("the selection is not flattened: {why}");
            }
            return;
        }
        for path in &job.paths {
            match content_hash(path) {
                Ok(hash) => {
                    let id = SourceId::new();
                    let source = self.store().map_or_else(|| path.to_string_lossy().into_owned(), |s| s.source_path(path));
                    job.files.push((Source { id, path: source, hash: hash.clone(), rate: 0, channels: 0, frames: 0 }, None));
                    let folder = self.store().map(|s| s.dir().to_path_buf());
                    self.loader.load(id, path.clone(), hash, folder.as_deref());
                }
                Err(e) => {
                    remove(&job.paths);
                    return self.message = format!("the selection is not flattened: {e}");
                }
            }
        }
        self.flatten = Some(job);
    }

    /// A flattened file that has been read; when all are, the flatten ends. Gives back
    /// what is not one.
    pub(crate) fn take_flattened(&mut self, loaded: Loaded) -> Result<(), Loaded> {
        let Some(job) = &mut self.flatten else { return Err(loaded) };
        let Some(file) = job.files.iter_mut().find(|(s, _)| s.id == loaded.id) else { return Err(loaded) };
        file.1 = Some(loaded.result);
        if job.files.iter().all(|f| f.1.is_some()) {
            let job = self.flatten.take().expect("it was just there");
            let mut read = Vec::new();
            for (source, result) in job.files {
                match result {
                    Some(Ok((audio, peaks))) => read.push((source, audio, peaks)),
                    Some(Err(why)) => {
                        remove(&job.paths);
                        self.message = format!("the selection is not flattened: {why}");
                        return Ok(());
                    }
                    None => return Ok(()),
                }
            }
            let mut files = Vec::new();
            for (f, (mut source, audio, peaks)) in job.plan.audio.iter().zip(read) {
                (source.rate, source.channels, source.frames) = (audio.rate, audio.channels.len() as u16, audio.frames() as u64);
                let id = source.id;
                self.peaks.insert(id, peaks);
                self.media.insert(id, audio);
                if let Some(audio) = self.media.get(id).cloned() {
                    self.analyser.analyse(id, source.hash.clone(), audio);
                }
                let offset = f.flat.start - moody_engine::flatten::span(&f.flat, job.rate).0;
                files.push(Flattened { flatten: f.clone(), source, offset });
            }
            self.synced = None;
            self.finish_flatten(job.plan, files, &job.paths);
        }
        Ok(())
    }

    /// The one undo step; a refusal (a track changed meanwhile) leaves no file behind.
    fn finish_flatten(&mut self, plan: FlattenPlan, files: Vec<Flattened>, paths: &[PathBuf]) {
        match flatten(&mut self.session, &plan, files) {
            Ok(made) => {
                let s = if made.len() == 1 { "" } else { "s" };
                self.message = format!("flattened: {} item{s} of what the selection played", made.len());
            }
            Err(e) => {
                remove(paths);
                self.message = e.to_string();
            }
        }
    }
}

fn remove(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}
