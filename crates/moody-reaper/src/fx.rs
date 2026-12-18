//! A Reaper fx chain made into Moody's: VST3 and CLAP plug-ins with their own state, and
//! Reaper's stock effects (VST2, which Moody does not host) as the nearest built-in, set
//! from their saved parameters. What cannot come across is a line of the report.
//!
//! How each stock effect keeps its parameters was measured on REAPER 7.86 itself: a script
//! set every parameter and logged its shown value beside the saved chunk, and impulses were
//! rendered through chunks written by hand (the delay's musical unit, the echo generator
//! and filter of ReaVerb, ReaEQ's band types). The numbers below come from that.
//!
//! A `<VST` chunk's lines are base64, each line decodable on its own. Decoded: the plug-in's
//! id (`u32`), a magic (0xFEED5EEE, or …EF with side-chain pins), the input pins (`u32`
//! count, then a `u64` mask each), the output pins likewise, the data's size (`u32`) and
//! two `u32`s, the data, then the program's name.

use crate::rpp::{Chunk, Node};
use moody_model::{FxKind, FxSlot, PluginFormat, base64};
use std::collections::BTreeMap;

/// The chain in `chain` (an `FXCHAIN`, `MASTERFXLIST` or `TAKEFX`) as Moody's, for the
/// track called `whose`; `bpm` is the project's tempo at its start, for musical delays.
pub fn chain(whose: &str, chain: &Chunk, bpm: f64, report: &mut Vec<String>) -> Vec<FxSlot> {
    let mut out: Vec<FxSlot> = Vec::new();
    let mut bypass = false;
    // Whether the last effect met was kept, so that the lines after it apply to it.
    let mut kept = false;
    let mut last = String::new();
    for node in &chain.body {
        match node {
            Node::Line(l) if l.key() == "BYPASS" => {
                let v = l.tokens();
                bypass = v.get(1).is_some_and(|b| b != "0") || v.get(2).is_some_and(|b| b != "0");
            }
            Node::Line(l) if l.key() == "WET" && kept => {
                let wet = l.tokens().get(1).and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0);
                if (wet - 1.0).abs() > 1e-6 {
                    report.push(format!("{last} on {whose} is mixed {:.0}% wet in Reaper; Moody runs it fully.", wet * 100.0));
                }
            }
            Node::Chunk(c) if c.name() == "PARMENV" && c.get("PT").is_some() => {
                report.push(format!("The automation of {last} on {whose} is left out: envelopes come across in a later step."));
            }
            Node::Chunk(c) if matches!(c.name(), "VST" | "CLAP" | "JS" | "AU" | "DX" | "LV2" | "VIDEO_EFFECT") => {
                last = title(c);
                let made = effect(c, whose, bpm, report);
                kept = made.is_some();
                if let Some(mut slot) = made {
                    slot.bypass = bypass;
                    out.push(slot);
                }
                bypass = false;
            }
            _ => {}
        }
    }
    out
}

/// A take's effects, which Moody's items do not have: a line of the report each.
pub fn report_take_fx(item: &str, track: &str, chain: &Chunk, report: &mut Vec<String>) {
    for node in &chain.body {
        if let Node::Chunk(c) = node
            && matches!(c.name(), "VST" | "CLAP" | "JS" | "AU" | "DX" | "LV2" | "VIDEO_EFFECT")
        {
            report.push(format!(
                "The effect {} on the item {item} on {track} is left out: Moody's items have no effects.",
                title(c)
            ));
        }
    }
}

/// The name Reaper shows, as `VST3: Helix Native (Line 6)`.
fn title(c: &Chunk) -> String {
    c.args().first().cloned().unwrap_or_else(|| c.name().to_owned())
}

/// The plug-in's own name: `VST3i: Kontakt 7 (Native Instruments) (64 out)` is `Kontakt 7`.
fn plain_name(title: &str) -> String {
    let mut name = title.split_once(": ").map_or(title, |(_, n)| n).trim();
    // The vendor and an output count, in brackets at the end.
    for _ in 0..2 {
        if name.ends_with(')')
            && let Some(at) = name.rfind(" (")
        {
            name = &name[..at];
        }
    }
    name.to_owned()
}

fn effect(c: &Chunk, whose: &str, bpm: f64, report: &mut Vec<String>) -> Option<FxSlot> {
    let title = title(c);
    let left_out = |why: &str| format!("The effect {title} on {whose} is left out: {why}.");
    match c.name() {
        "CLAP" => {
            let id = c.args().get(1).cloned().unwrap_or_default();
            let state = c.chunk("STATE").map(|s| lines_base64(s.body.iter())).filter(|s| !s.is_empty());
            Some(FxSlot::new(FxKind::Plugin {
                format: PluginFormat::Clap,
                id,
                name: plain_name(&title),
                state: state.map(|s| base64::encode(&s)),
            }))
        }
        "VST" => {
            let Some(vst) = Vst::read(c) else {
                report.push(left_out("its saved state could not be read"));
                return None;
            };
            if title.starts_with("VST3") {
                vst3(c, &vst, &title, whose, report).map(FxSlot::new)
            } else if let Some(slot) = stock(&title, &vst.data, whose, bpm, report) {
                Some(slot)
            } else {
                report.push(left_out("Moody hosts VST3 and CLAP plug-ins, not VST2"));
                None
            }
        }
        "AU" => {
            report.push(left_out("Moody hosts VST3 and CLAP plug-ins, not Audio Units"));
            None
        }
        "JS" => {
            report.push(left_out("Moody does not run Reaper's JS effects"));
            None
        }
        _ => {
            report.push(left_out("Moody cannot host it"));
            None
        }
    }
}

