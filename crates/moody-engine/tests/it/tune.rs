//! Tuned items as they are heard (16a, step 4): a note shifted is rendered that far higher by
//! the detector and the rest of the item to the bit; Vibrato 0% holds a note level; In 0%
//! starts a scooped note on its line, and a long In makes the scoop take its time; a tuned
//! item that is warped too is shifted and then stretched; a note's formants moved keep its
//! pitch, brighten it and leave the rest to the bit; playback in blocks of any size
//! plays what a render does; and undo gives back the item as sung to the bit. The edits are
//! made with the core's actions, on the notes the core finds. Renders run the processor,
//! which aborts on any allocation (B-5).

use crate::hear::rms_db;
use crate::listen::sung;
use moody_analysis::{Analysis, Note, Pitch, midi_of};
use moody_core::Session;
use moody_dsp::complex::Complex;
use moody_dsp::pitch::{Settings, detect};
use moody_dsp::spectrum::Fft;
use moody_engine::{Audio, Cmd, KernelCache, Media, Processor, Quality, compile, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

const RATE: u32 = 48_000;

/// The detector's track, beside the model's tracks.
pub(crate) type Pitched = moody_dsp::pitch::Track;

fn breath(secs: f64, seed: &mut u64) -> Vec<f32> {
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            ((*seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.02
        })
        .collect()
}

fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// A G3 with a vibrato of ±35 cents at 5.5 Hz (0 to 0.8 s), a breath, an A3 scooped up into
/// from two semitones under over 100 ms and then held (0.95 to 1.75 s), a breath, a held C4
/// (1.9 to 2.5 s).
fn line() -> Vec<f32> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut x = sung(0.8, |t| hz(55.0 + 0.35 * (std::f64::consts::TAU * 5.5 * t).sin()));
    x.extend(breath(0.15, &mut seed));
    x.extend(sung(0.8, |t| hz(57.0 - 2.0 * (1.0 - t / 0.1).max(0.0))));
    x.extend(breath(0.15, &mut seed));
    x.extend(sung(0.6, |_| hz(60.0)));
    x
}

/// One track playing a sung source whole from 0 s, its pitch and notes found as the window
/// finds them and handed to the session and the engine.
pub(crate) struct Song {
    pub s: Session,
    media: Media,
    lane: LaneId,
    secs: f64,
}

impl Song {
    pub fn new(x: Vec<f32>) -> Self {
        let secs = x.len() as f64 / RATE as f64;
        let mut s = Session::new(Project::new());
        let source = SourceId::new();
        let track = Track::new("Vocal");
        let lane = track.lanes[0].id;
        let frames = x.len() as u64;
        s.edit("Set up", |t| {
            t.apply(Op::AddSource(Source {
                id: source,
                path: String::new(),
                hash: String::new(),
                rate: RATE,
                channels: 1,
                frames,
            }))?;
            t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })?;
            t.apply(Op::InsertItem { lane, item: Item::new(source, 0.0, secs, 0.0) })?;
            Ok(())
        })
        .unwrap();
        let channels = vec![x];
        s.set_analysis(source, Arc::new(Analysis::of(RATE, &channels)));
        s.set_pitch(source, Arc::new(Pitch::of(RATE, &channels, &mut |_| {})));
        let mut media = Media::new();
        media.insert(source, Audio::new(RATE, channels));
        media.set_sung(source, s.sung(source).unwrap().clone());
        Self { s, media, lane, secs }
    }

    fn item(&self) -> Item {
        self.s.project().lane(self.lane).unwrap().1.items[0].clone()
    }

    pub fn notes(&self) -> Vec<Note> {
        self.s.sung(self.item().source().unwrap()).unwrap().notes.clone()
    }

    /// Runs a pitch action on note `n` (by its middle; the item starts at 0 s).
    pub fn run(&mut self, id: &str, n: usize, mut args: Value) {
        let note = &self.notes()[n];
        args["item"] = json!(self.item().id.to_string());
        args["notes"] = json!(format!("{}", 0.5 * (note.from + note.to)));
        self.s.run(id, args).unwrap();
    }

    fn plan(&self, quality: Quality) -> Arc<moody_engine::Plan> {
        Arc::new(compile(self.s.project(), &self.media, RATE as f64, quality, &mut KernelCache::default()))
    }

    /// An offline render, interleaved.
    pub fn render(&self) -> Vec<f32> {
        render(self.plan(Quality::Offline), 0.0, self.secs)
    }
}

