//! Automation (X-7): lanes of points that move one parameter of a track, or of the master,
//! over time, and how the track plays them (its mode). A lane keeps its own scale (law,
//! least and most), so the document can be read, interpolated and drawn without the
//! processor or plug-in it names: a plug-in that is not installed keeps its lanes as they
//! are. Values are stored in the parameter's own unit (dB, pan from −1 to 1, a built-in's
//! unit, a plug-in's own range); between two points a lane moves evenly along its law, the
//! way its control moves (a fader by its law, a frequency by octaves), and a stepped one
//! holds until the next point. A point's `bend` curves the way to the next one (`bent`).

use crate::{AutoId, ControlKind, Error, FxId, SendId};
use serde::{Deserialize, Serialize};

/// The level a fader at its foot sets: silence, shown as −∞. An action takes only finite
/// numbers, and below the noise of any converter this is nothing.
pub const FADER_FLOOR_DB: f64 = -150.0;
pub const FADER_TOP_DB: f64 = 12.0;
/// The fader's law: position from 0 at the foot to 1 at the top, against dB, straight in
/// dB between these points. Most of the travel goes to −24…+6 dB, where mixing happens.
const LAW: [(f64, f64); 5] = [(0.0, FADER_FLOOR_DB), (0.05, -60.0), (0.2, -24.0), (0.92, 6.0), (1.0, FADER_TOP_DB)];

/// The level of a fader at `pos` (0 at the foot, 1 at the top).
pub fn fader_db(pos: f64) -> f64 {
    let pos = pos.clamp(0.0, 1.0);
    for w in LAW.windows(2) {
        let ((p0, d0), (p1, d1)) = (w[0], w[1]);
        if pos <= p1 {
            return d0 + (pos - p0) / (p1 - p0) * (d1 - d0);
        }
    }
    FADER_TOP_DB
}

/// Where a fader at `db` stands, from 0 to 1.
pub fn fader_pos(db: f64) -> f64 {
    if db <= FADER_FLOOR_DB {
        return 0.0;
    }
    for w in LAW.windows(2) {
        let ((p0, d0), (p1, d1)) = (w[0], w[1]);
        if db <= d1 {
            return p0 + (db - d0) / (d1 - d0) * (p1 - p0);
        }
    }
    1.0
}

/// How a track plays its lanes. A new track reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoMode {
    /// The lanes are not played: the controls are what they are set to.
    Off,
    /// The lanes are played, and the controls follow them.
    #[default]
    Read,
    /// As read; while playing, a control that is held writes what it does, and on release
    /// the lane goes back to the curve it had.
    Touch,
    /// As touch, but a control that was moved keeps writing its last value until the
    /// transport stops.
    Latch,
}

impl AutoMode {
    pub const ALL: [AutoMode; 4] = [AutoMode::Off, AutoMode::Read, AutoMode::Touch, AutoMode::Latch];

    /// What actions call it.
    pub fn name(self) -> &'static str {
        match self {
            AutoMode::Off => "off",
            AutoMode::Read => "read",
            AutoMode::Touch => "touch",
            AutoMode::Latch => "latch",
        }
    }

    pub fn from_name(name: &str) -> Option<AutoMode> {
        AutoMode::ALL.into_iter().find(|m| m.name() == name.trim().to_lowercase())
    }

    /// Whether the lanes play.
    pub fn reads(self) -> bool {
        self != AutoMode::Off
    }

    /// Whether moving a control while playing writes.
    pub fn writes(self) -> bool {
        matches!(self, AutoMode::Touch | AutoMode::Latch)
    }

    /// The one after it, as a click on the header's control steps through them.
    pub fn next(self) -> AutoMode {
        match self {
            AutoMode::Off => AutoMode::Read,
            AutoMode::Read => AutoMode::Touch,
            AutoMode::Touch => AutoMode::Latch,
            AutoMode::Latch => AutoMode::Off,
        }
    }

    fn is_read(&self) -> bool {
        *self == AutoMode::Read
    }
}

/// What a lane moves. Externally tagged, so that more kinds (a CC, D-11's notes) are more
/// variants.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoTarget {
    /// The fader, in dB.
    Gain,
    /// −1 is hard left, 1 hard right.
    Pan,
    /// 1 is muted, 0 is not.
    Mute,
    /// A send's level, in dB.
    Send { send: SendId },
    /// A parameter of an fx in the chain: a built-in's by its name, a plug-in's by its id
    /// written as a number.
    Param { fx: FxId, param: String },
    /// A MIDI controller of the track's output (I-4, I-6), 0–127: sent to its instrument,
    /// or to its hardware port, on the output's channel.
    Cc { number: u8 },
    /// The pitch bend, 0–16383, 8192 the centre.
    Bend,
    /// Channel pressure, 0–127.
    Pressure,
    /// The program, with its bank when it says one (`midi::program_value`).
    Program,
}

