//! The samples of a project's sources, shared with the audio thread. A source is not
//! decoded into memory: its 32-bit float samples are a file mapped into memory, a channel
//! after the other, and the system keeps in memory only what is read (ARCHITECTURE §7).
//!
//! - A mono 32-bit float WAV, as a mono take is recorded, is that already: when it is the
//!   project's own (inside its folder, which Moody alone writes: SPEC S-2) it is mapped as
//!   it lies, and nothing is written. One elsewhere (a REAPER project's, opened in place)
//!   may be rewritten or cut short by another program while mapped, which would crash
//!   Moody: it goes through the cache like anything else.
//! - Anything else (an interleaved WAV, samples as integers, FLAC, MPEG audio) is decoded
//!   once into a file of the cache (`AudioCache`), named by the hash of the source's
//!   contents as its peaks are, and that is mapped. Opening the project again decodes
//!   nothing.
//!
//! Sound made in memory (a test's, a generated one, a file that could not be cached) is an
//! `Audio` all the same: `Audio::new`. The audio thread never waits for the disk: the
//! reader (`reader.rs`) has what plays next in memory before it is read (SPEC B-5).

use crate::Error;
use memmap2::{Mmap, MmapMut};
use moody_analysis::Sung;
use moody_model::{Project, SourceId};
use std::collections::HashMap;
use std::io::Read;
use std::ops::{Deref, Range};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The samples of one channel: in memory, or a stretch of a mapped file. Read as a slice
/// either way, so a reader never knows which.
#[derive(Clone)]
pub struct Samples(Held);

#[derive(Clone)]
enum Held {
    Owned(Vec<f32>),
    /// `frames` samples from byte `at` of the file, which is a multiple of four.
    Mapped {
        map: Arc<Mmap>,
        at: usize,
        frames: usize,
    },
}

impl Samples {
    /// Whether these are read from a mapped file.
    pub fn mapped(&self) -> bool {
        matches!(self.0, Held::Mapped { .. })
    }

    /// Drops what comes after the first `frames`, and the memory it took.
    pub fn truncate(&mut self, frames: usize) {
        match &mut self.0 {
            Held::Owned(v) => {
                v.truncate(frames);
                v.shrink_to_fit();
            }
            Held::Mapped { frames: have, .. } => *have = frames.min(*have),
        }
    }

    /// Has the frames of `range` in memory when this returns, where they are a mapped
    /// file's: the system is told they are wanted, then each page is read. May wait for
    /// the disk, so never on the audio thread.
    pub(crate) fn fetch(&self, range: Range<usize>) {
        let Held::Mapped { map, at, frames } = &self.0 else { return };
        let (from, to) = (range.start.min(*frames), range.end.min(*frames));
        if from >= to {
            return;
        }
        let (first, len) = (at + from * 4, (to - from) * 4);
        #[cfg(unix)]
        let _ = map.advise_range(memmap2::Advice::WillNeed, first, len);
        let bytes = &map[first..first + len];
        let mut sum = 0u8;
        for i in (0..len).step_by(PAGE).chain([len - 1]) {
            sum ^= bytes[i];
        }
        std::hint::black_box(sum);
    }
}

/// The smallest page of the systems Moody runs on: a larger one is read more than once.
const PAGE: usize = 4096;

impl Deref for Samples {
    type Target = [f32];

    #[inline]
    fn deref(&self) -> &[f32] {
        match &self.0 {
            Held::Owned(v) => v,
            // SAFETY: within the map, aligned and little-endian: checked where it was made
            // (`mapped_channels`). The file is never written while it is mapped: a cache
            // file is moved into place whole, and only the project's own sources are mapped
            // as they lie (`own_source`), which Moody does not change (S-2).
            Held::Mapped { map, at, frames } => unsafe {
                std::slice::from_raw_parts(map.as_ptr().add(*at).cast::<f32>(), *frames)
            },
        }
    }
}

impl<'a> IntoIterator for &'a Samples {
    type Item = &'a f32;
    type IntoIter = std::slice::Iter<'a, f32>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl AsRef<[f32]> for Samples {
    fn as_ref(&self) -> &[f32] {
        self
    }
}