pub(crate) fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}

pub(crate) fn track(x: &[f32]) -> Pitched {
    detect(x, RATE as f64, &Settings::default())
}

/// The pitch found at each frame of `t` from `from` to `to` seconds, MIDI with cents.
pub(crate) fn pitches(t: &Pitched, from: f64, to: f64) -> Vec<(f64, f64)> {
    (0..t.len()).filter(|i| (from..to).contains(&t.time(*i))).filter_map(|i| t.hz(i).map(|h| (t.time(i), midi_of(h)))).collect()
}

/// Where the power of `x` is on average, Hz: its spectral centroid over windows of 2048.
fn centroid(x: &[f32]) -> f64 {
    const N: usize = 2048;
    let fft = Fft::new(N);
    let (mut weighed, mut power) = (0.0, 0.0);
    for at in (0..x.len().saturating_sub(N - 1)).step_by(N / 2) {
        let mut buf = [Complex::default(); N];
        for (i, c) in buf.iter_mut().enumerate() {
            c.re = (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos()) * x[at + i] as f64;
        }
        fft.run(&mut buf);
        for (k, c) in buf[..N / 2].iter().enumerate() {
            weighed += k as f64 * RATE as f64 / N as f64 * c.norm_sqr();
            power += c.norm_sqr();
        }
    }
    weighed / power
}

fn frame(t: f64) -> usize {
    (t * RATE as f64).round() as usize * 2
}

#[test]
fn a_note_shifted_two_semitones_up_is_rendered_two_semitones_higher_and_the_rest_to_the_bit() {
    let mut song = Song::new(line());
    let notes = song.notes();
    assert_eq!(notes.len(), 3, "{notes:#?}");
    let plain = song.render();
    song.run("pitch.shift_notes", 0, json!({"by": 2.0}));
    song.run("pitch.shift_notes", 2, json!({"by": 2.0}));
    let shifted = song.render();
    let (before, after) = (track(&left(&plain)), track(&left(&shifted)));
    let moved = |n: usize| {
        let (from, to) = (notes[n].from + 0.08, notes[n].to - 0.08);
        let (was, now) = (pitches(&before, from, to), pitches(&after, from, to));
        assert_eq!(was.len(), now.len(), "the note is voiced where it was");
        let cents: Vec<f64> = was.iter().zip(&now).map(|((_, a), (_, b))| (b - a - 2.0) * 100.0).collect();
        (cents.iter().sum::<f64>() / cents.len() as f64, cents.iter().map(|c| c.abs()).fold(0.0, f64::max))
    };
    // The held C4, frame by frame; the G3 with its vibrato as a whole, since a frame of a
    // pitch that moves 12 cents a millisecond reads a few cents either way of it.
    let (_, worst) = moved(2);
    assert!(worst < 3.0, "the held note is two semitones up within {worst:.2} cents");
    let (mean, worst) = moved(0);
    assert!(mean.abs() < 3.0 && worst < 8.0, "the vibrato is two semitones up: {mean:.2} cents off, at worst {worst:.2}");
    // The note between and the breaths are the source's own samples.
    let (a, b) = (frame(notes[0].to + 0.03), frame(notes[2].from - 0.03));
    assert!(plain[a..b] == shifted[a..b], "between the notes shifted, the item plays as sung");
}

