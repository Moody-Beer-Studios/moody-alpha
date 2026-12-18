//! Controller lanes (I-4, I-6) as the messages a plan plays: a track's automation lanes of
//! a CC, the pitch bend, the pressure or the program, sent to its instrument or its port
//! with the rest of its MIDI, and chased with it.
//!
//! A stepped lane (a switch, a choice, a program) sends a message where its value changes.
//! A continuous one is read every `EVERY` between its points and at each point, and sends
//! only what changed, so that a slow sweep is a few messages and a held value none: at most
//! one message per controller every 5 ms between points, never the same value twice. Before
//! its first point a lane holds that point's value, which is sent from the song's start.

use crate::midi::PlanEvent;
use moody_model::midi::program_of;
use moody_model::{AutoLane, Automation, ControlKind};

/// How often a continuous lane is read between its points, seconds.
pub(crate) const EVERY: f64 = 0.005;

/// The messages of `automation`'s controller lanes, on the first channel, added to `out`.
pub(crate) fn events(automation: &Automation, out: &mut Vec<PlanEvent>) {
    for (secs, kind, value) in values(automation) {
        push(kind, value, secs, out);
    }
}

/// What `automation`'s controller lanes send, lane by lane, each in order: when, which
/// message and its whole value (a program's with its bank, `midi::program_value`). None
/// while the automation is off, and of a bypassed lane. Playback and the `.mid` export both read this.
pub(crate) fn values(automation: &Automation) -> Vec<(f64, ControlKind, u32)> {
    let mut out = Vec::new();
    if !automation.mode.reads() {
        return out;
    }
    for lane in automation.lanes.iter().filter(|l| !l.points.is_empty() && !l.bypass) {
        if let Some(kind) = lane.target.control() {
            lane_values(lane, kind, &mut out);
        }
    }
    out
}

fn lane_values(lane: &AutoLane, kind: ControlKind, out: &mut Vec<(f64, ControlKind, u32)>) {
    let mut last: Option<u32> = None;
    let mut emit = |secs: f64, out: &mut Vec<(f64, ControlKind, u32)>| {
        let Some(v) = lane.value_at(secs) else { return };
        let value = whole(kind, v);
        if last == Some(value) {
            return;
        }
        last = Some(value);
        out.push((secs, kind, value));
    };
    emit(0.0, out);
    let points = &lane.points;
    for (n, p) in points.iter().enumerate() {
        // Of points at one time, the last says the value from there on.
        if points.get(n + 1).is_some_and(|q| q.t <= p.t) {
            continue;
        }
        emit(p.t, out);
        let Some(next) = points.get(n + 1) else { break };
        if !lane.stepped() {
            let mut k = 1.0;
            while p.t + k * EVERY < next.t - 1e-9 {
                emit(p.t + k * EVERY, out);
                k += 1.0;
            }
        }
    }
}

/// A lane's value as the whole number a message carries.
fn whole(kind: ControlKind, v: f64) -> u32 {
    let most = match kind {
        ControlKind::PitchBend => 16383.0,
        ControlKind::Program { .. } => f64::from(u32::MAX),
        _ => 127.0,
    };
    v.round().clamp(0.0, most) as u32
}

fn push(kind: ControlKind, value: u32, secs: f64, out: &mut Vec<PlanEvent>) {
    let mut put = |bytes: [u8; 3]| out.push(PlanEvent { secs, bytes });
    match kind {
        ControlKind::Cc(n) => put([0xb0, n & 127, value as u8]),
        ControlKind::PitchBend => put([0xe0, (value & 127) as u8, (value >> 7) as u8]),
        ControlKind::Pressure => put([0xd0, value as u8, 0]),
        ControlKind::Program { .. } => {
            let (bank, program) = program_of(value as f64);
            if let Some(b) = bank {
                put([0xb0, 0, ((b >> 7) & 127) as u8]);
                put([0xb0, 32, (b & 127) as u8]);
            }
            put([0xc0, program, 0]);
        }
    }
}