impl From<Vec<f32>> for Samples {
    fn from(samples: Vec<f32>) -> Self {
        Samples(Held::Owned(samples))
    }
}

impl PartialEq for Samples {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl PartialEq<Vec<f32>> for Samples {
    fn eq(&self, other: &Vec<f32>) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for Samples {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} frames{}", self.len(), if self.mapped() { ", mapped" } else { "" })
    }
}

/// The channels of `map`, each `frames` samples, one after the other from byte `at`. None
/// where the map cannot be read as samples: too short, not aligned, or on a machine that
/// keeps its numbers the other way round.
fn mapped_channels(map: Mmap, at: usize, count: usize, frames: usize) -> Option<Vec<Samples>> {
    let bytes = count.checked_mul(frames)?.checked_mul(4)?;
    let fits = at.checked_add(bytes)? <= map.len() && (map.as_ptr() as usize + at).is_multiple_of(align_of::<f32>());
    if !fits || cfg!(target_endian = "big") {
        return None;
    }
    let map = Arc::new(map);
    Some((0..count).map(|c| Samples(Held::Mapped { map: map.clone(), at: at + c * frames * 4, frames })).collect())
}

/// The samples of one audio file, channel by channel.
pub struct Audio {
    pub rate: u32,
    pub channels: Vec<Samples>,
}

impl Audio {
    /// Sound held in memory, one vector per channel.
    pub fn new(rate: u32, channels: Vec<Vec<f32>>) -> Self {
        Self { rate, channels: channels.into_iter().map(Samples::from).collect() }
    }

    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, |c| c.len())
    }

    pub fn secs(&self) -> f64 {
        self.frames() as f64 / self.rate as f64
    }

    /// Whether the samples are read from a mapped file, not held in memory.
    pub fn mapped(&self) -> bool {
        self.channels.iter().any(Samples::mapped)
    }

    /// The channels as vectors, copied where they are a mapped file's.
    pub fn into_vecs(self) -> Vec<Vec<f32>> {
        let vec = |c: Samples| match c.0 {
            Held::Owned(v) => v,
            Held::Mapped { .. } => c.to_vec(),
        };
        self.channels.into_iter().map(vec).collect()
    }

    /// The sample rate, channel count and length in frames of a WAV file, read from its
    /// header without decoding it.
    pub fn probe_wav(path: &Path) -> Result<(u32, u16, u64), Error> {
        let reader = hound::WavReader::open(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
        let spec = reader.spec();
        Ok((spec.sample_rate, spec.channels, reader.duration() as u64))
    }

    /// Decodes a WAV file into memory. A project's sources are opened through an
    /// `AudioCache` instead, which maps them.
    pub fn load_wav(path: &Path) -> Result<Audio, Error> {
        let wav = Wav::open(path)?;
        let mut channels = vec![Vec::with_capacity(wav.frames); wav.count];
        let rate = wav.rate;
        wav.decode(&mut |c, _, samples| channels[c].extend_from_slice(samples))?;
        Ok(Audio::new(rate, channels))
    }

    /// Decodes a file of any kind Moody reads into memory: a WAV, or what `decode` converts.
    pub fn load(path: &Path) -> Result<Audio, Error> {
        match kind(path) {
            Kind::Wav => Self::load_wav(path),
            Kind::Other => crate::decode::planar(path).map(|(rate, channels)| Audio::new(rate, channels)),
        }
    }
}

enum Kind {
    Wav,
    Other,
}

fn kind(path: &Path) -> Kind {
    if crate::decode::kind(path).is_some() { Kind::Other } else { Kind::Wav }
}

/// A WAV file opened: what its header says, and where its samples lie.
struct Wav {
    path: PathBuf,
    rate: u32,
    count: usize,
    frames: usize,
    /// Bytes a sample.
    width: usize,
    bits: u16,
    float: bool,
    /// Where the samples start in the file, bytes.
    at: u64,
}