#[test]
fn a_note_s_formants_moved_up_keep_its_pitch_brighten_it_and_leave_the_rest_to_the_bit() {
    let mut song = Song::new(line());
    let notes = song.notes();
    let plain = song.render();
    song.run("pitch.shift_formants", 2, json!({"by": 3.0}));
    assert_eq!(song.item().pitch.values_in(notes[2].from, notes[2].to).formant, 3.0);
    let moved = song.render();
    let (from, to) = (notes[2].from + 0.08, notes[2].to - 0.08);
    let (was, now) = (pitches(&track(&left(&plain)), from, to), pitches(&track(&left(&moved)), from, to));
    assert_eq!(was.len(), now.len(), "the note is voiced where it was");
    let worst = was.iter().zip(&now).map(|((_, a), (_, b))| (b - a).abs() * 100.0).fold(0.0, f64::max);
    assert!(worst < 3.0, "the pitch moves by {worst:.2} cents");
    // Up 3 semitones, the formants are 19% higher, and so is where the sound's power is.
    let middle = |x: &[f32]| left(x)[frame(from) / 2..frame(to) / 2].to_vec();
    let (dull, bright) = (middle(&plain), middle(&moved));
    let higher = centroid(&bright) / centroid(&dull);
    let level = rms_db(&bright) - rms_db(&dull);
    println!("tune: formants +3 put the centroid {higher:.3} times as high, the level {level:+.1} dB");
    assert!((higher / 2f64.powf(3.0 / 12.0) - 1.0).abs() < 0.08, "the centroid is {higher:.3} times as high");
    assert!(level.abs() < 2.0, "the level changes by {level:.1} dB");
    let before = frame(notes[2].from - 0.03);
    assert!(plain[..before] == moved[..before], "before the note, the item plays as sung");
}

#[test]
fn vibrato_at_0_leaves_less_than_8_cents_of_swing() {
    let mut song = Song::new(line());
    let notes = song.notes();
    let sung = track(&left(&song.render()));
    song.run("pitch.set_notes", 0, json!({"vibrato": 0.0}));
    let held = track(&left(&song.render()));
    let swing = |t: &Pitched| {
        let p = pitches(t, notes[0].from + 0.12, notes[0].to - 0.12);
        (p.iter().map(|(_, m)| *m).fold(f64::MIN, f64::max) - p.iter().map(|(_, m)| *m).fold(f64::MAX, f64::min)) * 100.0
    };
    assert!(swing(&sung) > 60.0, "it swung ±35 cents as sung: {:.1}", swing(&sung));
    assert!(swing(&held) < 8.0, "at 0% it swings {:.1} cents", swing(&held));
}

#[test]
fn in_at_0_starts_a_scooped_note_on_its_line_and_300_ms_makes_the_scoop_take_three_times_as_long() {
    let mut song = Song::new(line());
    let note = song.notes()[1].clone();
    assert!((note.centre - 57.0).abs() < 0.1, "the scoop is the note's start: {note:?}");
    // When the pitch first comes within 20 cents of A3, seconds after the note starts.
    let settled =
        |t: &Pitched| pitches(t, note.from, note.to).iter().find(|(_, m)| (m - 57.0).abs() < 0.2).unwrap().0 - note.from;
    let sung = settled(&track(&left(&song.render())));
    song.run("pitch.set_notes", 1, json!({"in_amount": 0.0}));
    let flat = track(&left(&song.render()));
    let off = pitches(&flat, note.from + 0.02, note.from + 0.3).iter().map(|(_, m)| (m - 57.0).abs() * 100.0).fold(0.0, f64::max);
    assert!(off < 20.0, "after 20 ms the start is {off:.1} cents from its line");
    song.run("pitch.set_notes", 1, json!({"in_amount": 100.0, "in_length": 300.0}));
    let long = settled(&track(&left(&song.render())));
    println!("tune: the scoop settles in {:.0} ms as sung, {:.0} ms at 300 ms", sung * 1e3, long * 1e3);
    // The scoop of 100 ms (settled after 84) now settles after the 300 ms set: three times
    // as long and more.
    assert!((long - 0.3).abs() < 0.015 && long / sung > 3.0, "{:.0} ms against {:.0} ms as sung", long * 1e3, sung * 1e3);
}

