//! The sound of files that are not WAV: MPEG audio (`.mp3`, `.mp2`), the audio of MPEG-1
//! and MPEG-2 video (`.mpg`) and, on macOS, of MPEG-4 (`.mp4`, `.m4a`, `.mov`). The engine
//! reads WAV only, so an import converts such a file to a WAV in the project's `audio/`
//! (S-2), and the project keeps that: it plays the same wherever it is opened.
//!
//! MPEG audio is decoded by rusty_mp3, the same bytes on every machine. MPEG-4 audio is
//! AAC, for which there is no decoder of a licence Moody takes: the system's is used.

#[cfg(target_os = "macos")]
mod apple;
mod program;

use crate::Error;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

/// The kinds of file `kind` tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// MPEG audio on its own: Layer I, II or III.
    Mpeg,
    /// An MPEG-1 or MPEG-2 program stream: video, with its sound in MPEG audio.
    Program,
    /// An MPEG-4 or QuickTime file: AAC, as a rule beside video.
    Mpeg4,
}

/// The extensions an import converts, for the chooser: what this system can read.
pub fn extensions() -> Vec<&'static str> {
    let mut all = vec!["mp3", "mp2", "mp1", "mpa", "mpg", "mpeg", "m1v", "m2v", "mpe", "vob"];
    if cfg!(target_os = "macos") {
        all.extend(["mp4", "m4a", "m4v", "mov", "aac", "3gp"]);
    }
    all
}

/// Which kind of file `path` is; `None` for one this module does not read (a WAV among
/// them). The extension says whether it is one of these, its first bytes which: names lie
/// (WhatsApp writes MPEG-4 sound as `.mpeg`, and Reaper calls any of them video).
pub fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let named = match ext.as_str() {
        "mp3" | "mp2" | "mp1" | "mpa" | "mpga" => Kind::Mpeg,
        "mpg" | "mpeg" | "m1v" | "m2v" | "mpe" | "vob" | "m2p" => Kind::Program,
        "mp4" | "m4a" | "m4v" | "mov" | "aac" | "3gp" | "m4b" => Kind::Mpeg4,
        _ => return None,
    };
    let mut head = [0u8; 12];
    let read = File::open(path).and_then(|mut f| f.read_exact(&mut head));
    Some(if read.is_ok() { sniff(&head).unwrap_or(named) } else { named })
}

/// The kind the first bytes of a file say it is, where they say.
fn sniff(head: &[u8; 12]) -> Option<Kind> {
    match head {
        // An ISO media file (MP4, M4A, 3GP) or QuickTime's, which starts alike.
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [_, _, _, _, b'm', b'o', b'o', b'v', ..] => Some(Kind::Mpeg4),
        // A pack or a video sequence header; 0x47 starts a transport stream, which
        // `program` refuses by name.
        [0, 0, 1, 0xBA | 0xB3, ..] | [0x47, ..] => Some(Kind::Program),
        [b'I', b'D', b'3', ..] => Some(Kind::Mpeg),
        // A frame's sync: Layer I to III, or AAC in ADTS, whose layer bits are 00.
        [0xFF, b, ..] if b & 0xE0 == 0xE0 => Some(if b & 0x06 == 0 { Kind::Mpeg4 } else { Kind::Mpeg }),
        _ => None,
    }
}

/// The sound of a file as a WAV holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

impl Format {
    pub fn secs(&self) -> f64 {
        self.frames as f64 / self.rate.max(1) as f64
    }
}

/// The rate, channels and length of the sound in `path`. Decodes it, without keeping the
/// samples, where the length is not in the file: off the frame, as a drag over the window
/// reads it.
pub fn probe(path: &Path) -> Result<Format, Error> {
    let kind = kind(path).ok_or_else(|| refused(path, "is not a file Moody converts"))?;
    #[cfg(target_os = "macos")]
    if kind == Kind::Mpeg4 {
        return apple::probe(path);
    }
    let mut format = None;
    decode(path, kind, &mut |rate, channels, samples| {
        let f = format.get_or_insert(Format { rate, channels, frames: 0 });
        f.frames += (samples.len() / channels.max(1) as usize) as u64;
        Ok(())
    })?;
    format.ok_or_else(|| refused(path, "has no sound Moody can read"))
}

