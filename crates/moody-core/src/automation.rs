//! Actions on automation (X-7): lanes are added by choosing what they move, points are
//! added, moved, bent, written and deleted, a track's mode is set, and `A` shows the lanes. Every
//! edit replaces the owner's whole automation (`Op::SetAutomation`), as comps are replaced.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, TIMELINE, always, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_dsp::fx::builtin;
use moody_model::{AutoId, AutoLane, AutoMode, AutoOwner, AutoPoint, AutoTarget, Automation, FxKind, FxSlot, Law, Op, TrackId};

pub(crate) fn actions() -> Vec<ActionDef> {
    const OWNER: &str = "A track's id, or \"master\"; empty is the selected tracks";
    const ADD: &[Param] = &[
        Param::text(
            "target",
            "What it moves: \"gain\", \"pan\", \"mute\", \"send:<send id>\" or \"fx:<fx id>:<parameter>\" (a built-in's parameter by name, a plug-in's by its number)",
            None,
        ),
        Param::text("track", OWNER, Some("")),
        Param::text("name", "What the lane is called; empty names it after what it moves", Some("")),
    ];
    const LANE: &[Param] = &[Param::text("lane", "An automation lane's id", None)];
    const TOGGLE: &[Param] = &[Param::text("track", "A track's id, for its rows alone; empty is every track's", Some(""))];
    const SHOW: &[Param] = &[
        Param::text("lane", "An automation lane's id; empty is every lane of the track", Some("")),
        Param::text("track", "A track's id, when no lane is named; empty is the selected tracks", Some("")),
    ];
    const RETARGET: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::text("target", "What it moves from now on, as `automation.add` takes it", None),
    ];
    const MODE: &[Param] =
        &[Param::text("mode", "\"off\", \"read\", \"touch\" or \"latch\"", None), Param::text("track", OWNER, Some(""))];
    const POINT: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::num("seconds", "Where the point is, seconds", None),
        Param::num("value", "Its value, in the parameter's unit (dB, pan from -1 to 1…); held to the lane's range", None),
    ];
    const SET_POINT: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::num("point", "Which point, counted from 0 in time order", None),
        Param::num("seconds", "Where it goes, seconds", None),
        Param::num("value", "Its value, in the parameter's unit; held to the lane's range", None),
    ];
    const BEND: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::num("point", "The point the segment starts at, counted from 0 in time order", None),
        Param::num(
            "bend",
            "How the lane goes from that point to the next, from -1 to 1: 0 evenly, above it most of the way early, below it late",
            Some(0.0),
        ),
    ];
    const POINTS: &[Param] = &[
        Param::text("lane", "An automation lane's id", Some("")),
        Param::text("points", "Which points, counted from 0 in time order, apart by commas: \"0,3,4\"", Some("")),
        Param::text("picks", "Points of several lanes at once, in place of lane and points: \"<lane>:0,3;<lane>:1\"", Some("")),
    ];
    const MOVE_POINTS: &[Param] = &[
        Param::text("lane", "An automation lane's id", Some("")),
        Param::text("points", "Which points, counted from 0 in time order, apart by commas: \"0,3,4\"", Some("")),
        Param::text("picks", "Points of several lanes at once, in place of lane and points: \"<lane>:0,3;<lane>:1\"", Some("")),
        Param::num("seconds", "How far later; negative is earlier", Some(0.0)),
        Param::num("by", "How far up along the control, as a part of its travel from -1 to 1", Some(0.0)),
    ];
    const LIFT: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::text("points", "Which points, counted from 0 in time order, apart by commas: \"0,3,4\"", None),
        Param::num("by", "How far up along the control, as a part of its travel from -1 to 1", None),
        Param::num("ramp", "How far outside the first and the last point the new points go, seconds", Some(LIFT_RAMP)),
    ];
    const SHAPE: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::text("points", "Which points, counted from 0 in time order, apart by commas: \"0,3,4\"", None),
        Param::text(
            "shape",
            "\"tilt_left\" or \"tilt_right\" (that end moves most, the other stays), \"scale\" (toward the foot of the control) or \"squeeze\" (toward the middle of the points' span)",
            None,
        ),
        Param::num(
            "by",
            "How far the handle goes up along the control, as a part of its travel: the tilted end, the highest point when scaled, the highest point's distance from the middle when squeezed",
            None,
        ),
    ];
    const VALUES: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::text("points", "Which points, counted from 0 in time order, apart by commas: \"0,3,4\"", None),
        Param::num(
            "value",
            "The first point's new value, in the parameter's unit; the others move by the same difference. Held to the lane's range",
            None,
        ),
    ];
    const WRITE: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::num("start", "Where the stretch written starts, seconds", None),
        Param::num("end", "Where it ends, seconds", None),
        Param::text(
            "points",
            "The points in it as seconds:value, apart by spaces: \"1.5:-6 2:0\"; a third number bends the way to the next: \"1.5:-6:0.5\"",
            Some(""),
        ),
    ];
    const RANGE: &[Param] = &[
        Param::text("lane", "An automation lane's id; empty is every lane of the selected tracks", Some("")),
        Param::num("start", "Where the stretch starts, seconds; absent is the time range's", Some(f64::NAN)),
        Param::num("end", "Where it ends, seconds; absent is the time range's", Some(f64::NAN)),
    ];
    const MOVE_RANGE: &[Param] = &[
        Param::text("lane", "An automation lane's id; empty is every lane of the selected tracks", Some("")),
        Param::num("seconds", "How far later; negative is earlier", None),
        Param::num("start", "Where the stretch starts, seconds; absent is the time range's", Some(f64::NAN)),
        Param::num("end", "Where it ends, seconds; absent is the time range's", Some(f64::NAN)),
    ];
    vec![
        edit("automation.toggle_bypass", "Bypass automation lane or turn it back on", GLOBAL, LANE, always, |t, a| {
            let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
            automation.lanes[at].bypass = !automation.lanes[at].bypass;
            set(t, owner, automation)
        }),
        edit("automation.toggle", "Show or hide automation lanes", TIMELINE, TOGGLE, always, toggle),
        edit("automation.hide", "Hide automation lane", TIMELINE, LANE, always, |t, a| {
            let (owner, automation, at) = lane_arg(t, a.text("lane"))?;
            t.view.auto_hidden.insert(automation.lanes[at].id);
            // The last one hidden hides the track's rows, and none of them stays hidden.
            if automation.lanes.iter().all(|l| t.view.auto_hidden.contains(&l.id)) {
                if let AutoOwner::Track(track) = owner {
                    t.view.auto_shown.remove(&track);
                }
                unhide(t, &automation);
            }
            Ok(())
        }),
        edit("automation.show", "Show hidden automation lanes", TIMELINE, SHOW, always, |t, a| {
            if !a.text("lane").trim().is_empty() {
                let (owner, automation, at) = lane_arg(t, a.text("lane"))?;
                t.view.auto_hidden.remove(&automation.lanes[at].id);
                if let AutoOwner::Track(track) = owner {
                    t.view.auto_shown.insert(track);
                }
                return Ok(());
            }
            for owner in owners(t, a.text("track"))? {
                unhide(t, &automation_of(t, owner));
                if let AutoOwner::Track(track) = owner {
                    t.view.auto_shown.insert(track);
                }
            }
            Ok(())
        }),
        edit("automation.set_target", "Move automation lane to another parameter", GLOBAL, RETARGET, always, retarget),
        edit("automation.add", "Add automation lane", GLOBAL, ADD, always, add),
        edit("automation.remove", "Remove automation lane", GLOBAL, LANE, always, |t, a| {
            let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
            automation.lanes.remove(at);
            set(t, owner, automation)
        }),
        edit("automation.set_mode", "Set automation mode", GLOBAL, MODE, always, |t, a| {
            let text = a.text("mode");
            let Some(mode) = AutoMode::from_name(text) else {
                return Err(Error::Refused(format!("a mode is off, read, touch or latch, not \"{}\"", text.trim())));
            };
            for owner in owners(t, a.text("track"))? {
                let automation = Automation { mode, ..automation_of(t, owner) };
                set(t, owner, automation)?;
            }
            Ok(())
        }),
        edit("automation.add_point", "Add automation point", TIMELINE, POINT, always, |t, a| {
            let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
            let lane = &mut automation.lanes[at];
            let at = time(a.num("seconds"))?;
            // On a bent segment it goes on bent, as the segment was.
            let point = AutoPoint::new(at, lane.clamp(a.num("value"))).bent(lane.bend_from(at));
            // After the points already at that time, so that it is the value from there on.
            let place = lane.points.partition_point(|p| p.t <= point.t);
            lane.points.insert(place, point);
            set(t, owner, automation)
        }),
        edit("automation.set_point", "Move automation point", TIMELINE, SET_POINT, always, |t, a| {
            let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
            let lane = &mut automation.lanes[at];
            let n = a.num("point");
            if n < 0.0 || n as usize >= lane.points.len() {
                return Err(Error::Refused(format!("the lane has no point {n}")));
            }
            let was = lane.points.remove(n as usize);
            let point = AutoPoint::new(time(a.num("seconds"))?, lane.clamp(a.num("value"))).bent(was.bend);
            let place = lane.points.partition_point(|p| p.t <= point.t);
            lane.points.insert(place, point);
            set(t, owner, automation)
        }),
        edit("automation.move_points", "Move automation points", TIMELINE, MOVE_POINTS, always, move_points),
        edit("automation.lift_points", "Lift automation points", TIMELINE, LIFT, always, lift_points),
        edit("automation.shape_points", "Tilt or scale automation points", TIMELINE, SHAPE, always, shape_points),
        edit("automation.set_values", "Set the value of automation points", TIMELINE, VALUES, always, set_values),
        edit("automation.set_bend", "Bend automation segment", TIMELINE, BEND, always, |t, a| {
            let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
            let lane = &mut automation.lanes[at];
            let (n, bend) = (a.num("point"), a.num("bend"));
            if n < 0.0 || n as usize >= lane.points.len() {
                return Err(Error::Refused(format!("the lane has no point {n}")));
            }
            if !bend.is_finite() {
                return Err(Error::Refused("a bend is a number from -1 to 1".into()));
            }
            if lane.stepped() {
                return Err(Error::Refused(format!("{} holds each value until the next: there is nothing to bend", lane.name)));
            }
            if n as usize + 1 == lane.points.len() {
                return Err(Error::Refused("the last point has no segment after it to bend".into()));
            }
            lane.points[n as usize] = lane.points[n as usize].bent(bend);
            set(t, owner, automation)
        }),
        edit("automation.delete_points", "Delete automation points", TIMELINE, POINTS, always, |t, a| {
            for (lane, points) in picked(a) {
                let (owner, mut automation, at) = lane_arg(t, &lane)?;
                let lane = &mut automation.lanes[at];
                let which = indices(&points, lane.points.len())?;
                let mut n = 0;
                lane.points.retain(|_| {
                    n += 1;
                    !which.contains(&(n - 1))
                });
                set(t, owner, automation)?;
            }
            Ok(())
        }),
        edit("automation.write", "Write automation", TIMELINE, WRITE, always, |t, a| {
            let points = parse_points(a.text("points"))?;
            write(t, a.text("lane"), a.num("start"), a.num("end"), &points)
        }),
        edit("automation.clear_range", "Clear automation in range", TIMELINE, RANGE, has_lanes, |t, a| {
            let (start, end) = stretch(t, a)?;
            for (owner, ids) in lanes_arg(t, a.text("lane"))? {
                let mut automation = automation_of(t, owner);
                for lane in automation.lanes.iter_mut().filter(|l| ids.contains(&l.id) && !l.points.is_empty()) {
                    // The curve outside stays as it was: its values at the edges are kept.
                    lane.points = lane.written(start, end, &[]);
                    lane.points.retain(|p| p.t <= start || p.t >= end);
                }
                set(t, owner, automation)?;
            }
            Ok(())
        }),
        edit("automation.move_range", "Move automation in range", TIMELINE, MOVE_RANGE, has_range, |t, a| {
            // The stretch is named while a drag is previewed: the range moves with each step.
            let (start, end) = stretch(t, a)?;
            let seconds = a.num("seconds").max(-start);
            for (owner, ids) in lanes_arg(t, a.text("lane"))? {
                let mut automation = automation_of(t, owner);
                for lane in automation.lanes.iter_mut().filter(|l| ids.contains(&l.id)) {
                    carry(lane, start, end, seconds, false);
                }
                set(t, owner, automation)?;
            }
            t.view.range = Some((start + seconds, end + seconds));
            Ok(())
        }),
    ]
}