impl AutoTarget {
    /// As actions take it: `gain`, `pan`, `mute`, `send:<id>`, `fx:<id>:<param>`.
    pub fn key(&self) -> String {
        match self {
            AutoTarget::Gain => "gain".into(),
            AutoTarget::Pan => "pan".into(),
            AutoTarget::Mute => "mute".into(),
            AutoTarget::Send { send } => format!("send:{send}"),
            AutoTarget::Param { fx, param } => format!("fx:{fx}:{param}"),
            AutoTarget::Cc { number } => format!("cc:{number}"),
            AutoTarget::Bend => "bend".into(),
            AutoTarget::Pressure => "pressure".into(),
            AutoTarget::Program => "program".into(),
        }
    }

    /// What `key` wrote.
    pub fn parse(text: &str) -> Option<AutoTarget> {
        let text = text.trim();
        match text {
            "gain" | "volume" | "fader" => return Some(AutoTarget::Gain),
            "pan" => return Some(AutoTarget::Pan),
            "mute" => return Some(AutoTarget::Mute),
            "bend" | "pitch bend" | "pitchbend" => return Some(AutoTarget::Bend),
            "pressure" | "aftertouch" => return Some(AutoTarget::Pressure),
            "program" => return Some(AutoTarget::Program),
            _ => {}
        }
        if let Some(n) = text.strip_prefix("cc:").or_else(|| text.strip_prefix("cc")) {
            return n.trim().parse().ok().filter(|n| *n <= 127).map(|number| AutoTarget::Cc { number });
        }
        if let Some(send) = text.strip_prefix("send:") {
            return send.parse().ok().map(|send| AutoTarget::Send { send });
        }
        let (fx, param) = text.strip_prefix("fx:")?.split_once(':')?;
        let param = param.trim();
        (!param.is_empty()).then_some(AutoTarget::Param { fx: fx.parse().ok()?, param: param.to_string() })
    }

    /// The fx it moves a parameter of.
    pub fn fx(&self) -> Option<FxId> {
        match self {
            AutoTarget::Param { fx, .. } => Some(*fx),
            _ => None,
        }
    }

    /// Whether what it moves is heard before the track's fader: a parameter of an fx, or a
    /// message to its instrument (I-4). Such a lane is in a frozen or rendered file; the
    /// fader's, the pan's, the mute's and the sends' play after it.
    pub fn in_chain(&self) -> bool {
        self.fx().is_some() || self.control().is_some()
    }

    /// The MIDI message it sends, when it is a controller lane (I-4).
    pub fn control(&self) -> Option<ControlKind> {
        match self {
            AutoTarget::Cc { number } => Some(ControlKind::Cc(*number)),
            AutoTarget::Bend => Some(ControlKind::PitchBend),
            AutoTarget::Pressure => Some(ControlKind::Pressure),
            AutoTarget::Program => Some(ControlKind::Program { bank: None }),
            _ => None,
        }
    }

    /// The lane of a MIDI message's kind.
    pub fn of_control(kind: ControlKind) -> AutoTarget {
        match kind {
            ControlKind::Cc(number) => AutoTarget::Cc { number },
            ControlKind::PitchBend => AutoTarget::Bend,
            ControlKind::Pressure => AutoTarget::Pressure,
            ControlKind::Program { .. } => AutoTarget::Program,
        }
    }

    /// As the lane's header names what it sends when nothing else names it: "CC 69",
    /// "Pitch bend", "Pressure", "Program".
    pub fn midi_name(&self) -> Option<String> {
        Some(match self {
            AutoTarget::Cc { number } => format!("CC {number}"),
            AutoTarget::Bend => "Pitch bend".into(),
            AutoTarget::Pressure => "Pressure".into(),
            AutoTarget::Program => "Program".into(),
            _ => return None,
        })
    }
}

/// How a lane moves between its points, and how its values are spread over its control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Law {
    /// Evenly in the value.
    #[default]
    Linear,
    /// On the fader's law (`fader_pos`): a level.
    Fader,
    /// Evenly in the logarithm: a frequency by octaves, a time by doublings. Needs a least
    /// above 0.
    Log,
    /// Whole values that hold until the next point: a switch, a choice.
    Step,
}

