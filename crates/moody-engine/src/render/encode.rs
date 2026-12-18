//! Writing what a render makes to a file as it comes: WAV through hound (what recordings
//! are written with), FLAC through flacenc a frame at a time, so that a long render never
//! sits in memory whole, MP3 through rusty_mp3 a packet at a time. Samples are cut down to
//! integers here, with TPDF dither when asked, and what is written is measured as it goes
//! (BS.1770 loudness and true peak); an MP3 is measured as it decodes again, since encoding
//! moves its peaks.

use super::run::Reading;
use super::{Channels, Depth, Format};
use flacenc::component::{BitRepr, Stream, StreamInfo};
use flacenc::error::Verify;
use flacenc::source::{Context, Fill, FrameBuf};
use moody_dsp::loudness::Loudness;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// Frames asked of the render at a time; a FLAC frame is this long too.
const CHUNK: usize = 4096;

/// What feeds an encoder: fills the start of `l` and `r` and says how many frames it gave,
/// 0 at the end, `None` when the render was cancelled.
pub(crate) type Feed<'a> = dyn FnMut(&mut [f32], &mut [f32]) -> Option<usize> + 'a;

/// How a file is to be written.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spec {
    pub format: Format,
    pub depth: Depth,
    pub channels: Channels,
    pub rate: u32,
    pub dither: bool,
    /// Where the dither's noise starts (`Planned::seed`).
    pub seed: u64,
    /// An MP3's bitrate, kbps.
    pub bitrate: u32,
}

/// A float sample to an integer of `bits`, with triangular dither of one step each way when
/// asked: what is left of the rounding is then noise that does not follow the signal, so a
/// quiet fade keeps going down into the noise instead of breaking up. The noise comes from
/// the file's seed, so the same render writes the same bytes.
struct Quantise {
    scale: f64,
    lo: f64,
    hi: f64,
    dither: Option<u64>,
}

impl Quantise {
    /// Mixed into every seed: xorshift must never start from 0.
    const SEED: u64 = 0x4d6f_6f64_7952_6e64;

    fn new(bits: u32, dither: bool, seed: u64) -> Self {
        let scale = (1u64 << (bits - 1)) as f64;
        let state = (seed ^ Self::SEED).max(1);
        Quantise { scale, lo: -scale, hi: scale - 1.0, dither: dither.then_some(state) }
    }

    /// A number from 0 up to 1 (xorshift64*).
    fn uniform(state: &mut u64) -> f64 {
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn sample(&mut self, x: f32) -> i32 {
        let mut v = x as f64 * self.scale;
        if let Some(state) = &mut self.dither {
            v += Self::uniform(state) - Self::uniform(state);
        }
        v.round().clamp(self.lo, self.hi) as i32
    }
}

/// Writes the file at `path` from `feed`, and says how loud it is. Returns `Ok(None)` when
/// the render was cancelled, leaving the file to the caller to remove.
pub(crate) fn write(path: &Path, spec: Spec, feed: &mut Feed) -> Result<Option<Reading>, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    match spec.format {
        Format::Wav => wav(path, spec, feed).map_err(|e| fail(&e)),
        Format::Flac => flac(path, spec, feed).map_err(|e| fail(&e)),
        Format::Mp3 => mp3(path, spec, feed).map_err(|e| fail(&e)),
    }
}

/// Calls `each` with the frames of `feed` as they come, one channel or two as the spec says,
/// and measures them as they are written: a mono file as one channel, as BS.1770 counts it.
fn pump(spec: Spec, feed: &mut Feed, mut each: impl FnMut(&[f32]) -> Result<(), String>) -> Result<Option<Reading>, String> {
    let (mut l, mut r) = (vec![0.0f32; CHUNK], vec![0.0f32; CHUNK]);
    let mut frames = vec![0.0f32; CHUNK * 2];
    let silence = vec![0.0f32; CHUNK];
    let mut meter = Loudness::new(spec.rate as f64);
    loop {
        let Some(n) = feed(&mut l, &mut r) else { return Ok(None) };
        if n == 0 {
            return Ok(Some(Reading { integrated: meter.integrated(), true_peak: meter.true_peak() }));
        }
        match spec.channels {
            Channels::Stereo => meter.add(&l[..n], &r[..n]),
            Channels::Mono => {
                for i in 0..n {
                    l[i] = 0.5 * (l[i] + r[i]);
                }
                meter.add(&l[..n], &silence[..n])
            }
        };
        let out = match spec.channels {
            Channels::Stereo => {
                for i in 0..n {
                    frames[2 * i] = l[i];
                    frames[2 * i + 1] = r[i];
                }
                &frames[..2 * n]
            }
            Channels::Mono => &l[..n],
        };
        each(out)?;
    }
}