/// The bytes of base64 lines, each decoded on its own.
fn lines_base64<'a>(nodes: impl Iterator<Item = &'a Node>) -> Vec<u8> {
    let mut out = Vec::new();
    for node in nodes {
        if let Node::Line(l) = node
            && let Ok(bytes) = base64::decode(l.content().trim())
        {
            out.extend(bytes);
        }
    }
    out
}

/// What a `<VST` chunk holds: its outputs and its data.
struct Vst {
    outputs: u32,
    data: Vec<u8>,
}

impl Vst {
    fn read(c: &Chunk) -> Option<Vst> {
        let raw = lines_base64(c.body.iter());
        let mut r = Reader { b: &raw, at: 0 };
        let (_id, _magic) = (r.u32()?, r.u32()?);
        let inputs = r.u32()?;
        r.skip(8 * inputs as usize)?;
        let outputs = r.u32()?;
        r.skip(8 * outputs as usize)?;
        let size = r.u32()? as usize;
        r.skip(8)?;
        Some(Vst { outputs, data: r.take(size)?.to_vec() })
    }
}

/// Little-endian numbers read in turn.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let got = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(got)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f64> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?) as f64)
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

/// What tells Moody's state of a VST3 plug-in, as `moody-plugins` packs it: the magic and
/// version, then the component's and the controller's state, each a `u32` length and bytes.
const VST3_MAGIC: &[u8; 4] = b"MVS3";
const VST3_VERSION: u8 = 1;

/// A VST3 plug-in. Reaper's data is the component's state as a `u32` length, a `u32` 1 and
/// the bytes, then the controller's as a `u32` length and the bytes. Every controller seen
/// (Helix Native, Kontakt 7, Surge XT) left its part empty; the component's is the
/// plug-in's own, as `fx.rpp` shows: Surge XT's equals what its CLAP twin saved.
fn vst3(c: &Chunk, vst: &Vst, title: &str, whose: &str, report: &mut Vec<String>) -> Option<FxKind> {
    // The class id is in braces at the end of the chunk's fifth argument: `66354053{3DB6…}`.
    let id = c.args().iter().find_map(|a| {
        let (_, rest) = a.split_once('{')?;
        let hex = rest.strip_suffix('}')?;
        (hex.len() == 32 && hex.chars().all(|ch| ch.is_ascii_hexdigit())).then(|| hex.to_ascii_uppercase())
    });
    let Some(id) = id else {
        report.push(format!("The effect {title} on {whose} is left out: its class id could not be read."));
        return None;
    };
    let mut r = Reader { b: &vst.data, at: 0 };
    let size = r.u32().unwrap_or(0) as usize;
    let parts = r.skip(4).and_then(|_| r.take(size)).map(|component| {
        let controller = r.u32().and_then(|n| r.take(n as usize)).unwrap_or(&[]);
        (component, controller)
    });
    let state = parts.map(|(component, controller)| {
        let mut out = Vec::with_capacity(13 + component.len() + controller.len());
        out.extend_from_slice(VST3_MAGIC);
        out.push(VST3_VERSION);
        for part in [component, controller] {
            out.extend_from_slice(&(part.len() as u32).to_le_bytes());
            out.extend_from_slice(part);
        }
        base64::encode(&out)
    });
    if state.is_none() {
        report.push(format!("The state of {title} on {whose} could not be read: it starts as it starts."));
    }
    if vst.outputs > 2 {
        report.push(format!("{title} on {whose} has {} outputs in Reaper; Moody hears its first two.", vst.outputs));
    }
    Some(FxKind::Plugin { format: PluginFormat::Vst3, id, name: plain_name(title), state })
}

/// dB of an amplitude, with silence at `floor`.
fn db(amp: f64, floor: f64) -> f64 {
    if amp <= 0.0 { floor } else { (20.0 * amp.log10()).max(floor) }
}

/// How much of a crossfade is wet, from Reaper's separate wet and dry gains.
fn mix(wet: f64, dry: f64) -> f64 {
    if wet + dry <= 0.0 { 0.0 } else { 100.0 * wet / (wet + dry) }
}

/// A built-in's parameters, set by name.
struct Params(BTreeMap<String, f64>);

impl Params {
    fn new() -> Self {
        Params(BTreeMap::new())
    }
    fn set(&mut self, name: &str, value: f64, min: f64, max: f64) {
        self.0.insert(name.to_owned(), value.clamp(min, max));
    }
    fn kind(self, name: &str) -> FxKind {
        FxKind::Builtin { name: name.into(), params: self.0 }
    }
}