impl Wav {
    fn open(path: &Path) -> Result<Self, Error> {
        let fail = |e: hound::Error| Error(format!("{}: {e}", path.display()));
        let reader = hound::WavReader::open(path).map_err(fail)?;
        let spec = reader.spec();
        let count = spec.channels.max(1) as usize;
        let frames = reader.len() as usize / count;
        let (width, at) = layout(path).map_err(|e| fail(e.into()))?;
        let float = spec.sample_format == hound::SampleFormat::Float;
        Ok(Self { path: path.into(), rate: spec.sample_rate, count, frames, width, bits: spec.bits_per_sample, float, at })
    }

    /// Whether the file is its one channel's samples as the engine reads them.
    fn plain(&self) -> bool {
        self.float && self.width == 4 && self.bits == 32 && self.count == 1
    }

    /// Decodes the file in blocks: `sink` is given each channel's samples of a block, with
    /// the channel and the frame they start at. Read in blocks straight from the bytes:
    /// hound's reader, a call a sample, took ten seconds for a song's gigabyte of sources.
    fn decode(&self, sink: &mut dyn FnMut(usize, usize, &[f32])) -> Result<(), Error> {
        let fail = |e: std::io::Error| Error(format!("{}: {e}", self.path.display()));
        let scale = 1.0 / (1u64 << (self.bits.clamp(1, 32) - 1)) as f32;
        let decode: fn(&[u8], f32) -> f32 = match (self.float, self.width, self.bits) {
            (true, 4, 32) => |b, _| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            (false, 1, 8) => |b, scale| (b[0] as i32 - 128) as f32 * scale,
            (false, 2, 16) => |b, scale| i16::from_le_bytes([b[0], b[1]]) as f32 * scale,
            (false, 3, 24) => |b, scale| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 * scale,
            (false, 4, 24) => |b, scale| (i32::from_le_bytes([b[0], b[1], b[2], b[3]]) << 8 >> 8) as f32 * scale,
            (false, 4, 32) => |b, scale| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 * scale,
            _ => return Err(fail(std::io::Error::new(std::io::ErrorKind::Unsupported, "a format Moody does not read"))),
        };
        const BLOCK_FRAMES: usize = 16_384;
        let (count, width) = (self.count, self.width);
        let mut file = std::fs::File::open(&self.path).map_err(fail)?;
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(self.at)).map_err(fail)?;
        let mut block = vec![0u8; BLOCK_FRAMES * count * width];
        let mut samples = vec![0.0f32; BLOCK_FRAMES];
        let mut done = 0;
        while done < self.frames {
            let n = (self.frames - done).min(BLOCK_FRAMES);
            let bytes = &mut block[..n * count * width];
            file.read_exact(bytes).map_err(fail)?;
            for c in 0..count {
                for (s, frame) in samples.iter_mut().zip(bytes[c * width..].chunks(width * count)) {
                    *s = decode(&frame[..width], scale);
                }
                sink(c, done, &samples[..n]);
            }
            done += n;
        }
        Ok(())
    }
}

/// The bytes each sample of a WAV file takes, from its `fmt ` chunk (24-bit samples are
/// stored in three bytes or four, which hound does not tell), and where its samples start.
fn layout(path: &Path) -> std::io::Result<(usize, u64)> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "no fmt chunk");
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff)?;
    let (mut at, mut width) = (12u64, None);
    loop {
        let mut head = [0u8; 8];
        file.read_exact(&mut head)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        at += 8;
        if &head[..4] == b"data" {
            return Ok((width.ok_or_else(bad)?, at));
        }
        // Chunks are padded to an even length.
        let mut skip = len as i64 + (len & 1) as i64;
        if &head[..4] == b"fmt " {
            let mut fmt = [0u8; 14];
            file.read_exact(&mut fmt)?;
            let channels = u16::from_le_bytes([fmt[2], fmt[3]]).max(1);
            let align = u16::from_le_bytes([fmt[12], fmt[13]]);
            width = Some((align / channels) as usize).filter(|w| *w > 0);
            skip -= 14;
        }
        file.seek_relative(skip)?;
        at += len as u64 + (len & 1) as u64;
    }
}