fn has_lanes(s: &Session) -> bool {
    let project = s.project();
    !project.props.master.automation.lanes.is_empty() || project.tracks_flat().iter().any(|(t, _)| !t.automation.lanes.is_empty())
}

fn has_range(s: &Session) -> bool {
    s.view().range.is_some() && has_lanes(s)
}

fn time(seconds: f64) -> Result<f64, Error> {
    match seconds.is_finite() {
        true => Ok(seconds.max(0.0)),
        false => Err(Error::Refused("a point needs a time".into())),
    }
}

/// The stretch an action names, or the time range.
fn stretch(t: &Txn, a: &Args) -> Result<(f64, f64), Error> {
    let (start, end) = (a.num("start"), a.num("end"));
    let (start, end) = match (start.is_nan() || end.is_nan(), t.view.range) {
        (false, _) => (start, end),
        (true, Some(range)) => range,
        (true, None) => return Err(Error::Refused("set a time range, or say where".into())),
    };
    match start.is_finite() && end.is_finite() && end > start {
        true => Ok((start.max(0.0), end)),
        false => Err(Error::Refused("a stretch runs from a time to a later one".into())),
    }
}

/// The automation of `owner` as it is now.
pub(crate) fn automation_of(t: &Txn, owner: AutoOwner) -> Automation {
    match owner {
        AutoOwner::Track(id) => t.project().track(id).map(|track| track.automation.clone()).unwrap_or_default(),
        AutoOwner::Master => t.project().props.master.automation.clone(),
    }
}