/// One of Reaper's own effects as a built-in, by the name Reaper shows; `None` for one
/// that has no counterpart or could not be read.
fn stock(title: &str, data: &[u8], whose: &str, bpm: f64, report: &mut Vec<String>) -> Option<FxSlot> {
    let reaper = plain_name(title);
    let (builtin, lost, kind) = match reaper.as_str() {
        "ReaComp" => reacomp(data)?,
        "ReaGate" => reagate(data)?,
        "ReaLimit" => realimit(data)?,
        "ReaEQ" => reaeq(data)?,
        "ReaDelay" => readelay(data, bpm)?,
        "ReaVerbate" => reaverbate(data)?,
        "ReaVerb" => reaverb(data)?,
        _ => return None,
    };
    let file = if reaper == "ReaVerb" { reaverb_file(data) } else { None };
    let lost = if lost.is_empty() { String::new() } else { format!(" ({} left out)", lost.join(", ")) };
    report.push(format!("{reaper} on {whose} comes across as Moody's {builtin}, set to match it as near as it can{lost}."));
    let mut slot = FxSlot::new(kind);
    slot.file = file;
    Some(slot)
}

type Stock = (&'static str, Vec<String>, FxKind);

/// The parameters of ReaComp, ReaGate and ReaVerbate: a magic (0xDEADBEEF 0xDEADF00D), then
/// each parameter as a float, in order, as `TrackFX_GetParam` gives it.
fn floats(data: &[u8]) -> Option<Vec<f64>> {
    let mut r = Reader { b: data, at: 0 };
    if (r.u32()?, r.u32()?) != (0xDEAD_BEEF, 0xDEAD_F00D) {
        return None;
    }
    let mut out = Vec::new();
    while let Some(v) = r.f32() {
        out.push(v);
    }
    Some(out)
}

/// ReaComp: threshold (amplitude, 0 to 2), ratio (1 + 99 n, 1 is ∞:1), attack (500 n ms),
/// release (5000 n ms), pre-comp, –, detector low-pass and high-pass (20 000 n Hz), side
/// chain in, audio in, dry and wet (amplitudes), preview, RMS size (n × 100 ms, from 0 to
/// 10), knee (24 n dB), auto make-up, auto release.
fn reacomp(data: &[u8]) -> Option<Stock> {
    let p = floats(data)?;
    let at = |i: usize, or: f64| p.get(i).copied().unwrap_or(or);
    let mut s = Params::new();
    let mut lost = Vec::new();
    s.set("threshold", db(at(0, 1.0), -60.0), -60.0, 0.0);
    let n = at(1, 0.0303);
    s.set("ratio", if n >= 1.0 { 20.0 } else { 1.0 + 99.0 * n }, 1.0, 20.0);
    s.set("attack", 500.0 * at(2, 0.006), 0.1, 200.0);
    s.set("release", 5000.0 * at(3, 0.02), 5.0, 2000.0);
    s.set("knee", 24.0 * at(14, 0.0), 0.0, 24.0);
    s.set("auto_makeup", if at(15, 0.0) >= 0.5 { 1.0 } else { 0.0 }, 0.0, 1.0);
    s.set("detection", if at(13, 0.05) > 0.0 { 1.0 } else { 0.0 }, 0.0, 1.0);
    let hp = 20_000.0 * at(7, 0.0);
    s.set("sidechain_hp", hp, 20.0, 500.0);
    if hp > 500.0 {
        lost.push(format!("its detector's high-pass at {hp:.0} Hz"));
    }
    if at(6, 1.0) < 1.0 {
        lost.push(format!("its detector's low-pass at {:.0} Hz", 20_000.0 * at(6, 1.0)));
    }
    if at(4, 0.0) > 0.0 {
        lost.push("its pre-comp".into());
    }
    if at(8, 0.0) >= 0.5 {
        lost.push("its side-chain input".into());
    }
    wet_dry(&mut s, &mut lost, at(11, 1.0), at(10, 0.0));
    Some(("Compressor", lost, s.kind("compressor")))
}

/// A wet and a dry gain as a mix, and the wet's gain above unity as make-up where there is
/// no dry signal.
fn wet_dry(s: &mut Params, lost: &mut Vec<String>, wet: f64, dry: f64) {
    if dry < 1e-4 {
        s.set("mix", 100.0, 0.0, 100.0);
        let gain = db(wet, -150.0);
        if gain > 0.05 {
            s.set("makeup", gain, 0.0, 24.0);
        } else if gain < -0.05 {
            lost.push(format!("its wet gain of {gain:.1} dB"));
        }
    } else {
        s.set("mix", mix(wet, dry), 0.0, 100.0);
    }
}

/// ReaGate: threshold (amplitude), attack (500 n ms), release (5000 n ms), pre-open (250 n
/// ms), hold (1000 n ms), key low-pass and high-pass (20 000 n Hz), side chain in, audio
/// in, dry, wet, noise level and hysteresis (amplitudes), preview, RMS size, MIDI (three),
/// invert wet.
fn reagate(data: &[u8]) -> Option<Stock> {
    let p = floats(data)?;
    let at = |i: usize, or: f64| p.get(i).copied().unwrap_or(or);
    let mut s = Params::new();
    let mut lost = Vec::new();
    s.set("threshold", db(at(0, 0.0), -80.0), -80.0, 0.0);
    s.set("attack", 500.0 * at(1, 0.006), 0.05, 50.0);
    s.set("release", 5000.0 * at(2, 0.02), 5.0, 2000.0);
    s.set("hold", 1000.0 * at(4, 0.0), 1.0, 500.0);
    s.set("key_lp", 20_000.0 * at(5, 1.0), 200.0, 20_000.0);
    s.set("key_hp", 20_000.0 * at(6, 0.0), 20.0, 4000.0);
    // Reaper's hysteresis is where it closes against the threshold, in dB below it.
    s.set("hysteresis", -db(at(12, 1.0), -12.0), 0.0, 12.0);
    s.set("range", db(at(11, 0.0), -80.0), -80.0, 0.0);
    if at(3, 0.0) > 0.0 {
        lost.push("its pre-open".into());
    }
    if at(7, 0.0) >= 0.5 {
        lost.push("its side-chain input".into());
    }
    if at(18, 0.0) >= 0.5 {
        lost.push("its inverted wet".into());
    }
    if at(15, 0.0) >= 0.5 {
        lost.push("the MIDI it sends".into());
    }
    let (wet, dry) = (at(10, 1.0), at(9, 0.0));
    if dry > 1e-4 || (db(wet, -150.0)).abs() > 0.05 {
        lost.push(format!("its wet and dry gains ({:.1} and {:.1} dB)", db(wet, -150.0), db(dry, -150.0)));
    }
    Some(("Gate", lost, s.kind("gate")))
}

/// ReaLimit: a version (`u32`), then as doubles the threshold and the ceiling in dB, and
/// the release as a level whose dB below zero is its time in ms.
fn realimit(data: &[u8]) -> Option<Stock> {
    let mut r = Reader { b: data, at: 0 };
    r.skip(8)?;
    let (threshold, ceiling) = (r.f64()?, r.f64()?);
    r.at = 40;
    let release = r.f64().map_or(15.0, |v| -db(v, -1000.0));
    let mut s = Params::new();
    let mut lost = Vec::new();
    // ReaLimit's threshold drives the signal into a ceiling: Moody's input gain.
    s.set("input", -threshold, 0.0, 24.0);
    if threshold > 0.0 {
        lost.push(format!("its threshold above 0 dB ({threshold:.1} dB)"));
    }
    s.set("ceiling", ceiling, -24.0, 0.0);
    s.set("release", release, 1.0, 1000.0);
    Some(("Limiter", lost, s.kind("limiter")))
}

/// ReaEQ: the size of a band (`u32`, 33) and their number, then each band: type and
/// enabled (`u32`s), frequency (Hz), gain (amplitude) and bandwidth (octaves) as doubles,
/// and a byte; then two `u32`s and the output gain (amplitude). Types: 0 low shelf, 1 high
/// shelf, 2, 8 and 9 bells, 3 low-pass and 4 high-pass (12 dB an octave), 5 all-pass, 6
/// notch, 7 and 10 band-pass.
fn reaeq(data: &[u8]) -> Option<Stock> {
    let mut r = Reader { b: data, at: 0 };
    let (size, count) = (r.u32()? as usize, r.u32()?);
    let mut s = Params::new();
    let mut lost = Vec::new();
    let mut band = 0;
    for _ in 0..count {
        let start = r.at;
        let (kind, on) = (r.u32()?, r.u32()? != 0);
        let (freq, gain, bw) = (r.f64()?, r.f64()?, r.f64()?);
        r.at = start + size.max(28);
        // Moody's types: low cut 12, low shelf, bell, high shelf, high cut 12, notch.
        let moody = match kind {
            0 => 2,
            1 => 4,
            2 | 8 | 9 => 3,
            3 => 5,
            4 => 0,
            6 => 7,
            5 => continue,
            _ => {
                lost.push(format!("a band-pass at {freq:.0} Hz"));
                continue;
            }
        };
        if band == 6 {
            lost.push(format!("a band at {freq:.0} Hz past Moody's six"));
            continue;
        }
        band += 1;
        // A bandwidth of `bw` octaves between the half-gain points, as the RBJ cookbook has it.
        let q = {
            let w = 2f64.powf(bw.clamp(0.01, 8.0));
            w.sqrt() / (w - 1.0)
        };
        s.set(&format!("on_{band}"), if on { 1.0 } else { 0.0 }, 0.0, 1.0);
        s.set(&format!("type_{band}"), moody as f64, 0.0, 7.0);
        s.set(&format!("freq_{band}"), freq, 20.0, 20_000.0);
        s.set(&format!("gain_{band}"), db(gain, -24.0), -24.0, 24.0);
        s.set(&format!("q_{band}"), q, 0.1, 18.0);
    }
    for b in band + 1..=6 {
        s.set(&format!("on_{b}"), 0.0, 0.0, 1.0);
    }
    r.skip(8);
    if let Some(out) = r.f64()
        && db(out, -150.0).abs() > 0.05
    {
        lost.push(format!("its output gain of {:.1} dB", db(out, -150.0)));
    }
    Some(("EQ", lost, s.kind("eq")))
}

/// ReaDelay: two `u32`s, the number of taps, a tap's size in bytes, two `u32`s, the wet and
/// dry gains (amplitudes); then each tap as floats: one unknown, enabled, length in time
/// (10 000 n ms), length in eighth notes (256 n), feedback (amplitude), low-pass and
/// high-pass (20 000 n Hz), resolution, width, volume (amplitude) and pan.
fn readelay(data: &[u8], bpm: f64) -> Option<Stock> {
    let mut r = Reader { b: data, at: 0 };
    r.skip(8)?;
    let (taps, size) = (r.u32()? as usize, r.u32()? as usize);
    r.skip(8)?;
    let (wet, dry) = (r.f32()?, r.f32()?);
    let base = r.at;
    let tap = |n: usize| -> Option<Vec<f64>> {
        let mut t = Reader { b: data, at: base + n * size };
        (0..11).map(|_| t.f32()).collect()
    };
    let on: Vec<Vec<f64>> = (0..taps).filter_map(tap).filter(|t| t[1] >= 0.5).collect();
    let mut s = Params::new();
    let mut lost = Vec::new();
    let Some(t) = on.first() else {
        s.set("mix", 0.0, 0.0, 100.0);
        return Some(("Delay", vec!["every tap, which are off".into()], s.kind("delay")));
    };
    if on.len() > 1 {
        return Some(multi_tap(&on, wet, dry, bpm));
    }
    let eighths = 256.0 * t[3];
    let ms = 10_000.0 * t[2] + eighths * 30_000.0 / bpm.max(1.0);
    // Moody's notes, in quarter notes; one that matches is kept as a note, to follow the tempo.
    const QUARTERS: [f64; 13] = [0.0, 0.125, 1.0 / 6.0, 0.25, 0.375, 1.0 / 3.0, 0.5, 0.75, 2.0 / 3.0, 1.0, 1.5, 2.0, 4.0];
    let note = (t[2] == 0.0).then(|| QUARTERS.iter().position(|q| *q > 0.0 && (q - eighths / 2.0).abs() < 1e-3)).flatten();
    s.set("note", note.unwrap_or(0) as f64, 0.0, 12.0);
    s.set("time", ms, 1.0, 4000.0);
    s.set("feedback", 100.0 * t[4], 0.0, 95.0);
    s.set("high_cut", 20_000.0 * t[5], 1000.0, 20_000.0);
    s.set("low_cut", 20_000.0 * t[6], 20.0, 2000.0);
    s.set("mix", mix(wet * t[9], dry), 0.0, 100.0);
    if (t[10] - 0.5).abs() > 1e-3 || (t[8] - 1.0).abs() > 1e-3 {
        lost.push("its tap's pan and width".into());
    }
    if t[7] < 1.0 {
        lost.push("its tap's lowered resolution".into());
    }
    Some(("Delay", lost, s.kind("delay")))
}

/// ReaDelay with more than one tap as Moody's Multi-tap: each tap on the coarsest grid that
/// holds them all (a tap counts as on a step within a tenth of one), its level from its
/// volume and its side from its pan. Multi-tap feeds the whole pattern back, where each of
/// Reaper's taps feeds back on its own: the strongest tap's feedback is taken.
fn multi_tap(taps: &[Vec<f64>], wet: f64, dry: f64, bpm: f64) -> Stock {
    // Each tap's time in quarter notes.
    let at: Vec<f64> = taps.iter().map(|t| 10_000.0 * t[2] * bpm.max(1.0) / 60_000.0 + 256.0 * t[3] / 2.0).collect();
    // Moody's grids, coarsest first: (place in `GRIDS`, a step in quarter notes).
    const GRIDS: [(usize, f64); 5] = [(4, 0.5), (3, 1.0 / 3.0), (2, 0.25), (1, 1.0 / 6.0), (0, 0.125)];
    let fits = |step: f64| at.iter().all(|q| ((q / step) - (q / step).round()).abs() < 0.1 && (q / step).round() <= 16.0);
    let (grid, step) = GRIDS.iter().copied().find(|&(_, step)| fits(step)).unwrap_or(GRIDS[4]);
    let mut s = Params::new();
    let mut lost = Vec::new();
    if !fits(step) {
        lost.push("its taps' exact times, which are moved to the nearest 1/32".into());
    }
    s.set("grid", grid as f64, 0.0, 4.0);
    for n in 1..=16 {
        s.set(&format!("step_{n}"), 0.0, 0.0, 100.0);
        s.set(&format!("side_{n}"), 0.0, 0.0, 2.0);
    }
    let mut last = 1;
    let mut dropped = 0;
    for (t, q) in taps.iter().zip(&at) {
        let n = ((q / step).round() as usize).clamp(1, 16);
        if s.0.get(&format!("step_{n}")).is_some_and(|v| *v > 0.0) {
            dropped += 1;
            continue;
        }
        last = last.max(n);
        s.set(&format!("step_{n}"), 100.0 * t[9], 0.0, 100.0);
        let pan = 2.0 * t[10] - 1.0;
        s.set(
            &format!("side_{n}"),
            if pan < -0.33 {
                1.0
            } else if pan > 0.33 {
                2.0
            } else {
                0.0
            },
            0.0,
            2.0,
        );
    }
    if dropped > 0 {
        lost.push(format!("{dropped} taps on a step another holds"));
    }
    // 8, 12 or 16 steps: the fewest that hold the last tap.
    s.set(
        "steps",
        if last <= 8 {
            0.0
        } else if last <= 12 {
            1.0
        } else {
            2.0
        },
        0.0,
        2.0,
    );
    let loudest = taps.iter().max_by(|a, b| a[9].total_cmp(&b[9])).unwrap_or(&taps[0]);
    let feedback = taps.iter().map(|t| t[4]).fold(0.0, f64::max);
    s.set("feedback", 100.0 * feedback, 0.0, 95.0);
    if feedback > 0.01 {
        lost.push("each tap's own feedback, which Multi-tap has for the whole pattern".into());
    }
    s.set("spread", 100.0, 0.0, 100.0);
    s.set("tone", 0.0, -100.0, 100.0);
    s.set("swing", 0.0, 0.0, 100.0);
    s.set("high_cut", 20_000.0 * loudest[5], 1000.0, 20_000.0);
    s.set("low_cut", 20_000.0 * loudest[6], 20.0, 2000.0);
    s.set("mix", mix(wet, dry), 0.0, 100.0);
    ("Multi-tap", lost, s.kind("multi_tap"))
}

/// ReaVerbate: wet and dry (amplitudes), room size, dampening, width (−1 to 1 as n), delay
/// (500 n ms), low-pass and high-pass (20 000 n Hz). It is a Freeverb: the room size sets
/// its combs' feedback to 0.7 + 0.28 n, whose decay over combs of about 31 ms is the time.
fn reaverbate(data: &[u8]) -> Option<Stock> {
    let p = floats(data)?;
    let at = |i: usize, or: f64| p.get(i).copied().unwrap_or(or);
    let mut s = Params::new();
    let room = at(2, 0.294);
    let g = 0.7 + 0.28 * room;
    s.set("size", 30.0 + 68.0 * room, 0.0, 100.0);
    s.set("decay", 3.0 * 0.0306 / -g.log10(), 0.2, 20.0);
    s.set("damping", 100.0 * at(3, 0.5), 0.0, 100.0);
    s.set("width", 100.0 * (2.0 * at(4, 1.0) - 1.0).abs(), 0.0, 100.0);
    s.set("predelay", 500.0 * at(5, 0.0), 0.0, 250.0);
    s.set("high_cut", 20_000.0 * at(6, 1.0), 1000.0, 20_000.0);
    s.set("low_cut", 20_000.0 * at(7, 0.0), 20.0, 1000.0);
    s.set("mix", mix(at(0, 0.5), at(1, 1.0)), 0.0, 100.0);
    Some(("Reverb", Vec::new(), s.kind("reverb")))
}

/// ReaVerb: a version as a negative float, −v floats after it (9 now: wet, dry, pre-verb,
/// FFT size, width, pan, two modes, one more; 4 in older presets), then the impulse's
/// elements, each a name, a NUL, a `u32` size and its floats. `ECHOGEN` is an echo
/// generator: its pre-delay and length in ms, a density, the level it starts at and the
/// level it ends at (rendered: the decay runs between the two over the length), and two
/// more. `VERBGEN` is a reverb generator: pre-delay and length in ms, gain, decay (from 0
/// to 100, see `VERBGEN_DECAY`), one more and stereo. `FILT` is a low-pass and a high-pass
/// (24 000 n Hz).
fn reaverb(data: &[u8]) -> Option<Stock> {
    let (head, elements) = reaverb_parts(data)?;
    let (wet, dry) = (head[1], head[2]);
    let mut s = Params::new();
    let mut lost = Vec::new();
    let (mut predelay, mut decay, mut found): (f64, f64, bool) = (f64::MAX, 0.0, false);
    let (mut low, mut high) = (20.0, 20_000.0);
    let file = elements.iter().any(|(name, _)| name == "FILELDR");
    for (name, body) in &elements {
        let v: Vec<f64> = body.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c) as f64).collect();
        match name.as_str() {
            // Its impulse from a file, which a convolution plays as it is.
            "FILELDR" => {}
            "ECHOGEN" | "VERBGEN" if file => lost.push(format!("its impulse's {} element", name.to_lowercase())),
            "ECHOGEN" if v.len() >= 5 => {
                found = true;
                predelay = predelay.min(v[0]);
                let (len, from, to) = (v[1] / 1000.0, v[3], v[4]);
                let fall = if to > 0.0 && from > to { 20.0 * (from / to).log10() } else { 0.0 };
                // Under 20 dB over its length, the impulse is heard to stop where it is cut.
                decay = decay.max(len * 60.0 / fall.max(20.0));
            }
            "VERBGEN" if v.len() >= 4 => {
                found = true;
                predelay = predelay.min(v[0]);
                // Heard to stop where its length cuts it.
                decay = decay.max(verbgen_decay(v[3]).min((v[1] / 1000.0).max(0.2)));
            }
            "FILT" if v.len() >= 2 => {
                high = 24_000.0 * v[0];
                low = 24_000.0 * v[1];
            }
            other => lost.push(format!("its impulse's {} element", other.to_lowercase())),
        }
    }
    if head.get(3).is_some_and(|p| *p > 0.0) {
        lost.push("its pre-verb".into());
    }
    if file {
        // Its response is the slot's file (`File`, the sixth).
        s.set("response", 5.0, 0.0, 5.0);
        s.set("length", 100.0, 10.0, 100.0);
        s.set("stretch", 100.0, 50.0, 150.0);
        s.set("predelay", 0.0, 0.0, 250.0);
        s.set("low_cut", low, 20.0, 1000.0);
        s.set("high_cut", high, 1000.0, 20_000.0);
        s.set("width", 100.0 * head.get(5).copied().unwrap_or(1.0), 0.0, 100.0);
        s.set("mix", mix(wet, dry), 0.0, 100.0);
        return Some(("Convolution", lost, s.kind("convolution")));
    }
    if !found {
        lost.push("its impulse, which no generator makes".into());
        decay = 2.0;
        predelay = 0.0;
    }
    s.set("decay", decay, 0.2, 20.0);
    s.set("predelay", predelay, 0.0, 250.0);
    s.set("low_cut", low, 20.0, 1000.0);
    s.set("high_cut", high, 1000.0, 20_000.0);
    s.set("mix", mix(wet, dry), 0.0, 100.0);
    Some(("Reverb", lost, s.kind("reverb")))
}