/// A value at a time, seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoPoint {
    pub t: f64,
    pub v: f64,
    /// How the lane goes from here to the next point, −1 to 1 (`bent`): 0 is evenly, above
    /// it most of the way is made early, below it late. The last point's says nothing, and
    /// a stepped lane does not read it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl AutoPoint {
    pub fn new(t: f64, v: f64) -> Self {
        Self { t, v, bend: 0.0 }
    }

    /// The point with the way to the next one bent by `bend`, held to −1…1.
    pub fn bent(self, bend: f64) -> Self {
        Self { bend: if bend.is_finite() { bend.clamp(-1.0, 1.0) } else { 0.0 }, ..self }
    }
}

/// How far a segment bent by `bend` has got when `x` of its time has passed, both 0 to 1:
/// the curve of a fade's bend (`Fade::gain`), so 0 is `x` itself, 1 is nearly there after a
/// quarter and −1 has hardly left after three. Always from 0 at 0 to 1 at 1, never back.
pub fn bent(x: f64, bend: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if bend == 0.0 { x } else { x.powf(4f64.powf(-bend.clamp(-1.0, 1.0))) }
}

/// The bend of what is left of a segment bent by `bend` from `x` of its time on. The part
/// before `x` is the same curve again, with the same bend; the part after is not quite one
/// of them, and this is the one that meets it at its ends and in its middle.
pub fn bend_after(bend: f64, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    let from = bent(x, bend);
    if bend == 0.0 || x <= 0.0 || from >= 1.0 {
        return if x <= 0.0 { bend } else { 0.0 };
    }
    let middle = (bent(x + (1.0 - x) * 0.5, bend) - from) / (1.0 - from);
    if !(middle > 0.0 && middle < 1.0) {
        return 0.0;
    }
    // middle = 0.5 ^ (4 ^ -bend)
    let bend = -(middle.ln() / 0.5f64.ln()).ln() / 4f64.ln();
    if bend.is_finite() { bend.clamp(-1.0, 1.0) } else { 0.0 }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoLane {
    pub id: AutoId,
    pub target: AutoTarget,
    /// What it is called where people read it: "Gain", "EQ · Freq 2", "Send → Reverb".
    pub name: String,
    #[serde(default)]
    pub law: Law,
    pub min: f64,
    pub max: f64,
    /// By time; two at one time are a jump. No points is no automation: the control's own
    /// value plays.
    #[serde(default)]
    pub points: Vec<AutoPoint>,
    /// Not read and not written by a pass: the control's own value plays, and the points
    /// stay for when it is read again. Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass: bool,
}

/// A track's lanes and how it plays them. Not written while it has no lanes and reads,
/// so documents from before automation read and write unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    #[serde(default, skip_serializing_if = "AutoMode::is_read")]
    pub mode: AutoMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<AutoLane>,
}

impl Automation {
    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty() && self.mode == AutoMode::Read
    }

    pub fn lane(&self, id: AutoId) -> Option<&AutoLane> {
        self.lanes.iter().find(|l| l.id == id)
    }

    /// The lane that moves `target`.
    pub fn of(&self, target: &AutoTarget) -> Option<&AutoLane> {
        self.lanes.iter().find(|l| l.target == *target)
    }

    /// The lane that moves `target` as the track plays: none while the track does not read
    /// or the lane is bypassed. Whatever plays, sends or writes a lane asks here.
    pub fn read(&self, target: &AutoTarget) -> Option<&AutoLane> {
        self.of(target).filter(|l| self.mode.reads() && !l.bypass)
    }

    /// What `target` is at `t` as the track plays it: the lane's value while the lane is
    /// read and has points, else none (the control's own value).
    pub fn value_at(&self, target: &AutoTarget, t: f64) -> Option<f64> {
        self.read(target)?.value_at(t)
    }
}

/// Where a lane's points are kept: a track, or the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoOwner {
    Track(crate::TrackId),
    Master,
}

impl AutoLane {
    pub fn new(target: AutoTarget, name: impl Into<String>, law: Law, min: f64, max: f64) -> Self {
        Self { id: AutoId::new(), target, name: name.into(), law, min, max, points: Vec::new(), bypass: false }
    }

    /// A lane of a track's (or the master's) gain, pan or mute, or of a send's level.
    pub fn mix(target: AutoTarget, name: impl Into<String>) -> Self {
        let (law, min, max) = match target {
            AutoTarget::Pan => (Law::Linear, -1.0, 1.0),
            AutoTarget::Mute => (Law::Step, 0.0, 1.0),
            _ => (Law::Fader, FADER_FLOOR_DB, FADER_TOP_DB),
        };
        Self::new(target, name, law, min, max)
    }