/// Writes the sound of `path` to a 32-bit float WAV at `to`, as recordings are. The file is
/// written beside `to` under another name and moved there once whole, so that a failed or
/// broken-off conversion leaves nothing a project could point at.
pub fn convert(path: &Path, to: &Path) -> Result<Format, Error> {
    let kind = kind(path).ok_or_else(|| refused(path, "is not a file Moody converts"))?;
    let part = to.with_extension("wav.part");
    let fail = |e: hound::Error| Error(format!("{}: {e}", to.display()));
    let mut writer: Option<hound::WavWriter<_>> = None;
    let mut format: Option<Format> = None;
    let result = decode(path, kind, &mut |rate, channels, samples| {
        if writer.is_none() {
            let spec =
                hound::WavSpec { channels, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
            writer = Some(hound::WavWriter::create(&part, spec).map_err(fail)?);
            format = Some(Format { rate, channels, frames: 0 });
        }
        let w = writer.as_mut().expect("made above");
        for s in samples {
            w.write_sample(*s).map_err(fail)?;
        }
        if let Some(f) = format.as_mut() {
            f.frames += (samples.len() / channels.max(1) as usize) as u64;
        }
        Ok(())
    });
    let finished = match (result, writer) {
        (Ok(()), Some(w)) => w.finalize().map_err(fail),
        (Ok(()), None) => Err(refused(path, "has no sound Moody can read")),
        (Err(e), _) => Err(e),
    };
    if let Err(e) = finished {
        std::fs::remove_file(&part).ok();
        return Err(e);
    }
    std::fs::rename(&part, to).map_err(|e| Error(format!("{}: {e}", to.display())))?;
    format.ok_or_else(|| refused(path, "has no sound Moody can read"))
}

/// The sound of `path` in memory: its rate, and a vector of samples per channel.
pub(crate) fn planar(path: &Path) -> Result<(u32, Vec<Vec<f32>>), Error> {
    let kind = kind(path).ok_or_else(|| refused(path, "is not a file Moody converts"))?;
    let mut sound: Option<(u32, Vec<Vec<f32>>)> = None;
    decode(path, kind, &mut |rate, channels, samples| {
        let count = channels.max(1) as usize;
        let (_, planes) = sound.get_or_insert_with(|| (rate, vec![Vec::new(); count]));
        for (c, plane) in planes.iter_mut().enumerate() {
            plane.extend(samples.iter().skip(c).step_by(count));
        }
        Ok(())
    })?;
    sound.ok_or_else(|| refused(path, "has no sound Moody can read"))
}

/// A free name for the WAV of `path` in `dir`: the file's own name, numbered when taken.
pub fn wav_path(dir: &Path, path: &Path) -> PathBuf {
    let stem = path.file_stem().map_or_else(|| "Import".to_string(), |s| s.to_string_lossy().into_owned());
    let mut to = dir.join(format!("{stem}.wav"));
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{stem} ({n}).wav"));
        n += 1;
    }
    to
}

/// Where decoded sound goes: its rate, its channels and a block of interleaved samples.
/// The first block sets the format; a stream that changes it midway is refused.
type Sink<'a> = dyn FnMut(u32, u16, &[f32]) -> Result<(), Error> + 'a;

fn decode(path: &Path, kind: Kind, sink: &mut Sink) -> Result<(), Error> {
    match kind {
        Kind::Mpeg => {
            let file = File::open(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
            let mut audio = MpegAudio::new(path, sink);
            let mut reader = BufReader::with_capacity(1 << 16, file);
            let mut block = vec![0u8; 1 << 16];
            loop {
                let n = reader.read(&mut block).map_err(|e| Error(format!("{}: {e}", path.display())))?;
                if n == 0 {
                    break;
                }
                audio.push(&block[..n])?;
            }
            audio.finish()
        }
        Kind::Program => program::decode(path, &mut MpegAudio::new(path, sink)),
        #[cfg(target_os = "macos")]
        Kind::Mpeg4 => apple::decode(path, sink),
        #[cfg(not(target_os = "macos"))]
        Kind::Mpeg4 => Err(refused(path, "is MPEG-4, whose sound Moody reads only on macOS for now")),
    }
}

/// MPEG audio in pieces, as a file or a program stream gives it, decoded into a sink.
struct MpegAudio<'a, 'b> {
    path: &'a Path,
    decoder: rusty_mp3::Mp3Decoder,
    sink: &'a mut Sink<'b>,
    format: Option<(u32, u16)>,
}

impl<'a, 'b> MpegAudio<'a, 'b> {
    fn new(path: &'a Path, sink: &'a mut Sink<'b>) -> Self {
        MpegAudio { path, decoder: rusty_mp3::Mp3Decoder::new(), sink, format: None }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.decoder.push(bytes);
        self.drain()
    }

    fn finish(mut self) -> Result<(), Error> {
        self.decoder.flush();
        self.drain()
    }

    fn drain(&mut self) -> Result<(), Error> {
        while let Ok(frame) = self.decoder.next_frame() {
            let format = (frame.sample_rate, frame.channels);
            match self.format {
                None => self.format = Some(format),
                Some(was) if was != format => {
                    let (rate, channels) = was;
                    let said = format!("changes from {rate} Hz, {channels} channels to {} Hz, {} midway", format.0, format.1);
                    return Err(refused(self.path, &said));
                }
                Some(_) => {}
            }
            (self.sink)(format.0, format.1, &frame.samples)?;
        }
        Ok(())
    }
}

fn refused(path: &Path, why: &str) -> Error {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    Error(format!("“{name}” {why}"))
}