/// Gives `owner` this automation, when it changes anything.
pub(crate) fn set(t: &mut Txn, owner: AutoOwner, automation: Automation) -> Result<(), Error> {
    if automation == automation_of(t, owner) {
        return Ok(());
    }
    t.apply(Op::SetAutomation { owner, automation })
}

/// The owners `text` names: a track, the master, or (empty) the selected tracks.
fn owners(t: &Txn, text: &str) -> Result<Vec<AutoOwner>, Error> {
    match text.trim() {
        "master" => Ok(vec![AutoOwner::Master]),
        "" => {
            let selected = &t.view.selection.tracks;
            let tracks = t.project().tracks_flat();
            let owners: Vec<AutoOwner> = tracks
                .iter()
                .filter(|(track, _)| selected.contains(&track.id))
                .map(|(track, _)| AutoOwner::Track(track.id))
                .collect();
            match owners.is_empty() {
                true => Err(Error::Refused("select a track, or name one".into())),
                false => Ok(owners),
            }
        }
        text => {
            let id: TrackId = text.parse().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
            match t.project().tracks_flat().iter().any(|(track, _)| track.id == id) {
                true => Ok(vec![AutoOwner::Track(id)]),
                false => Err(Error::Refused(format!("there is no track {id} here"))),
            }
        }
    }
}