/// The cache of decoded audio: a file per source that is not samples as the engine reads
/// them, named by the hash of the source's contents, in the cache folder beside the peaks
/// (S-3). A file is the header, then every channel's 32-bit float samples, a channel after
/// the other. Deleting them loses nothing but the time to decode again.
#[derive(Clone, Debug)]
pub struct AudioCache {
    dir: PathBuf,
    decoded: Arc<AtomicU64>,
}

/// The version is in the magic: a file of another layout counts as not cached.
const MAGIC: &[u8; 8] = b"MDAUDIO1";
/// The magic, the rate and the channels (32 bits each) and the frames (64).
const HEADER: usize = 24;

impl AudioCache {
    /// A cache inside `cache_dir`; nothing is created until something is decoded.
    pub fn new(cache_dir: &Path) -> Self {
        Self { dir: cache_dir.join("audio"), decoded: Arc::default() }
    }

    /// How many files this cache (and its clones) has decoded since it was made: none for
    /// a project whose sources were all opened before.
    pub fn decoded(&self) -> u64 {
        self.decoded.load(Relaxed)
    }

    /// Where the decoded sound of the source with this content hash is kept; none for a
    /// hash that is no file name.
    pub fn file(&self, hash: &str) -> Option<PathBuf> {
        (!hash.is_empty() && Path::new(hash).file_name()? == hash).then(|| self.dir.join(format!("{hash}.f32")))
    }