fn wav(path: &Path, spec: Spec, feed: &mut Feed) -> Result<Option<Reading>, String> {
    let format = if spec.depth == Depth::Float32 { hound::SampleFormat::Float } else { hound::SampleFormat::Int };
    let wav = hound::WavSpec {
        channels: spec.channels.count() as u16,
        sample_rate: spec.rate,
        bits_per_sample: spec.depth.bits() as u16,
        sample_format: format,
    };
    let mut writer = hound::WavWriter::create(path, wav).map_err(|e| e.to_string())?;
    let mut quantise = Quantise::new(spec.depth.bits().min(24), spec.dither, spec.seed);
    let done = pump(spec, feed, |samples| {
        let result = match spec.depth {
            Depth::Float32 => samples.iter().try_for_each(|s| writer.write_sample(*s)),
            Depth::Int16 => samples.iter().try_for_each(|s| writer.write_sample(quantise.sample(*s) as i16)),
            Depth::Int24 => samples.iter().try_for_each(|s| writer.write_sample(quantise.sample(*s))),
        };
        result.map_err(|e| e.to_string())
    })?;
    writer.finalize().map_err(|e| e.to_string())?;
    Ok(done)
}

/// The stream's start: `fLaC` and its STREAMINFO, written again at the end with the totals.
fn flac_header(info: &StreamInfo) -> Result<Vec<u8>, String> {
    let stream = Stream::with_stream_info(info.clone());
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| format!("{e:?}"))?;
    Ok(sink.as_slice().to_vec())
}

fn flac(path: &Path, spec: Spec, feed: &mut Feed) -> Result<Option<Reading>, String> {
    let (channels, bits) = (spec.channels.count(), spec.depth.bits() as usize);
    let config = flacenc::config::Encoder::default().into_verified().map_err(|(_, e)| format!("{e:?}"))?;
    let mut info = StreamInfo::new(spec.rate as usize, channels, bits).map_err(|e| format!("{e:?}"))?;
    let mut file = BufWriter::new(File::create(path).map_err(|e| e.to_string())?);
    let header = flac_header(&info)?;
    file.write_all(&header).map_err(|e| e.to_string())?;
    let mut quantise = Quantise::new(bits as u32, spec.dither, spec.seed);
    let mut buf = FrameBuf::with_size(channels, CHUNK).map_err(|e| format!("{e:?}"))?;
    let mut context = Context::new(bits, channels);
    let mut ints = Vec::with_capacity(CHUNK * channels);
    let mut sink = flacenc::bitsink::ByteSink::new();
    let mut number = 0;
    let done = pump(spec, feed, |samples| {
        ints.clear();
        ints.extend(samples.iter().map(|s| quantise.sample(*s)));
        buf.fill_interleaved(&ints).map_err(|e| format!("{e:?}"))?;
        context.fill_interleaved(&ints).map_err(|e| format!("{e:?}"))?;
        let frame = flacenc::encode_fixed_size_frame(&config, &buf, number, &info).map_err(|e| format!("{e:?}"))?;
        number += 1;
        info.update_frame_info(&frame);
        sink.clear();
        frame.write(&mut sink).map_err(|e| format!("{e:?}"))?;
        file.write_all(sink.as_slice()).map_err(|e| e.to_string())
    })?;
    let Some(reading) = done else { return Ok(None) };
    info.set_md5_digest(&context.md5_digest());
    // Every frame but the last is a whole chunk: the reference encoder says so too.
    info.set_block_sizes(CHUNK, CHUNK).map_err(|e| format!("{e:?}"))?;
    let mut file = file.into_inner().map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.write_all(&flac_header(&info)?).map_err(|e| e.to_string())?;
    file.sync_all().ok();
    Ok(Some(reading))
}