/// Every owner of the project, the master last.
fn all_owners(t: &Txn) -> Vec<AutoOwner> {
    let tracks = t.project().tracks_flat();
    let mut out: Vec<AutoOwner> = tracks.iter().map(|(track, _)| AutoOwner::Track(track.id)).collect();
    out.push(AutoOwner::Master);
    out
}

/// The lane `text` names: its owner, the owner's automation, and where the lane is in it.
pub(crate) fn lane_arg(t: &Txn, text: &str) -> Result<(AutoOwner, Automation, usize), Error> {
    let id: AutoId = text.trim().parse().map_err(|_| Error::Refused(format!("not an automation lane's id: \"{text}\"")))?;
    for owner in all_owners(t) {
        let automation = automation_of(t, owner);
        if let Some(at) = automation.lanes.iter().position(|l| l.id == id) {
            return Ok((owner, automation, at));
        }
    }
    Err(Error::Refused(format!("there is no automation lane {id} here")))
}

/// The lanes `text` names, by owner: one lane, or (empty) every lane of the selected tracks.
fn lanes_arg(t: &Txn, text: &str) -> Result<Vec<(AutoOwner, Vec<AutoId>)>, Error> {
    if !text.trim().is_empty() {
        let (owner, automation, at) = lane_arg(t, text)?;
        return Ok(vec![(owner, vec![automation.lanes[at].id])]);
    }
    let owners = owners(t, "")?;
    Ok(owners.into_iter().map(|o| (o, automation_of(t, o).lanes.iter().map(|l| l.id).collect())).collect())
}

/// Point numbers as `"0,3,4"`, each one the lane has.
fn indices(text: &str, len: usize) -> Result<Vec<usize>, Error> {
    let mut out = Vec::new();
    for part in text.split([',', ' ', ';']).filter(|p| !p.trim().is_empty()) {
        match part.trim().parse::<usize>() {
            Ok(n) if n < len => out.push(n),
            _ => return Err(Error::Refused(format!("the lane has no point \"{}\"", part.trim()))),
        }
    }
    Ok(out)
}