/// An element of a ReaVerb impulse: its name and its bytes.
type Element<'a> = (String, &'a [u8]);

/// ReaVerb's header (its version first) and its impulse's elements.
fn reaverb_parts(data: &[u8]) -> Option<(Vec<f64>, Vec<Element<'_>>)> {
    let mut r = Reader { b: data, at: 0 };
    let version = r.f32()?;
    let count = if version < 0.0 && version > -64.0 { -version as usize } else { 9 };
    let head: Vec<f64> = std::iter::once(Some(version)).chain((0..count).map(|_| r.f32())).collect::<Option<_>>()?;
    let mut elements = Vec::new();
    while r.at < data.len() {
        let rest = &data[r.at..];
        let name_len = rest.iter().position(|b| *b == 0)?;
        let name = String::from_utf8_lossy(&rest[..name_len]).into_owned();
        r.skip(name_len + 1)?;
        let size = r.u32()? as usize;
        elements.push((name, r.take(size)?));
    }
    Some((head, elements))
}

/// The impulse file of a ReaVerb, by its path: a `FILELDR` element, a `u32` (60 in the one
/// seen) and the path, NUL-ended.
fn reaverb_file(data: &[u8]) -> Option<String> {
    let (_, elements) = reaverb_parts(data)?;
    let body = elements.into_iter().find(|(name, _)| name == "FILELDR")?.1.get(4..)?;
    let path = &body[..body.iter().position(|b| *b == 0).unwrap_or(body.len())];
    Some(String::from_utf8_lossy(path).into_owned()).filter(|p| !p.is_empty())
}