    /// The samples of the file at `path`, whose contents hash to `hash` (hashed here when
    /// that is empty): mapped as it lies when it is a mono float WAV and `own` (the
    /// project's, see `own_source`), from the cache otherwise, decoded into it first when it
    /// is not there. Where the cache cannot be written or mapped, the file is decoded into
    /// memory as it always was.
    pub fn open(&self, path: &Path, hash: &str, own: bool) -> Result<Audio, Error> {
        let wav = match kind(path) {
            Kind::Wav => Some(Wav::open(path)?),
            _ => None,
        };
        if let Some(audio) = wav.as_ref().filter(|w| own && w.plain()).and_then(direct) {
            return Ok(audio);
        }
        let hashed;
        let hash = match hash {
            "" => {
                hashed = moody_analysis::content_hash(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
                &hashed
            }
            hash => hash,
        };
        let Some(file) = self.file(hash) else { return Audio::load(path) };
        // What the header of a WAV says must be what the cache holds: a hash that is not
        // the file's (a file changed under a project) is decoded again.
        let fits = |a: &Audio| wav.as_ref().is_none_or(|w| (a.rate, a.channels.len(), a.frames()) == (w.rate, w.count, w.frames));
        if let Some(audio) = map_cached(&file).filter(fits) {
            return Ok(audio);
        }
        self.decoded.fetch_add(1, Relaxed);
        let written = match &wav {
            Some(wav) => self.write(&file, wav.rate, wav.count, wav.frames, &mut |planes| {
                let frames = wav.frames;
                wav.decode(&mut |c, at, samples| planes[c * frames + at..][..samples.len()].copy_from_slice(samples))
            }),
            None => {
                let audio = Audio::load(path)?;
                let frames = audio.frames();
                let written = self.write(&file, audio.rate, audio.channels.len(), frames, &mut |planes| {
                    for (plane, channel) in planes.chunks_mut(frames.max(1)).zip(&audio.channels) {
                        plane.copy_from_slice(channel);
                    }
                    Ok(())
                });
                if written.is_err() {
                    return Ok(audio);
                }
                written
            }
        };
        match written.ok().and_then(|()| map_cached(&file)) {
            Some(audio) => Ok(audio),
            None => Audio::load(path),
        }
    }

    /// Writes a cache file: `fill` is given the samples to fill, every channel's `frames`
    /// after the other. Written under a hidden name and moved into place once whole, so
    /// that a file there is never half a file, and one that is mapped is never written.
    fn write(
        &self,
        to: &Path,
        rate: u32,
        count: usize,
        frames: usize,
        fill: &mut dyn FnMut(&mut [f32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let fail = |e: std::io::Error| Error(format!("{}: {e}", to.display()));
        std::fs::create_dir_all(&self.dir).map_err(fail)?;
        let scratch = self.dir.join(format!(".audio-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        let result = (|| {
            let file = std::fs::File::options().read(true).write(true).create_new(true).open(&scratch).map_err(fail)?;
            let samples = count * frames;
            file.set_len((HEADER + samples * 4) as u64).map_err(fail)?;
            // SAFETY: nobody else writes the file: its name is this process's own.
            let mut map = unsafe { MmapMut::map_mut(&file) }.map_err(fail)?;
            let (header, body) = map.split_at_mut(HEADER);
            header[..8].copy_from_slice(MAGIC);
            header[8..12].copy_from_slice(&rate.to_le_bytes());
            header[12..16].copy_from_slice(&(count as u32).to_le_bytes());
            header[16..].copy_from_slice(&(frames as u64).to_le_bytes());
            if cfg!(target_endian = "big") {
                return Err(Error("the cache is kept little-endian".into()));
            }
            // SAFETY: the map starts on a page and the header is a multiple of four long, and
            // `samples` floats is what the file was given room for after the header.
            let planes = unsafe { std::slice::from_raw_parts_mut(body.as_mut_ptr().cast::<f32>(), samples) };
            fill(planes)?;
            map.flush().map_err(fail)?;
            drop(map);
            drop(file);
            std::fs::rename(&scratch, to).map_err(fail)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&scratch);
        }
        result
    }
}

/// A mono float WAV, mapped as it lies; none when it cannot be (then it is cached).
/// Whether a source's path, as the project has it, lies inside the project's folder: a file
/// only Moody writes (SPEC S-2), which may be mapped as it lies. An absolute path, or one
/// that climbs out, is another program's to change.
pub fn own_source(path: &str) -> bool {
    Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
}

fn direct(wav: &Wav) -> Option<Audio> {
    let file = std::fs::File::open(&wav.path).ok()?;
    // SAFETY: the file is the project's own (`own_source`), which nothing but Moody writes,
    // and Moody does not while a project has it (S-2).
    let map = unsafe { Mmap::map(&file) }.ok()?;
    let channels = mapped_channels(map, usize::try_from(wav.at).ok()?, 1, wav.frames)?;
    Some(Audio { rate: wav.rate, channels })
}

/// The cache file at `path`, mapped; none when it is not there or not whole.
fn map_cached(path: &Path) -> Option<Audio> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: a cache file is moved into place whole and never written again.
    let map = unsafe { Mmap::map(&file) }.ok()?;
    let header = map.get(..HEADER)?.strip_prefix(MAGIC)?;
    let rate = u32::from_le_bytes(header[..4].try_into().ok()?);
    let count = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    let frames = usize::try_from(u64::from_le_bytes(header[8..].try_into().ok()?)).ok()?;
    if count == 0 || map.len() != HEADER + count.checked_mul(frames)?.checked_mul(4)? {
        return None;
    }
    Some(Audio { rate, channels: mapped_channels(map, HEADER, count, frames)? })
}

/// Writes interleaved stereo as a 32-bit float WAV.
pub fn save_wav(path: &Path, rate: u32, interleaved: &[f32]) -> Result<(), Error> {
    let fail = |e: hound::Error| Error(format!("{}: {e}", path.display()));
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut writer = hound::WavWriter::create(path, spec).map_err(fail)?;
    for s in interleaved {
        writer.write_sample(*s).map_err(fail)?;
    }
    writer.finalize().map_err(fail)
}

/// The audio of a project's sources, and what is sung in them as far as it is found (16a):
/// what a tuned item is shifted from. Cheap to clone: the samples are shared.
#[derive(Clone, Default)]
pub struct Media {
    audio: HashMap<SourceId, Arc<Audio>>,
    sung: HashMap<SourceId, Arc<Sung>>,
}

impl Media {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, id: SourceId, audio: Audio) {
        self.audio.insert(id, Arc::new(audio));
    }

    pub fn get(&self, id: SourceId) -> Option<&Arc<Audio>> {
        self.audio.get(&id)
    }

    /// The pitch and notes of a source, once found: until then its tuned items play as sung.
    pub fn set_sung(&mut self, id: SourceId, sung: Arc<Sung>) {
        self.sung.insert(id, sung);
    }

    pub fn sung(&self, id: SourceId) -> Option<&Arc<Sung>> {
        self.sung.get(&id)
    }

    /// Loads every source that is not loaded yet into memory; relative paths are looked up
    /// in `folder`. Returns the sources that could not be read, which will play as silence.
    pub fn load(&mut self, project: &Project, folder: &Path) -> Vec<(SourceId, Error)> {
        self.load_with(project, folder, |path, _, _| Audio::load_wav(path))
    }

    /// As `load`, with every source mapped through `cache` instead of decoded into memory.
    pub fn open(&mut self, project: &Project, folder: &Path, cache: &AudioCache) -> Vec<(SourceId, Error)> {
        self.load_with(project, folder, |path, hash, own| cache.open(path, hash, own))
    }

    fn load_with(
        &mut self,
        project: &Project,
        folder: &Path,
        read: impl Fn(&Path, &str, bool) -> Result<Audio, Error>,
    ) -> Vec<(SourceId, Error)> {
        let mut missing = Vec::new();
        for source in &project.sources {
            if self.audio.contains_key(&source.id) {
                continue;
            }
            match read(&folder.join(&source.path), &source.hash, own_source(&source.path)) {
                Ok(audio) => self.insert(source.id, audio),
                Err(e) => missing.push((source.id, e)),
            }
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What hound's own reader makes of a file, as `load_wav` did before it read in blocks.
    fn by_hound(path: &Path) -> Vec<Vec<f32>> {
        let mut reader = hound::WavReader::open(path).unwrap();
        let spec = reader.spec();
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader.samples::<f32>().map(Result::unwrap).collect(),
            hound::SampleFormat::Int => {
                let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
                reader.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect()
            }
        };
        let count = spec.channels as usize;
        (0..count).map(|c| samples.iter().skip(c).step_by(count).copied().collect()).collect()
    }

    #[test]
    fn every_kind_of_wav_reads_as_hound_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        // More frames than a block, so that a block boundary and a short last block are read.
        let frames = 40_000;
        let formats = [
            (hound::SampleFormat::Int, 8, 1),
            (hound::SampleFormat::Int, 16, 2),
            (hound::SampleFormat::Int, 24, 3),
            (hound::SampleFormat::Int, 24, 4),
            (hound::SampleFormat::Int, 32, 4),
            (hound::SampleFormat::Float, 32, 4),
        ];
        for (format, bits, bytes) in formats {
            for channels in [1u16, 2, 3] {
                let path = dir.path().join(format!("{format:?}-{bits}-{bytes}-{channels}.wav"));
                let spec = hound::WavSpec { channels, sample_rate: 44_100, bits_per_sample: bits, sample_format: format };
                let ex = hound::WavSpecEx { spec, bytes_per_sample: bytes };
                let mut writer =
                    hound::WavWriter::new_with_spec_ex(std::io::BufWriter::new(std::fs::File::create(&path).unwrap()), ex)
                        .unwrap();
                let peak = ((1i64 << (bits - 1)) - 1) as f64;
                for n in 0..frames * channels as usize {
                    // Full scale both ways, and every sign.
                    let x = ((n as f64 * 0.37).sin() * 1.02).clamp(-1.0, 1.0);
                    match format {
                        hound::SampleFormat::Float => writer.write_sample(x as f32).unwrap(),
                        hound::SampleFormat::Int => writer.write_sample((x * peak).round() as i32).unwrap(),
                    }
                }
                writer.finalize().unwrap();
                let audio = Audio::load_wav(&path).unwrap();
                assert_eq!(audio.rate, 44_100);
                assert_eq!(audio.frames(), frames);
                assert!(audio.channels == by_hound(&path), "{} reads otherwise than hound reads it", path.display());
            }
        }
    }

    #[test]
    fn a_wav_cut_short_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("short.wav");
        let spec =
            hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        (0..20_000).for_each(|n| writer.write_sample(n as i16).unwrap());
        writer.finalize().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 1000]).unwrap();
        let e = Audio::load_wav(&path).err().expect("a file cut short does not load");
        assert!(e.0.contains("short.wav"), "{}", e.0);
    }
}