/// Frames of an MP3, constant bitrate, the float mix as it comes: no rounding, so no dither.
/// The stream's first frame is its Info tag, which says how long the file is (gapless); it
/// is known only at the end, so it is written over the placeholder then, as with LAME.
/// Without it a player takes the file for one frame long (Preview will not play it).
fn mp3(path: &Path, spec: Spec, feed: &mut Feed) -> Result<Option<Reading>, String> {
    let config = rusty_mp3::Mp3EncoderConfig { bitrate_kbps: spec.bitrate, vbr_quality: None };
    let mut encoder = rusty_mp3::Mp3Encoder::new(config);
    let mut file = BufWriter::new(File::create(path).map_err(|e| e.to_string())?);
    let channels = spec.channels.count() as u16;
    let mut frames = 0;
    let drain = |encoder: &mut rusty_mp3::Mp3Encoder, file: &mut BufWriter<File>| -> Result<(), String> {
        while let Ok(packet) = encoder.next_packet() {
            file.write_all(&packet).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    let done = pump(spec, feed, |samples| {
        encoder.push_pcm_f32(samples, channels, spec.rate).map_err(|e| format!("{e:?}"))?;
        frames += samples.len() / channels as usize;
        drain(&mut encoder, &mut file)
    })?;
    if done.is_none() {
        return Ok(None);
    }
    encoder.finish();
    drain(&mut encoder, &mut file)?;
    let tag = encoder.lame_tag_frame().ok_or("the encoder made no Info tag")?.to_vec();
    let mut file = file.into_inner().map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.write_all(&tag).map_err(|e| e.to_string())?;
    file.sync_all().ok();
    drop(file);
    // A gapless player leaves out the tag's frame and the two codecs' delays: the encoder's,
    // as the tag gives it after "LAME" (12 bits), and the decoder's 529.
    let lame = tag.windows(4).position(|w| w == b"LAME").ok_or("the Info tag has no LAME extension")?;
    let delay = ((tag[lame + 21] as usize) << 4) | (tag[lame + 22] as usize >> 4);
    measure_mp3(path, spec, 1152 + delay + 529, frames).map(Some)
}

/// The loudness and true peak of an MP3 as a player hears it: decoded again, a chunk at a
/// time, the `skip` frames before its first left out and only `len` frames taken.
fn measure_mp3(path: &Path, spec: Spec, mut skip: usize, mut len: usize) -> Result<Reading, String> {
    use std::io::Read;
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = rusty_mp3::Mp3Decoder::new();
    let mut meter = Loudness::new(spec.rate as f64);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut chunk = vec![0u8; 1 << 16];
    let mut eof = false;
    loop {
        if !eof {
            let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                decoder.flush();
                eof = true;
            } else {
                decoder.push(&chunk[..n]);
            }
        }
        loop {
            match decoder.next_frame() {
                Ok(frame) => {
                    let ch = frame.channels.max(1) as usize;
                    l.clear();
                    r.clear();
                    let all = frame.samples.len() / ch;
                    let from = skip.min(all);
                    let to = all.min(from + len);
                    (skip, len) = (skip - from, len - (to - from));
                    for f in frame.samples[from * ch..to * ch].chunks_exact(ch) {
                        l.push(f[0]);
                        // A mono file is measured as one channel, as `pump` measures it.
                        r.push(if ch > 1 { f[1] } else { 0.0 });
                    }
                    meter.add(&l, &r);
                }
                Err(rusty_mp3::Error::Again) => break,
                Err(rusty_mp3::Error::Eof) => {
                    return Ok(Reading { integrated: meter.integrated(), true_peak: meter.true_peak() });
                }
                Err(e) => return Err(format!("the MP3 does not decode: {e:?}")),
            }
        }
        if eof {
            // Drained after the flush with no Eof: nothing more will come.
            return Ok(Reading { integrated: meter.integrated(), true_peak: meter.true_peak() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dither_is_triangular_one_step_each_way_and_repeats() {
        let mut q = Quantise::new(16, true, 7);
        let mut again = Quantise::new(16, true, 7);
        let mut other = Quantise::new(16, true, 8);
        let mut same = 0;
        let (mut sum, mut sq, n) = (0.0, 0.0, 100_000);
        for _ in 0..n {
            let v = q.sample(0.0) as f64;
            assert!((-1.0..=1.0).contains(&v));
            assert_eq!(v as i32, again.sample(0.0));
            same += usize::from(v as i32 == other.sample(0.0));
            sum += v;
            sq += v * v;
        }
        // Rounded triangular noise of ±1 step: values -1, 0, 1 with 1/8, 3/4, 1/8.
        assert!((sum / n as f64).abs() < 0.01);
        assert!((sq / n as f64 - 0.25).abs() < 0.01, "{}", sq / n as f64);
        // Another seed, other noise: as often the same as two draws of it are (19/32).
        assert!(((same as f64 / n as f64) - 0.59375).abs() < 0.01, "{same}");
        let mut plain = Quantise::new(16, false, 0);
        assert_eq!(plain.sample(1.0), 32767, "full scale is clipped to the top step");
        assert_eq!(plain.sample(-1.0), -32768);
        assert_eq!(plain.sample(0.5 / 32768.0 - 1e-9), 0);
    }
}
