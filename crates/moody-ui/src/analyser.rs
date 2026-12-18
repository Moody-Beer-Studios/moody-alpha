//! Works out each loaded file's transients and levels (D-8, D-11) on a thread of its own,
//! after its waveform is up, so that neither opening a project nor drawing waits for it.
//! Results are cached beside the peaks by content hash: a file is analysed once.
//!
//! The pitch of a file (16a) is found only when the Editor's Pitch view asks for it, on a
//! thread of its own so that it holds up no file's transients, telling how far it has got.

use moody_analysis::{Analysis, AnalysisCache, Pitch, PitchCache};
use moody_engine::Audio;
use moody_model::SourceId;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::{Arc, mpsc};

struct Job {
    id: SourceId,
    hash: String,
    audio: Arc<Audio>,
}

pub(crate) struct Analyser {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<(SourceId, Arc<Analysis>)>,
    /// Files handed over and not yet back.
    pub waiting: usize,
    pitch_jobs: mpsc::Sender<Job>,
    pitch_done: mpsc::Receiver<(SourceId, Arc<Pitch>)>,
    /// How far the pitch of each file asked for has been found, 0 to 1.
    progress: Arc<Mutex<HashMap<SourceId, f64>>>,
    /// The files whose pitch was asked for, found or not.
    asked: HashSet<SourceId>,
}

impl Analyser {
    pub fn new(cache_dir: &Path) -> Self {
        let (jobs, todo) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let cache = AnalysisCache::new(cache_dir);
        std::thread::spawn(move || {
            for job in todo {
                let (analysis, _) = cache.get(&job.hash, job.audio.rate, &job.audio.channels);
                if finished.send((job.id, Arc::new(analysis))).is_err() {
                    break;
                }
            }
        });
        let (pitch_jobs, pitch_todo) = mpsc::channel::<Job>();
        let (pitch_finished, pitch_done) = mpsc::channel();
        let progress = Arc::new(Mutex::new(HashMap::new()));
        let cache = PitchCache::new(cache_dir);
        let shared = Arc::clone(&progress);
        std::thread::spawn(move || {
            for job in pitch_todo {
                let set = |done: f64| {
                    if let Ok(mut progress) = shared.lock() {
                        progress.insert(job.id, done);
                    }
                };
                set(0.0);
                let (pitch, _) = cache.get(&job.hash, job.audio.rate, &job.audio.channels, &mut |done| set(done));
                if pitch_finished.send((job.id, Arc::new(pitch))).is_err() {
                    break;
                }
            }
        });
        Self { jobs, done, waiting: 0, pitch_jobs, pitch_done, progress, asked: HashSet::new() }
    }

    /// Asks for the pitch of a loaded file, once: `take_pitch` hands it over when found.
    pub fn find_pitch(&mut self, id: SourceId, hash: String, audio: Arc<Audio>) {
        if self.asked.insert(id) && self.pitch_jobs.send(Job { id, hash, audio }).is_ok() {
            self.waiting += 1;
        }
    }

    /// Whether the pitch of a file was asked for.
    pub fn pitch_asked(&self, id: SourceId) -> bool {
        self.asked.contains(&id)
    }

    /// How far the pitch of a file being found has got, 0 to 1.
    pub fn pitch_progress(&self, id: SourceId) -> Option<f64> {
        self.progress.lock().ok()?.get(&id).copied()
    }

    /// The pitches found since the last call.
    pub fn take_pitch(&mut self) -> Vec<(SourceId, Arc<Pitch>)> {
        let done: Vec<_> = self.pitch_done.try_iter().collect();
        self.waiting -= done.len().min(self.waiting);
        if let Ok(mut progress) = self.progress.lock() {
            for (id, _) in &done {
                progress.remove(id);
            }
        }
        done
    }

    /// Queues a loaded file; `hash` is its content hash, the cache's key.
    pub fn analyse(&mut self, id: SourceId, hash: String, audio: Arc<Audio>) {
        if self.jobs.send(Job { id, hash, audio }).is_ok() {
            self.waiting += 1;
        }
    }

    /// The files analysed since the last call.
    pub fn take(&mut self) -> Vec<(SourceId, Arc<Analysis>)> {
        let done: Vec<_> = self.done.try_iter().collect();
        self.waiting -= done.len().min(self.waiting);
        done
    }
}