#[test]
fn undo_gives_back_the_item_as_sung_to_the_bit() {
    let mut song = Song::new(line());
    let plain = song.render();
    song.run("pitch.shift_notes", 0, json!({"by": -3.0}));
    song.run("pitch.correct", 2, json!({}));
    assert_ne!(song.render(), plain);
    for _ in 0..2 {
        song.s.run("edit.undo", Value::Null).unwrap();
    }
    assert!(song.item().pitch.is_empty());
    assert!(song.render() == plain, "back as sung, to the bit");
}

#[test]
fn playback_in_blocks_of_any_size_plays_what_a_render_does() {
    let mut song = Song::new(line());
    song.run("pitch.shift_notes", 0, json!({"by": 2.5}));
    song.run("pitch.set_notes", 1, json!({"in_amount": 0.0, "vibrato": 0.0}));
    let rendered = song.render();
    // Playback compiles at its own quality: the shifter's reads are one setting for both.
    let (mut processor, mut control) = Processor::new(song.plan(Quality::Realtime));
    control.send(Cmd::Seek(0.0));
    control.send(Cmd::Play);
    let mut played = vec![0.0f32; rendered.len()];
    let mut at = 0;
    for size in [1usize, 37, 64, 129, 500, 1024, 7].iter().cycle() {
        let end = (at + size * 2).min(played.len());
        processor.process(&mut played[at..end], 2);
        at = end;
        if at == played.len() {
            break;
        }
    }
    assert!(played == rendered);
}

#[test]
fn a_tuned_item_that_is_warped_is_shifted_and_then_stretched() {
    let mut song = Song::new(sung(1.0, |_| hz(55.0)));
    let plain = song.render();
    song.run("pitch.shift_notes", 0, json!({"by": 2.0}));
    // Half as fast again: a second of source over 1.5 s.
    let mut item = song.item();
    item.len = 1.5;
    item.warp = Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: 1.5, src: 1.0 }]);
    song.s.edit("Stretch", |t| t.apply(Op::SetItem(item)).map(|_| ())).unwrap();
    song.secs = 1.5;
    let heard = track(&left(&song.render()));
    let long = |t: &Pitched| {
        let voiced = t.voiced();
        assert_eq!(voiced.len(), 1, "{voiced:?}");
        (voiced[0].end - voiced[0].start) as f64 * t.hop() as f64 / RATE as f64
    };
    let (was, now) = (long(&track(&left(&plain))), long(&heard));
    assert!((now - 1.5 * was).abs() < 0.03, "half as long again: {now:.3} s from {was:.3} s");
    // Frame by frame within 3 cents of two semitones up, but where the stretcher itself,
    // untuned, reads a few cents off for a frame or two (a seam of its grains).
    let off =
        |t: &Pitched, midi: f64| -> Vec<f64> { pitches(t, 0.1, 1.4).iter().map(|(_, m)| ((m - midi) * 100.0).abs()).collect() };
    let tuned = off(&heard, 57.0);
    let mut item = song.item();
    item.pitch = PitchEdits::default();
    song.s.edit("Untune", |t| t.apply(Op::SetItem(item)).map(|_| ())).unwrap();
    let untuned = off(&track(&left(&song.render())), 55.0);
    let worst = |x: &[f64]| x.iter().copied().fold(0.0, f64::max);
    let within = tuned.iter().filter(|c| **c < 3.0).count() as f64 / tuned.len() as f64;
    assert!(within > 0.97, "{:.1}% of the frames are within 3 cents", within * 100.0);
    assert!(worst(&tuned) < worst(&untuned) + 1.0, "at worst {:.2} cents, untuned {:.2}", worst(&tuned), worst(&untuned));
}