/// Points as `"1.5:-6 2:0"`, or with a bend as `"1.5:-6:0.5"`.
fn parse_points(text: &str) -> Result<Vec<AutoPoint>, Error> {
    let mut out = Vec::new();
    for pair in text.split([' ', ',', ';']).filter(|p| !p.trim().is_empty()) {
        let mut parts = pair.split(':').map(|n| n.trim().parse::<f64>().ok().filter(|n| n.is_finite()));
        let parsed = (parts.next().flatten(), parts.next().flatten(), parts.next().unwrap_or(Some(0.0)), parts.next());
        match parsed {
            (Some(t), Some(v), Some(bend), None) => out.push(AutoPoint::new(t.max(0.0), v).bent(bend)),
            _ => return Err(Error::Refused(format!("not a point as seconds:value: \"{pair}\""))),
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(out)
}

/// Writes `points` over the stretch from `start` to `end` of a lane, the rest of the curve
/// as it was (`AutoLane::written`): what a pass of touch or latch and a stroke of the Draw
/// tool leave. For frontends that put several lanes in one step, as a pass does.
pub fn write(t: &mut Txn, lane: &str, start: f64, end: f64, points: &[AutoPoint]) -> Result<(), Error> {
    if !(start.is_finite() && end.is_finite()) {
        return Err(Error::Refused("a stretch runs from a time to a later one".into()));
    }
    let (owner, mut automation, at) = lane_arg(t, lane)?;
    let lane = &mut automation.lanes[at];
    lane.points = lane.written(start.max(0.0), end.max(0.0), points);
    set(t, owner, automation)
}

/// The points an action works on, by lane: those of `lane`, or of the lanes in `picks`.
fn picked(a: &Args) -> Vec<(String, String)> {
    let picks = a.text("picks");
    if picks.trim().is_empty() {
        return vec![(a.text("lane").to_string(), a.text("points").to_string())];
    }
    let parts = picks.split(';').filter(|p| !p.trim().is_empty());
    parts.map(|p| p.rsplit_once(':').unwrap_or((p, ""))).map(|(lane, points)| (lane.to_string(), points.to_string())).collect()
}

/// Moves points in time and along their controls: of one lane, or of several by the same
/// time and the same part of each one's travel.
fn move_points(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (picks, seconds, by) = (picked(a), a.num("seconds"), a.num("by"));
    // Not before time zero: the earliest of them all stops there, and the rest keep their
    // distance to it.
    let mut earliest = f64::INFINITY;
    for (lane, points) in &picks {
        let (_, automation, at) = lane_arg(t, lane)?;
        let lane = &automation.lanes[at];
        let which = indices(points, lane.points.len())?;
        earliest = which.iter().map(|n| lane.points[*n].t).fold(earliest, f64::min);
    }
    let seconds = seconds.max(-earliest);
    for (lane, points) in &picks {
        let (owner, mut automation, at) = lane_arg(t, lane)?;
        let lane = &mut automation.lanes[at];
        let which = indices(points, lane.points.len())?;
        let scale = lane.clone();
        for n in &which {
            let p = &mut lane.points[*n];
            p.t += seconds;
            // A move in time alone leaves the value as it is, to the last digit.
            if by != 0.0 {
                p.v = scale.value(scale.position(p.v) + by);
            }
        }
        lane.points.sort_by(|a, b| a.t.total_cmp(&b.t));
        set(t, owner, automation)?;
    }
    Ok(())
}

/// How far outside a lifted stretch its new points go: a step this short does not click.
pub const LIFT_RAMP: f64 = 0.010;

/// The points `points` of the lane `lane` names, sorted, with the owner and its automation.
fn lane_points(t: &Txn, a: &Args) -> Result<(AutoOwner, Automation, usize, Vec<usize>), Error> {
    let (owner, automation, at) = lane_arg(t, a.text("lane"))?;
    let mut which = indices(a.text("points"), automation.lanes[at].points.len())?;
    which.sort_unstable();
    which.dedup();
    if which.is_empty() {
        return Err(Error::Refused("name the points: \"0,3,4\"".into()));
    }
    Ok((owner, automation, at, which))
}

/// `automation.lift_points`: the points go up along the control by the same part of its
/// travel, and a new point just outside the first and the last of them holds the curve
/// beyond where it was, so that the rest stays and the step at each edge is a short ramp.
/// Where a point that stays lies that close already, it does that.
fn lift_points(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at, which) = lane_points(t, a)?;
    let (by, ramp) = (a.num("by"), a.num("ramp"));
    if !by.is_finite() || !ramp.is_finite() || ramp < 0.0 {
        return Err(Error::Refused("a lift is a number, and its ramp no shorter than none".into()));
    }
    let lane = &mut automation.lanes[at];
    let was = lane.clone();
    let (first, last) = (was.points[which[0]].t, was.points[which[which.len() - 1]].t);
    let stays = |n: usize| !which.contains(&n);
    let near_before = was.points.iter().enumerate().any(|(n, p)| stays(n) && p.t < first && p.t >= first - ramp);
    let near_after = was.points.iter().enumerate().any(|(n, p)| stays(n) && p.t > last && p.t <= last + ramp);
    for n in &which {
        let p = &mut lane.points[*n];
        p.v = was.value(was.position(p.v) + by);
    }
    // Before time zero there is nothing to hold.
    let mut edges = Vec::new();
    if !near_before && first - ramp >= 0.0 && ramp > 0.0 {
        edges.extend(was.value_at(first - ramp).map(|v| AutoPoint::new(first - ramp, v).bent(was.bend_from(first - ramp))));
    }
    if !near_after && ramp > 0.0 {
        edges.extend(was.value_at(last + ramp).map(|v| AutoPoint::new(last + ramp, v).bent(was.bend_from(last + ramp))));
    }
    for point in edges {
        let place = lane.points.partition_point(|p| p.t <= point.t);
        lane.points.insert(place, point);
    }
    set(t, owner, automation)
}

/// `automation.shape_points`: tilts the points from one end, scales them toward the foot
/// of the control, or squeezes them toward the middle of their span, along the control.
fn shape_points(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at, which) = lane_points(t, a)?;
    let by = a.num("by");
    if !by.is_finite() {
        return Err(Error::Refused("how far is a number".into()));
    }
    if which.len() < 2 {
        return Err(Error::Refused("shaping takes two points or more".into()));
    }
    let lane = &mut automation.lanes[at];
    let was = lane.clone();
    let pos: Vec<f64> = which.iter().map(|n| was.position(was.points[*n].v)).collect();
    let (t0, t1) = (was.points[which[0]].t, was.points[which[which.len() - 1]].t);
    let span = (t1 - t0).max(f64::EPSILON);
    let (lo, hi) = pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mid = (lo + hi) / 2.0;
    let shape = a.text("shape").trim();
    let to = |n: usize, p: f64| -> Result<f64, Error> {
        let along = (was.points[n].t - t0) / span;
        Ok(match shape {
            "tilt_right" => p + by * along,
            "tilt_left" => p + by * (1.0 - along),
            // The highest goes by `by`; the foot stays.
            "scale" if hi > 0.0 => p * ((hi + by) / hi).max(0.0),
            "scale" => p,
            "squeeze" if hi > mid => mid + (p - mid) * ((hi - mid + by) / (hi - mid)).max(0.0),
            "squeeze" => p,
            other => return Err(Error::Refused(format!("a shape is tilt_left, tilt_right, scale or squeeze, not \"{other}\""))),
        })
    };
    for (n, p) in which.iter().zip(&pos) {
        lane.points[*n].v = was.value(to(*n, *p)?);
    }
    set(t, owner, automation)
}

