//! The analysis cache. Results are stored outside the project, in the OS cache directory,
//! keyed by the content hash of the audio file (S-3): they survive moving or renaming the
//! project, are shared between projects, and deleting them loses nothing but time.

use crate::Peaks;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The version is in the magic: files of an older layout (`MDPEAKS1`, one merged channel)
/// do not match it, count as not cached and are rebuilt.
const MAGIC: &[u8; 8] = b"MDPEAKS2";

/// The hash of a file's contents, as hex.
pub fn content_hash(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hasher.finalize().to_hex().to_string());
        }
        hasher.update(&buffer[..n]);
    }
}

/// Where the cache lives when nothing else is configured.
pub fn default_cache_dir() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") {
        home().join("Library/Caches/Moody")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Moody/Cache")
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".cache")).join("moody")
    }
}

/// Files of one analysis format. Each writer stages its own file beside the published result.
#[derive(Clone, Debug)]
pub(crate) struct CacheFiles {
    dir: PathBuf,
    extension: &'static str,
}

impl CacheFiles {
    pub(crate) fn new(dir: PathBuf, extension: &'static str) -> Self {
        Self { dir, extension }
    }

    fn path(&self, hash: &str) -> Option<PathBuf> {
        // Old projects and tests also use keys other than hex digests. Keep a key within this folder.
        (Path::new(hash).file_name()? == hash).then(|| self.dir.join(format!("{hash}.{}", self.extension)))
    }

    pub(crate) fn read(&self, hash: &str) -> Option<Vec<u8>> {
        fs::read(self.path(hash)?).ok()
    }

    pub(crate) fn write(&self, hash: &str, bytes: impl FnOnce() -> Vec<u8>) -> io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let Some(target) = self.path(hash) else { return Ok(()) };
        fs::create_dir_all(&self.dir)?;
        let (scratch, mut file) = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let scratch = self.dir.join(format!(".cache-{}-{id}.tmp", std::process::id()));
            match fs::File::create_new(&scratch) {
                Ok(file) => break (scratch, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let written = file.write_all(&bytes());
        drop(file);
        let result = written.and_then(|()| fs::rename(&scratch, target));
        if result.is_err() {
            let _ = fs::remove_file(scratch);
        }
        result
    }
}

#[derive(Clone, Debug)]
pub struct PeakCache {
    files: CacheFiles,
}

impl PeakCache {
    /// A cache inside `cache_dir`; nothing is created until something is stored.
    pub fn new(cache_dir: &Path) -> Self {
        Self { files: CacheFiles::new(cache_dir.join("peaks"), "peaks") }
    }

    /// The cached peaks of the file with this content hash. Anything unreadable counts
    /// as not cached.
    pub fn load(&self, hash: &str) -> Option<Peaks> {
        let bytes = self.files.read(hash)?;
        let body = bytes.strip_prefix(MAGIC)?;
        let (header, values) = body.split_at_checked(16)?;
        let channels = u64::from_le_bytes(header[..8].try_into().ok()?) as usize;
        let count = u64::from_le_bytes(header[8..].try_into().ok()?) as usize;
        if channels == 0 || values.len() != channels.checked_mul(count)?.checked_mul(8)? {
            return None;
        }
        let value = |bytes: &[u8]| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let pairs = values.as_chunks::<8>().0;
        let bases = (0..channels)
            .map(|c| pairs[c * count..(c + 1) * count].iter().map(|pair| (value(&pair[..4]), value(&pair[4..]))).collect())
            .collect();
        Some(Peaks::from_bases(bases))
    }

    pub fn store(&self, hash: &str, peaks: &Peaks) -> io::Result<()> {
        self.files.write(hash, || {
            let count = peaks.bases().next().map_or(0, <[_]>::len);
            let mut bytes = Vec::with_capacity(24 + peaks.channel_count() * count * 8);
            bytes.extend_from_slice(MAGIC);
            bytes.extend_from_slice(&(peaks.channel_count() as u64).to_le_bytes());
            bytes.extend_from_slice(&(count as u64).to_le_bytes());
            for base in peaks.bases() {
                for (lo, hi) in base {
                    bytes.extend_from_slice(&lo.to_le_bytes());
                    bytes.extend_from_slice(&hi.to_le_bytes());
                }
            }
            bytes
        })
    }

    /// The peaks of a file, from the cache when it has them. Returns whether they came
    /// from the cache. A cache that cannot be written is not an error: the peaks are
    /// simply built again next time.
    pub fn get(&self, hash: &str, rate: u32, channels: &[impl AsRef<[f32]>]) -> (Peaks, bool) {
        if let Some(peaks) = self.load(hash) {
            return (peaks, true);
        }
        let peaks = Peaks::build(rate, channels);
        let _ = self.store(hash, &peaks);
        (peaks, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_writers_publish_only_complete_cache_entries() {
        let dir = std::env::temp_dir().join(format!("moody-cache-writers-{}", std::process::id()));
        let files = CacheFiles::new(dir.clone(), "analysis");
        files.write("song", || vec![1; 16]).unwrap();

        // Another worker finishes while the first one still has its staging file open.
        files
            .write("song", || {
                assert_eq!(files.read("song"), Some(vec![1; 16]));
                std::thread::scope(|s| s.spawn(|| files.write("song", || vec![2; 32])).join().unwrap().unwrap());
                assert_eq!(files.read("song"), Some(vec![2; 32]));
                vec![3; 8]
            })
            .unwrap();

        assert_eq!(files.read("song"), Some(vec![3; 8]));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