#[test]
fn a_tuned_item_stretched_as_a_voice_or_chords_is_shifted_and_then_stretched() {
    for mode in [StretchMode::Voice, StretchMode::Chords] {
        let mut song = Song::new(sung(1.0, |_| hz(55.0)));
        song.run("pitch.shift_notes", 0, json!({"by": 2.0}));
        let mut item = song.item();
        item.len = 1.5;
        item.warp = Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: 1.5, src: 1.0 }]);
        item.stretch_mode = mode;
        song.s.edit("Stretch", |t| t.apply(Op::SetItem(item)).map(|_| ())).unwrap();
        song.secs = 1.5;
        let heard = pitches(&track(&left(&song.render())), 0.1, 1.4);
        assert!(!heard.is_empty());
        let within = heard.iter().filter(|(_, m)| (m - 57.0).abs() < 0.03).count() as f64 / heard.len() as f64;
        assert!(within > 0.97, "{mode:?}: {:.1}% of the frames are within 3 cents", within * 100.0);
    }
}

#[test]
fn how_long_planning_a_tuned_item_takes_is_printed() {
    // Four minutes of the line over and over, every note shifted.
    let one = line();
    let x: Vec<f32> = one.iter().copied().cycle().take(one.len() * 96).collect();
    let mut song = Song::new(x);
    let id = song.item().id.to_string();
    song.s.run("pitch.correct", json!({"item": id})).unwrap();
    let start = Instant::now();
    let _ = song.plan(Quality::Offline);
    let first = start.elapsed();
    // A drag changes one note: the marks are kept, the curve and the grains made again.
    let mut kernels = KernelCache::default();
    let _ = compile(song.s.project(), &song.media, RATE as f64, Quality::Offline, &mut kernels);
    song.run("pitch.shift_notes", 100, json!({"by": 1.0}));
    let start = Instant::now();
    let _ = compile(song.s.project(), &song.media, RATE as f64, Quality::Offline, &mut kernels);
    let again = start.elapsed();
    // Playing: twenty seconds rendered tuned and as sung.
    let plan = song.plan(Quality::Offline);
    let start = Instant::now();
    let _ = render(plan, 0.0, 20.0);
    let tuned = start.elapsed();
    song.s.run("pitch.as_sung", json!({"item": id})).unwrap();
    let plan = song.plan(Quality::Offline);
    let start = Instant::now();
    let _ = render(plan, 0.0, 20.0);
    let plain = start.elapsed();
    println!("tune: rendering 20 s takes {:.1} ms tuned, {:.1} ms as sung", tuned.as_secs_f64() * 1e3, plain.as_secs_f64() * 1e3);
    println!(
        "tune: planning {:.0} s of tuned voice takes {:.1} ms; again after one note moves {:.1} ms",
        song.secs,
        first.as_secs_f64() * 1e3,
        again.as_secs_f64() * 1e3
    );
}

#[test]
fn a_note_split_and_shifted_on_one_side_renders_that_side_shifted_and_the_other_as_sung() {
    let mut song = Song::new(sung(1.0, |_| hz(57.0)));
    let plain = song.render();
    let id = song.item().id.to_string();
    song.s.run("pitch.split_note", json!({"item": id, "at": 0.5})).unwrap();
    let source = song.item().source().unwrap();
    let notes = moody_analysis::item_notes(song.s.sung(source).unwrap(), &song.item().pitch);
    assert_eq!(notes.len(), 2, "{notes:#?}");
    let cut = notes[1].from;
    song.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", cut + 0.2), "by": 2.0})).unwrap();
    let shifted = song.render();
    let (before, after) = (track(&left(&plain)), track(&left(&shifted)));
    let cents = |from: f64, to: f64| -> Vec<f64> {
        let (was, now) = (pitches(&before, from, to), pitches(&after, from, to));
        assert_eq!(was.len(), now.len(), "voiced where it was");
        was.iter().zip(&now).map(|((_, a), (_, b))| (b - a) * 100.0).collect()
    };
    let up = cents(cut + 0.08, notes[1].to - 0.08);
    assert!(up.iter().all(|c| (c - 200.0).abs() < 3.0), "the second piece two semitones up: {up:?}");
    // The first piece is the source's own samples until the shift eases in at the cut.
    let end = frame(cut - 0.03);
    assert!(plain[..end] == shifted[..end], "the first piece as sung, to the bit");
}