/// `automation.set_values`: the first point takes the value, and the others move by the
/// same difference in the parameter's unit, each held to the lane's range.
fn set_values(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at, which) = lane_points(t, a)?;
    let value = a.num("value");
    if !value.is_finite() {
        return Err(Error::Refused("a value is a number".into()));
    }
    let lane = &mut automation.lanes[at];
    let by = lane.clamp(value) - lane.points[which[0]].v;
    for n in &which {
        lane.points[*n].v = lane.clamp(lane.points[*n].v + by);
    }
    set(t, owner, automation)
}

/// Moves (or copies, with `copy`) the points of `lane` from `start` to `end` by `seconds`,
/// shape and all: where they land replaces what was there, and the curve on either side
/// of where they were and where they land keeps its values. What a Range drag and the
/// items that automation follows do.
pub(crate) fn carry(lane: &mut AutoLane, start: f64, end: f64, seconds: f64, copy: bool) {
    if lane.points.is_empty() || seconds == 0.0 || end <= start {
        return;
    }
    // The stretch as it plays, its edges included; a bent segment the start cuts goes on
    // bent, and what the stretch lands before is `written`'s to bend.
    let mut moved: Vec<AutoPoint> = Vec::new();
    moved.extend(lane.point_at(start));
    moved.extend(lane.points.iter().copied().filter(|p| p.t > start && p.t < end));
    moved.extend(lane.value_at(end).map(|v| AutoPoint::new(end, v)));
    if !copy {
        // Left behind, the curve runs from what is before to what is after.
        let kept = lane.written(start, end, &[]);
        lane.points = kept.into_iter().filter(|p| p.t <= start || p.t >= end).collect();
    }
    let (to, to_end) = ((start + seconds).max(0.0), (end + seconds).max(0.0));
    let shifted: Vec<AutoPoint> = moved.iter().map(|p| AutoPoint { t: p.t + seconds, ..*p }).filter(|p| p.t >= 0.0).collect();
    lane.points = lane.written(to, to_end, &shifted);
}

/// The lanes of `track` follow its items from `spans` moved (or copied) by `seconds`.
pub(crate) fn follow(t: &mut Txn, track: TrackId, spans: &[(f64, f64)], seconds: f64, copy: bool) -> Result<(), Error> {
    let owner = AutoOwner::Track(track);
    let mut automation = automation_of(t, owner);
    if automation.lanes.iter().all(|l| l.points.is_empty()) {
        return Ok(());
    }
    for lane in &mut automation.lanes {
        for (start, end) in spans {
            carry(lane, *start, *end, seconds, copy);
        }
    }
    set(t, owner, automation)
}