    /// A controller lane (I-4) of `target`, named `name`, in whole values from `min` to
    /// `max`: a stepped one (a switch, a choice, a program) holds each value until the
    /// next point, a continuous one moves evenly between them.
    pub fn controller(target: AutoTarget, name: impl Into<String>, stepped: bool, min: f64, max: f64) -> Self {
        let law = if stepped { Law::Step } else { Law::Linear };
        Self::new(target, name, law, min, max)
    }

    pub fn stepped(&self) -> bool {
        self.law == Law::Step
    }

    /// `v` held to the lane's range, whole on a stepped lane.
    pub fn clamp(&self, v: f64) -> f64 {
        let v = v.clamp(self.min, self.max);
        if self.stepped() { v.round() } else { v }
    }

    /// Where `v` is along the lane's control, from 0 at its least to 1 at its most.
    pub fn position(&self, v: f64) -> f64 {
        if self.max <= self.min {
            return 0.0;
        }
        let v = v.clamp(self.min, self.max);
        match self.law {
            Law::Fader => fader_pos(v),
            Law::Log if self.min > 0.0 => (v / self.min).ln() / (self.max / self.min).ln(),
            _ => (v - self.min) / (self.max - self.min),
        }
    }

    /// The value at `pos` (0 to 1) along the lane's control.
    pub fn value(&self, pos: f64) -> f64 {
        let p = pos.clamp(0.0, 1.0);
        let v = match self.law {
            Law::Fader => fader_db(p),
            Law::Log if self.min > 0.0 => self.min * (self.max / self.min).powf(p),
            _ => self.min + p * (self.max - self.min),
        };
        self.clamp(v)
    }

    /// The value the lane plays at `t`: before the first point the first one's, after the
    /// last the last one's. None when it has no points. Never allocates: the audio thread
    /// calls it.
    pub fn value_at(&self, t: f64) -> Option<f64> {
        let points = &self.points;
        let first = points.first()?;
        // The first point after `t`; of points at one time, the later holds from then on.
        let next = points.partition_point(|p| p.t <= t);
        if next == 0 {
            return Some(first.v);
        }
        let a = points[next - 1];
        let Some(b) = points.get(next) else { return Some(a.v) };
        // On a point it is that point's value exactly, not one through the lane's law.
        if self.stepped() || b.t <= a.t || t == a.t {
            return Some(a.v);
        }
        Some(self.between(a, *b, t))
    }

    /// The value at `t` on the way from point `a` to the later `b`: along the lane's law,
    /// as `a` bends it. The one place a segment is worked out: playing, drawing and
    /// cutting all ask here.
    pub fn between(&self, a: AutoPoint, b: AutoPoint, t: f64) -> f64 {
        if self.stepped() || b.t <= a.t || t <= a.t {
            return a.v;
        }
        if t >= b.t {
            return b.v;
        }
        let x = bent((t - a.t) / (b.t - a.t), a.bend);
        let (pa, pb) = (self.position(a.v), self.position(b.v));
        self.value(pa + (pb - pa) * x)
    }

    /// The bend a point put at `t` needs for the lane to go on from there as it does: its
    /// own when there is a point there, else what is left of the segment `t` is in.
    pub fn bend_from(&self, t: f64) -> f64 {
        let next = self.points.partition_point(|p| p.t <= t);
        let (Some(a), Some(b)) = (next.checked_sub(1).map(|n| self.points[n]), self.points.get(next)) else { return 0.0 };
        if self.stepped() || b.t <= a.t {
            return 0.0;
        }
        bend_after(a.bend, (t - a.t) / (b.t - a.t))
    }

    /// A point at `t` that changes nothing: the lane's value there, bent as the lane goes
    /// on from there. None when it has no points.
    pub fn point_at(&self, t: f64) -> Option<AutoPoint> {
        Some(AutoPoint::new(t, self.value_at(t)?).bent(self.bend_from(t)))
    }