/// The reverb generator's decay value against the time to fall 60 dB, rendered from
/// impulses by REAPER (the slope from −5 to −25 dB, with a length long enough not to cut it).
const VERBGEN_DECAY: [(f64, f64); 8] =
    [(10.0, 0.166), (30.0, 0.198), (50.0, 0.282), (70.0, 0.508), (85.0, 1.112), (93.85, 2.998), (97.0, 6.271), (99.0, 17.187)];

/// The seconds a reverb generator with `value` takes to fall 60 dB, between the measures
/// along the log of the time.
fn verbgen_decay(value: f64) -> f64 {
    let t = &VERBGEN_DECAY;
    let i = t.iter().position(|(v, _)| *v >= value).unwrap_or(t.len() - 1).max(1);
    let ((v0, s0), (v1, s1)) = (t[i - 1], t[i]);
    let k = ((value - v0) / (v1 - v0)).clamp(0.0, 1.0);
    (s0.ln() + k * (s1.ln() - s0.ln())).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plug_in_is_named_without_its_format_vendor_or_outputs() {
        assert_eq!(plain_name("VST3: Helix Native (Line 6)"), "Helix Native");
        assert_eq!(plain_name("VST3i: Kontakt 7 (Native Instruments) (64 out)"), "Kontakt 7");
        assert_eq!(plain_name("VST: ReaComp (Cockos)"), "ReaComp");
        assert_eq!(plain_name("CLAP: Surge XT Effects (Surge Synth Team)"), "Surge XT Effects");
    }

    #[test]
    fn a_reverb_generators_decay_runs_through_what_reaper_rendered() {
        for (value, secs) in VERBGEN_DECAY {
            assert!((verbgen_decay(value) - secs).abs() < 1e-9);
        }
        assert!(verbgen_decay(95.0) > 2.998 && verbgen_decay(95.0) < 6.271);
        assert_eq!(verbgen_decay(100.0), 17.187);
    }

    fn param(kind: &FxKind, name: &str) -> f64 {
        let FxKind::Builtin { params, .. } = kind else { panic!("not a built-in") };
        params[name]
    }

    /// The taps of ReaDelay's "snare rhythm" in The Great Nothing: a 1/16, a 1/8 and one at
    /// 0.19 of an eighth, each with its feedback, cuts, volume and pan.
    #[test]
    fn readelays_taps_go_onto_a_multi_taps_grid_with_their_levels_and_sides() {
        let taps: [[f32; 11]; 3] = [
            [0.0, 1.0, 0.0, 0.5 / 256.0, 0.0535, 0.64, 0.0075, 1.0, 1.0, 1.0, 0.166],
            [0.0, 1.0, 0.0, 1.0 / 256.0, 0.0590, 0.64, 0.0075, 1.0, 1.0, 0.688, 0.833],
            [0.0, 1.0, 0.0, 0.1914 / 256.0, 0.3186, 1.0, 0.0074, 1.0, 1.0, 0.5, 0.24],
        ];
        let mut data: Vec<u8> = [0u32, 0, 3, 44, 2, 2].iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend([0.24f32, 1.0].iter().flat_map(|v| v.to_le_bytes()));
        data.extend(taps.iter().flatten().flat_map(|v| v.to_le_bytes()));
        let (builtin, lost, kind) = readelay(&data, 120.0).unwrap();
        assert_eq!(builtin, "Multi-tap");
        // The tap at 0.19 of an eighth is on no grid: everything goes onto 1/32, the third tap to step 1.
        assert_eq!(param(&kind, "grid"), 0.0);
        let steps: Vec<f64> = (1..=8).map(|n| param(&kind, &format!("step_{n}"))).collect();
        assert!((steps[0] - 50.0).abs() < 0.01 && steps[1] == 100.0 && (steps[3] - 68.8).abs() < 0.01, "{steps:?}");
        assert_eq!([2, 4, 1].map(|n| param(&kind, &format!("side_{n}"))), [1.0, 2.0, 1.0]);
        assert_eq!(param(&kind, "steps"), 0.0);
        assert!((param(&kind, "feedback") - 31.86).abs() < 0.01);
        assert!(lost.iter().any(|l| l.contains("1/32")) && lost.iter().any(|l| l.contains("feedback")), "{lost:?}");
    }

    #[test]
    fn taps_on_a_coarser_grid_keep_it() {
        let tap = |eighths: f32| [0.0, 1.0, 0.0, eighths / 256.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.5];
        let mut data: Vec<u8> = [0u32, 0, 2, 44, 2, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend([1.0f32, 1.0].iter().flat_map(|v| v.to_le_bytes()));
        data.extend([tap(2.0 / 3.0), tap(4.0 / 3.0)].iter().flatten().flat_map(|v| v.to_le_bytes()));
        let (_, lost, kind) = readelay(&data, 120.0).unwrap();
        // A third and two thirds of a quarter: the first two steps of 1/8 triplets.
        assert_eq!((param(&kind, "grid"), param(&kind, "step_1"), param(&kind, "step_2")), (3.0, 100.0, 100.0));
        assert!(lost.is_empty(), "{lost:?}");
    }

    /// A ReaVerb that loads its impulse from a file, as REAPER 7.86 saved it: wet −12 dB, dry
    /// 0 dB, then a `FILELDR` element with the file's path.
    #[test]
    fn a_reaverb_with_an_impulse_file_becomes_a_convolution_of_that_file() {
        let path = "/IRs/IMreverbs/Bottle Hall.wav";
        let head = [-9.0f32, 0.251_188_6, 1.0, 0.0, 1.0, 1.0, 0.5, 1.0, 1.0, 2.0];
        let mut data: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend(b"FILELDR\0");
        data.extend((4 + path.len() as u32 + 1).to_le_bytes());
        data.extend(60u32.to_le_bytes());
        data.extend(path.as_bytes());
        data.push(0);
        let (builtin, lost, kind) = reaverb(&data).unwrap();
        assert_eq!(builtin, "Convolution");
        assert!(lost.is_empty(), "{lost:?}");
        assert_eq!(param(&kind, "response"), 5.0);
        assert!((param(&kind, "mix") - 20.07).abs() < 0.01, "{}", param(&kind, "mix"));
        assert_eq!(reaverb_file(&data).as_deref(), Some(path));
        // A reverb made by generators has no file.
        assert_eq!(reaverb_file(&head.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()), None);
    }

    /// "sweetverbo", a preset of REAPER's own in an older layout (version −4): a reverb
    /// generator of 862 ms at decay 93.85, then an echo generator.
    #[test]
    fn reaverbs_older_layout_and_its_reverb_generator_are_read() {
        let hex = "000080C02AFF743E0000803F000000000000803F5645524247454E00180000000000000091E057441DACB440DEB2BB42C1C88C42000080BF4543484F47454E001C000000CBF8B640B52375425DCDD33FA2C75F3F9951AF3C91CD8C409CC4003F";
        let data: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let (_, lost, kind) = reaverb(&data).unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        // The reverb generator decays in 3 s but stops at 863.5 ms; the echo generator's is shorter.
        assert!((param(&kind, "decay") - 0.8635).abs() < 1e-3, "{}", param(&kind, "decay"));
        assert_eq!(param(&kind, "predelay"), 0.0);
    }
}
