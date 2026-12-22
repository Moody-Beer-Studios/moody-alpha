//! Opens audio files (mapped, and decoded into the audio cache first where they must be:
//! `moody_engine::AudioCache`) and gets their waveform peaks on worker threads, so opening
//! a project shows the timeline at once and the waveforms fill in afterwards.

use moody_analysis::{PeakCache, Peaks};
use moody_engine::{Audio, AudioCache};
use moody_model::SourceId;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

/// The most files opened at once, half the cores at most: a song's hundred files are read
/// side by side, while the window, the audio and the plug-ins keep the other half.
const WORKERS: usize = 4;

pub(crate) struct Loaded {
    pub id: SourceId,
    pub result: Result<(Audio, Peaks), String>,
}

struct Job {
    id: SourceId,
    file: PathBuf,
    hash: String,
    /// The file lies in the project's folder, which only Moody writes: it may be mapped as
    /// it lies (`AudioCache::open`).
    own: bool,
}

pub(crate) struct Loader {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Loaded>,
    /// Files handed over and not yet back.
    pub waiting: usize,
}

impl Loader {
    pub fn new(cache_dir: &Path) -> Self {
        let (jobs, todo) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let cache = PeakCache::new(cache_dir);
        let audio = AudioCache::new(cache_dir);
        let todo = Arc::new(Mutex::new(todo));
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)).clamp(1, WORKERS);
        for _ in 0..workers {
            let (todo, finished, cache, audio) = (todo.clone(), finished.clone(), cache.clone(), audio.clone());
            std::thread::spawn(move || {
                // The lock is held only while waiting for a job, not while decoding it.
                while let Ok(job) = todo.lock().map_err(drop).and_then(|todo| todo.recv().map_err(drop)) {
                    let result = audio.open(&job.file, &job.hash, job.own).map_err(|e| e.to_string()).map(|audio| {
                        let (peaks, _) = cache.get(&job.hash, audio.rate, &audio.channels);
                        (audio, peaks)
                    });
                    if finished.send(Loaded { id: job.id, result }).is_err() {
                        break;
                    }
                }
            });
        }
        Self { jobs, done, waiting: 0 }
    }

    /// Queues a file. `hash` is its content hash, the key of the peaks cache; `folder` the
    /// open project's, where the files Moody alone writes lie.
    pub fn load(&mut self, id: SourceId, file: PathBuf, hash: String, folder: Option<&Path>) {
        let own = folder.is_some_and(|folder| own_file(folder, &file));
        if self.jobs.send(Job { id, file, hash, own }).is_ok() {
            self.waiting += 1;
        }
    }

    /// The files that have finished since the last call.
    pub fn take(&mut self) -> Vec<Loaded> {
        let loaded: Vec<Loaded> = self.done.try_iter().collect();
        self.waiting -= loaded.len().min(self.waiting);
        loaded
    }
}

/// Whether `file` lies inside `folder`, with no `..` that could climb back out of it.
fn own_file(folder: &Path, file: &Path) -> bool {
    file.strip_prefix(folder).is_ok_and(|rest| moody_engine::own_source(&rest.to_string_lossy()))
}