/// `automation.add`: a lane of what `target` names on each owner, scaled as its control
/// is, and the lanes shown.
fn add(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let text = a.text("target");
    let target = AutoTarget::parse(text).ok_or_else(|| {
        Error::Refused(format!(
            "automation moves \"gain\", \"pan\", \"mute\", \"send:<id>\" or \"fx:<id>:<parameter>\", not \"{}\"",
            text.trim()
        ))
    })?;
    // A send or an fx is on one track (or the master): the lane goes there.
    let owners = match &target {
        AutoTarget::Send { send } => {
            let tracks = t.project().tracks_flat();
            let on = tracks.iter().find(|(track, _)| track.props.sends.iter().any(|s| s.id == *send));
            vec![AutoOwner::Track(on.ok_or_else(|| Error::Refused(format!("there is no send {send} here")))?.0.id)]
        }
        AutoTarget::Param { fx, .. } => vec![chain_owner(t, *fx)?],
        _ => owners(t, a.text("track"))?,
    };
    for owner in owners {
        let mut automation = automation_of(t, owner);
        if automation.of(&target).is_some() {
            continue;
        }
        let mut lane = scale(t, owner, &target)?;
        if !a.text("name").trim().is_empty() {
            lane.name = a.text("name").trim().to_string();
        }
        automation.lanes.push(lane);
        set(t, owner, automation)?;
        // Adding one shows its track's rows.
        if let AutoOwner::Track(track) = owner {
            t.view.auto_shown.insert(track);
        }
    }
    Ok(())
}

/// No lane of `automation` is hidden any more.
fn unhide(t: &mut Txn, automation: &Automation) {
    for lane in &automation.lanes {
        t.view.auto_hidden.remove(&lane.id);
    }
}

/// Shows or hides the automation rows: of one track, and showing them brings back those
/// hidden one by one; or of every track, all hidden while any shows, else all that have lanes.
fn toggle(t: &mut Txn, a: &Args) -> Result<(), Error> {
    if a.text("track").trim().is_empty() {
        let with_lanes: Vec<(TrackId, Automation)> = t
            .project()
            .tracks_flat()
            .iter()
            .filter(|(track, _)| !track.automation.lanes.is_empty())
            .map(|(track, _)| (track.id, track.automation.clone()))
            .collect();
        if with_lanes.iter().any(|(id, _)| t.view.auto_shown.contains(id)) {
            t.view.auto_shown.clear();
            return Ok(());
        }
        for (id, automation) in with_lanes {
            t.view.auto_shown.insert(id);
            unhide(t, &automation);
        }
        return Ok(());
    }
    for owner in owners(t, a.text("track"))? {
        let AutoOwner::Track(track) = owner else { continue };
        if !t.view.auto_shown.remove(&track) {
            t.view.auto_shown.insert(track);
            unhide(t, &automation_of(t, owner));
        }
    }
    Ok(())
}

/// Gives a lane another parameter to move, in its place among its track's lanes and with
/// its switch. Only a lane without points: a point's value is in its parameter's unit, and
/// what it would be in another's is not for this to guess.
fn retarget(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at) = lane_arg(t, a.text("lane"))?;
    let text = a.text("target");
    let target =
        AutoTarget::parse(text).ok_or_else(|| Error::Refused(format!("\"{}\" is not something a lane can move", text.trim())))?;
    if automation.lanes[at].target == target {
        return Ok(());
    }
    if !automation.lanes[at].points.is_empty() {
        return Err(Error::Refused(format!(
            "{} has points: only an empty lane moves to another parameter",
            automation.lanes[at].name
        )));
    }
    if let Some(other) = automation.of(&target) {
        return Err(Error::Refused(format!("{} has a lane already", other.name)));
    }
    let lane = scale(t, owner, &target)?;
    let was = &automation.lanes[at];
    automation.lanes[at] = AutoLane { id: was.id, bypass: was.bypass, ..lane };
    set(t, owner, automation)
}

/// The owner whose chain holds the fx.
fn chain_owner(t: &Txn, fx: moody_model::FxId) -> Result<AutoOwner, Error> {
    let tracks = t.project().tracks_flat();
    if let Some((track, _)) = tracks.iter().find(|(track, _)| track.props.fx.iter().any(|s| s.id == fx)) {
        return Ok(AutoOwner::Track(track.id));
    }
    match t.project().props.master.fx.iter().any(|s| s.id == fx) {
        true => Ok(AutoOwner::Master),
        false => Err(Error::Refused(format!("there is no fx {fx} here"))),
    }
}

fn slot_of(t: &Txn, owner: AutoOwner, fx: moody_model::FxId) -> Option<FxSlot> {
    let chain = match owner {
        AutoOwner::Track(id) => t.project().track(id)?.props.fx.clone(),
        AutoOwner::Master => t.project().props.master.fx.clone(),
    };
    chain.into_iter().find(|s| s.id == fx)
}