    /// The points from `start` to `end` replaced with `written` (its times held to that
    /// stretch), with the curve as it was kept on either side: what a pass of touch or latch,
    /// or a stroke of the Draw tool, leaves. A point is put at each end of the stretch at
    /// the value the lane had there, so that what lies outside it does not move: a bent
    /// segment cut by `start` keeps its bend (its first part is the same bend again), and
    /// one cut by `end` goes on as near as one bend says it (`bend_from`).
    pub fn written(&self, start: f64, end: f64, written: &[AutoPoint]) -> Vec<AutoPoint> {
        let (start, end) = (start.min(end), start.max(end));
        let before: Vec<AutoPoint> = self.points.iter().copied().filter(|p| p.t < start).collect();
        let after: Vec<AutoPoint> = self.points.iter().copied().filter(|p| p.t > end).collect();
        let mut out = before;
        let had = |t: f64| self.value_at(t);
        if let Some(v) = had(start).filter(|_| !self.points.is_empty() && written.first().is_none_or(|p| p.t > start)) {
            out.push(AutoPoint::new(start, v));
        }
        out.extend(written.iter().filter(|p| p.t >= start && p.t <= end).map(|p| AutoPoint { v: self.clamp(p.v), ..*p }));
        if let Some(v) = had(end).filter(|_| !after.is_empty() && written.last().is_none_or(|p| p.t < end)) {
            out.push(AutoPoint::new(end, v));
        }
        // What is left of a bent segment the stretch ends in goes on bent.
        if let Some(last) = out.last_mut().filter(|p| p.t == end && !after.is_empty()) {
            last.bend = self.bend_from(end);
        }
        out.extend(after);
        out
    }

    /// Whether the lane is well formed: a range, a name, and points in order with finite
    /// times from 0 and values in its range.
    pub fn problem(&self) -> Option<String> {
        if !(self.min.is_finite() && self.max.is_finite() && self.min < self.max) {
            return Some(format!("automation lane {} has no range", self.id));
        }
        if self.law == Law::Log && self.min <= 0.0 {
            return Some(format!("automation lane {} is on octaves from 0 or below", self.id));
        }
        let tolerance = (self.max - self.min) * 1e-9;
        for (n, p) in self.points.iter().enumerate() {
            if !(p.t.is_finite() && p.t >= 0.0 && p.v.is_finite()) {
                return Some(format!("a point of automation lane {} is not a time and a value", self.id));
            }
            if !(-1.0..=1.0).contains(&p.bend) {
                return Some(format!("a point of automation lane {} bends further than −1 to 1", self.id));
            }
            if p.v < self.min - tolerance || p.v > self.max + tolerance {
                return Some(format!("a point of automation lane {} is out of its range", self.id));
            }
            if n > 0 && self.points[n - 1].t > p.t {
                return Some(format!("the points of automation lane {} are not in order", self.id));
            }
        }
        None
    }
}

/// Lanes of one owner each move something else and have ids of their own.
pub(crate) fn check_automation(automation: &Automation) -> Result<(), Error> {
    for (n, lane) in automation.lanes.iter().enumerate() {
        if let Some(why) = lane.problem() {
            return Err(Error::Invalid(why));
        }
        let before = &automation.lanes[..n];
        if before.iter().any(|l| l.id == lane.id) {
            return Err(Error::Invalid(format!("automation lane {} is there twice", lane.id)));
        }
        if before.iter().any(|l| l.target == lane.target) {
            return Err(Error::Invalid(format!("two lanes automate {}", lane.target.key())));
        }
    }
    Ok(())
}

/// Thins a pass of written values: drops the points that a straight line (along the
/// lane's law) between the ones kept would give back within `tolerance` of the control's
/// travel (Ramer–Douglas–Peucker). The first and last always stay. A pass is straight
/// between its points: bends are not looked at, and the points kept keep theirs.
pub fn thin(lane: &AutoLane, points: &[AutoPoint], tolerance: f64) -> Vec<AutoPoint> {
    if points.len() <= 2 || lane.stepped() {
        // A switch only needs its changes.
        if lane.stepped() {
            let mut out: Vec<AutoPoint> = Vec::new();
            for (n, p) in points.iter().enumerate() {
                let last = n + 1 == points.len();
                if out.last().is_none_or(|q| q.v != p.v) || last {
                    out.push(*p);
                }
            }
            return out;
        }
        return points.to_vec();
    }
    let pos: Vec<(f64, f64)> = points.iter().map(|p| (p.t, lane.position(p.v))).collect();
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut todo = vec![(0, points.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let ((ta, va), (tb, vb)) = (pos[a], pos[b]);
        let mut worst = (0.0, a);
        for (i, (t, v)) in pos.iter().enumerate().take(b).skip(a + 1) {
            let line = if tb > ta { va + (vb - va) * (t - ta) / (tb - ta) } else { va };
            let off = (v - line).abs();
            if off > worst.0 {
                worst = (off, i);
            }
        }
        if worst.0 > tolerance {
            keep[worst.1] = true;
            todo.push((a, worst.1));
            todo.push((worst.1, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}
