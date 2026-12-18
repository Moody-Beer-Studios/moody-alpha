//! What is worked out about a file beyond its peaks: its onsets (D-8) and its loudness in
//! steps (D-11), together, and cached beside the peaks by the file's content hash, so a
//! file that changes is analysed again and one that does not never is.

use crate::cache::CacheFiles;
use crate::levels::Levels;
use crate::onsets::{self, Onset};
use std::io;
use std::path::Path;

/// The version is in the magic: a cache of another detector does not match it, counts as
/// not cached, and is made again.
const MAGIC: &[u8; 8] = b"MDANLYS2";

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// The file's rate, which its frames count in.
    pub rate: u32,
    /// Every onset the detector found, however weak, in order.
    pub onsets: Vec<Onset>,
    pub levels: Levels,
}

impl Analysis {
    pub fn of(rate: u32, channels: &[impl AsRef<[f32]>]) -> Self {
        Self { rate, onsets: onsets::detect(rate, channels), levels: Levels::measure(rate, channels) }
    }

    /// The onsets at least `strength` strong whose frames are in `from..to`, in order.
    pub fn onsets_in(&self, from: u64, to: u64, strength: f32) -> impl Iterator<Item = &Onset> {
        let first = self.onsets.partition_point(|o| o.frame < from);
        self.onsets[first..].iter().take_while(move |o| o.frame < to).filter(move |o| o.strength >= strength)
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(32 + self.onsets.len() * 12 + self.levels.energies.len() * 4);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.rate.to_le_bytes());
        bytes.extend_from_slice(&(self.onsets.len() as u64).to_le_bytes());
        for onset in &self.onsets {
            bytes.extend_from_slice(&onset.frame.to_le_bytes());
            bytes.extend_from_slice(&onset.strength.to_le_bytes());
        }
        bytes.extend_from_slice(&self.levels.step.to_le_bytes());
        bytes.extend_from_slice(&(self.levels.energies.len() as u64).to_le_bytes());
        for e in &self.levels.energies {
            bytes.extend_from_slice(&e.to_le_bytes());
        }
        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(MAGIC)?;
        let mut take = |n: usize| -> Option<&[u8]> {
            let (head, tail) = rest.split_at_checked(n)?;
            rest = tail;
            Some(head)
        };
        let rate = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let count = usize::try_from(u64::from_le_bytes(take(8)?.try_into().ok()?)).ok()?;
        let mut onsets = Vec::with_capacity(count.min(1 << 20));
        for _ in 0..count {
            let frame = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let strength = f32::from_le_bytes(take(4)?.try_into().ok()?);
            onsets.push(Onset { frame, strength });
        }
        let step = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let count = usize::try_from(u64::from_le_bytes(take(8)?.try_into().ok()?)).ok()?;
        let mut energies = Vec::with_capacity(count.min(1 << 24));
        for _ in 0..count {
            energies.push(f32::from_le_bytes(take(4)?.try_into().ok()?));
        }
        (rest.is_empty() && step > 0).then_some(Self { rate, onsets, levels: Levels { step, energies } })
    }
}

#[derive(Clone, Debug)]
pub struct AnalysisCache {
    files: CacheFiles,
}

impl AnalysisCache {
    /// A cache inside `cache_dir`, beside the peaks; nothing is created until something
    /// is stored.
    pub fn new(cache_dir: &Path) -> Self {
        Self { files: CacheFiles::new(cache_dir.join("analysis"), "analysis") }
    }

    /// The cached analysis of the file with this content hash; anything unreadable counts
    /// as not cached.
    pub fn load(&self, hash: &str) -> Option<Analysis> {
        Analysis::from_bytes(&self.files.read(hash)?)
    }

    pub fn store(&self, hash: &str, analysis: &Analysis) -> io::Result<()> {
        self.files.write(hash, || analysis.to_bytes())
    }

    /// The analysis of a file, from the cache when it has it; returns whether it came from
    /// there. A cache that cannot be written is not an error.
    pub fn get(&self, hash: &str, rate: u32, channels: &[impl AsRef<[f32]>]) -> (Analysis, bool) {
        if let Some(analysis) = self.load(hash).filter(|a| a.rate == rate) {
            return (analysis, true);
        }
        let analysis = Analysis::of(rate, channels);
        let _ = self.store(hash, &analysis);
        (analysis, false)
    }
}