/// A new lane of `target` on `owner`, named and scaled after what it moves.
pub(crate) fn scale(t: &Txn, owner: AutoOwner, target: &AutoTarget) -> Result<AutoLane, Error> {
    let master = matches!(owner, AutoOwner::Master);
    match target {
        AutoTarget::Cc { .. } | AutoTarget::Bend | AutoTarget::Pressure | AutoTarget::Program => match owner {
            AutoOwner::Master => Err(Error::Refused("the master sends no MIDI: a controller lane goes on a track".into())),
            AutoOwner::Track(track) => Ok(crate::controllers::lane(t, track, target)),
        },
        AutoTarget::Gain => Ok(AutoLane::mix(target.clone(), "Gain")),
        AutoTarget::Pan | AutoTarget::Mute if master => Err(Error::Refused("the master has no pan or mute to automate".into())),
        AutoTarget::Pan => Ok(AutoLane::mix(target.clone(), "Pan")),
        AutoTarget::Mute => Ok(AutoLane::mix(target.clone(), "Mute")),
        AutoTarget::Send { send } => {
            let to = t.project().tracks_flat().iter().find_map(|(track, _)| {
                let s = track.props.sends.iter().find(|s| s.id == *send)?;
                Some(t.project().track(s.to).map_or(String::new(), |to| to.props.name.clone()))
            });
            Ok(AutoLane::mix(target.clone(), format!("Send → {}", to.unwrap_or_default())))
        }
        AutoTarget::Param { fx, param } => {
            let slot = slot_of(t, owner, *fx).ok_or_else(|| Error::Refused(format!("there is no fx {fx} here")))?;
            match &slot.kind {
                FxKind::Builtin { .. } if crate::board::is_board(&slot) => {
                    let (desc, title) = crate::board::desc_of(&slot.board(), param)?;
                    let law = if desc.unit.stepped() {
                        Law::Step
                    } else if desc.unit.skewed() && desc.min > 0.0 {
                        Law::Log
                    } else {
                        Law::Linear
                    };
                    Ok(AutoLane::new(target.clone(), format!("Pedal board › {title}"), law, desc.min, desc.max))
                }
                FxKind::Builtin { name, .. } => {
                    let known = builtin(name).ok_or_else(|| Error::Refused(format!("this Moody has no built-in \"{name}\"")))?;
                    let Some(desc) = known.param(param) else {
                        let names: Vec<&str> = known.params.iter().map(|p| p.name).collect();
                        return Err(Error::Refused(format!(
                            "{} has the parameters {}, not \"{param}\"",
                            known.title,
                            names.join(", ")
                        )));
                    };
                    let law = if desc.unit.stepped() {
                        Law::Step
                    } else if desc.unit.skewed() && desc.min > 0.0 {
                        Law::Log
                    } else {
                        Law::Linear
                    };
                    let title = match desc.group {
                        "" => desc.title.to_string(),
                        group => format!("{group} {}", desc.title),
                    };
                    Ok(AutoLane::new(target.clone(), format!("{} · {title}", known.title), law, desc.min, desc.max))
                }
                FxKind::Plugin { name, .. } => {
                    let id: u32 = param
                        .parse()
                        .map_err(|_| Error::Refused(format!("a plug-in's parameter is a number, not \"{param}\"")))?;
                    let found = t.plugin_params.get(fx).and_then(|ps| ps.iter().find(|p| p.id == id));
                    let Some(p) = found else {
                        return Err(Error::Refused(format!("“{name}” is not running, so its parameter {id} is not known")));
                    };
                    let law = if p.stepped { Law::Step } else { Law::Linear };
                    let (min, max) = if p.max > p.min { (p.min, p.max) } else { (p.min, p.min + 1.0) };
                    Ok(AutoLane::new(target.clone(), format!("{name} · {}", p.name), law, min, max))
                }
            }
        }
    }
}

/// The lanes of an fx or a send that is gone go with it: what `fx.remove`, `send.remove`
/// and a move of an fx to another chain call, in the same step.
pub(crate) fn drop_targets(t: &mut Txn, gone: impl Fn(&AutoTarget) -> bool) -> Result<(), Error> {
    for owner in all_owners(t) {
        let mut automation = automation_of(t, owner);
        automation.lanes.retain(|l| !gone(&l.target));
        set(t, owner, automation)?;
    }
    Ok(())
}

/// Moves the lanes of the fx `fx` from one owner to another, as the fx moves between chains.
pub(crate) fn move_fx_lanes(t: &mut Txn, fx: moody_model::FxId, from: AutoOwner, to: AutoOwner) -> Result<(), Error> {
    if from == to {
        return Ok(());
    }
    let mut source = automation_of(t, from);
    let moving: Vec<AutoLane> = source.lanes.iter().filter(|l| l.target.fx() == Some(fx)).cloned().collect();
    if moving.is_empty() {
        return Ok(());
    }
    source.lanes.retain(|l| l.target.fx() != Some(fx));
    set(t, from, source)?;
    let mut dest = automation_of(t, to);
    dest.lanes.extend(moving);
    set(t, to, dest)
}
