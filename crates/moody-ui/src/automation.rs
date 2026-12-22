//! Automation in the window (X-7), apart from its rows in the timeline (`timeline/auto.rs`):
//! what a lane's value reads as, what a control shows while its lane plays, the lanes the
//! palette offers to add, and writing with touch and latch.
//!
//! **Touch and latch.** While playing, a control whose lane writes (the track's mode is
//! touch or latch) does not change the document as it is moved: it holds the lane at its
//! value in the engine (`Engine::touch`, heard at once) and the window keeps what it does
//! once a frame, at the transport's position. Touch lets go when the control does, and the
//! lane goes back to its curve over `RETURN`; latch holds the last value until the transport
//! stops. Then every lane written in the pass gets its stretch as one undo step ("Write
//! automation"), thinned to the points that shape it (`automation::thin`).

use crate::app::App;
use crate::palette::Choice;
use moody_dsp::fx::builtin;
use moody_model::{AutoId, AutoLane, AutoMode, AutoOwner, AutoPoint, AutoTarget, FxKind, TrackId, automation::thin};
use std::collections::{BTreeMap, BTreeSet};

/// Points of automation lanes, by lane and their places in it.
pub(crate) type Picked = BTreeMap<AutoId, BTreeSet<usize>>;

/// How long a lane takes to go back to its curve when a control in touch is let go, or
/// when the transport stops in latch.
pub(crate) const RETURN: f64 = 0.1;
/// What a pass may leave out when it is thinned: a part of the control's travel.
const THIN: f64 = 0.002;
/// The least time between two points a pass writes.
const EVERY: f64 = 1.0 / 120.0;

/// What the window keeps of automation besides the document.
#[derive(Default)]
pub(crate) struct Autos {
    /// The points selected, by lane and their places in it.
    pub points: Picked,
    /// The last `⌥`-click on a segment (its lane, its point, when): a second one soon
    /// after straightens it.
    pub bend_click: Option<(AutoId, usize, f64)>,
    /// The value of a row's selected points being typed in its header.
    pub typing: Option<(AutoId, crate::field::TextField)>,
    passes: Vec<Pass>,
}

/// What a control writes into one lane while the transport plays.
struct Pass {
    lane: AutoId,
    mode: AutoMode,
    /// What the control holds now.
    value: f64,
    /// The control is held (or, in latch, was moved and holds on).
    held: bool,
    /// The stretches written, each from where it began: a new one starts when a loop goes
    /// back or the control is taken again after a touch was let go.
    stretches: Vec<Vec<AutoPoint>>,
}

/// A track's, or (`None`) the master's, as the mixer names its strips.
pub(crate) fn owner(track: Option<TrackId>) -> AutoOwner {
    match track {
        Some(id) => AutoOwner::Track(id),
        None => AutoOwner::Master,
    }
}

impl App {
    /// The automation of `owner`.
    pub(crate) fn automation_of(&self, owner: AutoOwner) -> Option<&moody_model::Automation> {
        let project = self.session.project();
        match owner {
            AutoOwner::Track(id) => project.track(id).map(|t| &t.automation),
            AutoOwner::Master => Some(&project.props.master.automation),
        }
    }

    /// The lane `id`, with its owner.
    pub(crate) fn auto_lane(&self, id: AutoId) -> Option<(AutoOwner, &AutoLane)> {
        let project = self.session.project();
        let tracks = project.tracks_flat();
        let on_track = tracks.iter().find_map(|(t, _)| t.automation.lane(id).map(|l| (AutoOwner::Track(t.id), l)));
        on_track.or_else(|| project.props.master.automation.lane(id).map(|l| (AutoOwner::Master, l)))
    }

    /// The lane that moves `target` of `owner`, if there is one.
    pub(crate) fn lane_for(&self, owner: AutoOwner, target: &AutoTarget) -> Option<&AutoLane> {
        self.automation_of(owner)?.of(target)
    }

    /// What `target` of `owner` is set to on its control, its automation aside.
    pub(crate) fn control_value(&self, owner: AutoOwner, target: &AutoTarget) -> Option<f64> {
        let project = self.session.project();
        let track = match owner {
            AutoOwner::Track(id) => project.track(id),
            AutoOwner::Master => None,
        };
        let chain = match owner {
            AutoOwner::Track(_) => track.map(|t| t.props.fx.as_slice()).unwrap_or_default(),
            AutoOwner::Master => project.props.master.fx.as_slice(),
        };
        match target {
            AutoTarget::Gain => match owner {
                AutoOwner::Track(_) => track.map(|t| t.props.gain_db),
                AutoOwner::Master => Some(project.props.master.gain_db),
            },
            AutoTarget::Pan => track.map(|t| t.props.pan),
            AutoTarget::Mute => track.map(|t| if t.props.mute { 1.0 } else { 0.0 }),
            AutoTarget::Send { send } => track?.props.sends.iter().find(|s| s.id == *send).map(|s| s.gain_db),
            // A controller has no control of its own: what the device was left at.
            AutoTarget::Cc { .. } | AutoTarget::Bend | AutoTarget::Pressure | AutoTarget::Program => None,
            AutoTarget::Param { fx, param } => {
                let slot = chain.iter().find(|s| s.id == *fx)?;
                if moody_core::board::is_board(slot) {
                    return moody_core::board::value(slot, param).map(|(_, v)| v);
                }
                match &slot.kind {
                    FxKind::Builtin { name, params } => {
                        let desc = builtin(name)?.param(param)?;
                        Some(params.get(param).copied().unwrap_or(desc.default))
                    }
                    FxKind::Plugin { .. } => self.plugins.param_value(*fx, param.parse().ok()?),
                }
            }
        }
    }

    /// What `target` of `owner` plays now, when its lane plays: the value a control in a
    /// pass holds, else the lane's at the playhead. None when it is not automated, and the
    /// control shows its own value.
    pub(crate) fn automated_value(&self, owner: AutoOwner, target: &AutoTarget) -> Option<f64> {
        let automation = self.automation_of(owner)?;
        let lane = automation.of(target)?;
        if let Some(pass) = self.autos.passes.iter().find(|p| p.lane == lane.id && p.held) {
            return Some(pass.value);
        }
        automation.value_at(target, self.cursor())
    }

    /// What a control of `target` shows: its automation's value, else its own.
    pub(crate) fn shown_value(&self, owner: AutoOwner, target: &AutoTarget) -> Option<f64> {
        self.automated_value(owner, target).or_else(|| self.control_value(owner, target))
    }

    /// A value of `lane` as its control says it: "−6.0 dB", "L30", a plug-in's own text; a
    /// controller's as its track's device map names it ("Lead", "12 · Big Lead").
    pub(crate) fn auto_text(&self, lane: &AutoLane, v: f64) -> String {
        if lane.target.control().is_some() {
            let track = self.auto_lane(lane.id).and_then(|(owner, _)| match owner {
                AutoOwner::Track(id) => Some(id),
                AutoOwner::Master => None,
            });
            return crate::controllers::value_text(track.and_then(|t| self.device_map_of(t)), lane, v);
        }
        match &lane.target {
            AutoTarget::Gain | AutoTarget::Send { .. } => format!("{} dB", crate::mixer::db_text(v)),
            AutoTarget::Pan => crate::mixer::pan_text(v),
            AutoTarget::Mute => if v >= 0.5 { "muted" } else { "unmuted" }.into(),
            AutoTarget::Param { fx, param } => {
                let slot = self.find_fx(*fx).map(|(_, slot)| slot);
                if let Some((desc, _)) =
                    slot.as_ref().filter(|s| moody_core::board::is_board(s)).and_then(|s| moody_core::board::value(s, param))
                {
                    return crate::fxview::param_text("board", desc, v);
                }
                match slot.as_ref().map(|s| &s.kind) {
                    Some(FxKind::Builtin { name, .. }) => match builtin(name).and_then(|b| b.param(param)) {
                        Some(desc) => crate::fxview::param_text(name, desc, v),
                        None => format!("{v:.2}"),
                    },
                    _ => {
                        let id = param.parse().ok();
                        id.and_then(|id| self.plugins.param_text(*fx, id, v)).unwrap_or_else(|| format!("{v:.2}"))
                    }
                }
            }
            _ => format!("{v:.0}"),
        }
    }

    /// Sets the selected points of every row that has some, from the palette or a key: the
    /// first of each row to `value`, the others by the same difference.
    pub(crate) fn set_selected_values(&mut self, args: &serde_json::Value) {
        let typed = args.get("value").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
        let picked: Vec<(AutoId, Vec<usize>)> =
            self.autos.points.keys().map(|id| (*id, self.auto_selected(*id).into_iter().collect::<Vec<_>>())).collect();
        let picked: Vec<_> = picked.into_iter().filter(|(_, points)| !points.is_empty()).collect();
        if picked.is_empty() {
            self.message = "Select automation points first".into();
            return;
        }
        for (id, points) in picked {
            let Some(lane) = self.auto_lane(id).map(|(_, l)| l.clone()) else { continue };
            let Some(value) = self.parse_auto_value(&lane, &typed) else {
                self.message = format!("“{typed}” is not a value of {}", lane.name);
                continue;
            };
            let list: Vec<String> = points.iter().map(|n| n.to_string()).collect();
            self.act(
                "automation.set_values",
                serde_json::json!({ "lane": id.to_string(), "points": list.join(","), "value": value }),
            );
        }
    }

    /// What the palette puts in the value of the selected points before it is typed: the
    /// first's, as its row writes it.
    pub(crate) fn selected_value_text(&self) -> Option<String> {
        self.autos.points.keys().find_map(|id| self.selected_value(*id)).map(|(text, _)| text)
    }

    /// A value typed for `lane`, in the unit its text is written in: a level in dB, a pan
    /// as C, L20 or R20 (or a number, a percent past 1), muted or not, a parameter as its
    /// own box reads it, else a number.
    pub(crate) fn parse_auto_value(&self, lane: &AutoLane, text: &str) -> Option<f64> {
        let text = text.trim().to_lowercase().replace('−', "-");
        let number = |t: &str| {
            let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(t.len());
            t[..end].parse::<f64>().ok()
        };
        if lane.target.control().is_some() {
            return number(&text);
        }
        match &lane.target {
            AutoTarget::Gain | AutoTarget::Send { .. } => crate::mixer::parse_level(&text),
            AutoTarget::Pan => {
                let side = |t: &str, sign: f64| number(t.trim()).map(|n| sign * n / 100.0);
                match text.as_str() {
                    "c" | "centre" | "center" => Some(0.0),
                    t if t.starts_with('l') => side(&t[1..], -1.0),
                    t if t.starts_with('r') => side(&t[1..], 1.0),
                    t => number(t).map(|n| if n.abs() > 1.0 { n / 100.0 } else { n }),
                }
            }
            AutoTarget::Mute => match text.as_str() {
                "muted" | "mute" | "on" | "1" | "yes" => Some(1.0),
                "unmuted" | "unmute" | "off" | "0" | "no" => Some(0.0),
                _ => None,
            },
            AutoTarget::Param { fx, param } => {
                let slot = self.find_fx(*fx).map(|(_, slot)| slot);
                if let Some((desc, _)) =
                    slot.as_ref().filter(|s| moody_core::board::is_board(s)).and_then(|s| moody_core::board::value(s, param))
                {
                    return crate::fxview::parse_value(desc, &text);
                }
                match slot.as_ref().map(|s| &s.kind) {
                    Some(FxKind::Builtin { name, .. }) => match builtin(name).and_then(|b| b.param(param)) {
                        Some(desc) => crate::fxview::parse_value(desc, &text),
                        None => number(&text),
                    },
                    _ => number(&text),
                }
            }
            _ => number(&text),
        }
    }

    /// What a control of `target` on `owner` does with `value` as it is moved, when its
    /// automation has a say: in a pass (playing, the mode touch or latch) the lane is held
    /// there and written; otherwise a lane that plays keeps the control where it is, and
    /// says so. Whether it had a say; when not, the control sets its own value as usual.
    pub(crate) fn automate(&mut self, owner: AutoOwner, target: &AutoTarget, value: f64) -> bool {
        let Some(automation) = self.automation_of(owner) else { return false };
        let mode = automation.mode;
        // A bypassed lane is not read: the control is its own again, and a pass leaves it be.
        let Some(lane) = automation.read(target) else { return false };
        let (id, playing_points) = (lane.id, !lane.points.is_empty());
        if self.playing && mode.writes() {
            let value = lane.clamp(value);
            let at = self.engine.pos();
            // A stretch begins where the lane was when the control was taken.
            let was = self.curve_at(id, at).map(|v| vec![AutoPoint::new(at, v)]).unwrap_or_default();
            match self.autos.passes.iter_mut().find(|p| p.lane == id) {
                Some(pass) => {
                    if !pass.held {
                        pass.stretches.push(was);
                    }
                    pass.held = true;
                    pass.value = value;
                }
                None => self.autos.passes.push(Pass { lane: id, mode, value, held: true, stretches: vec![was] }),
            }
            self.engine.touch(id, Some(value));
            self.write_now(id, at);
            return true;
        }
        if !playing_points {
            return false;
        }
        let name = lane.name.clone();
        self.message = match mode {
            AutoMode::Read => format!("{name} follows its automation: set the track to touch or latch to write it while playing"),
            _ => format!("{name} follows its automation: play to write it, or draw it in its lane"),
        };
        true
    }

    /// As `automate` for a value set at once (typed, a double click, a switch): written as
    /// a touch that lets go again.
    pub(crate) fn automate_once(&mut self, owner: AutoOwner, target: &AutoTarget, value: f64) -> bool {
        let had = self.automate(owner, target, value);
        if had {
            self.let_go(owner, target);
        }
        had
    }

    /// Whose chain the fx `fx` is in.
    pub(crate) fn fx_owner(&self, fx: moody_model::FxId) -> AutoOwner {
        let track = self.find_fx(fx).and_then(|(track, _)| track);
        owner(track)
    }

    /// What parameter `param` of the fx `fx` plays now, when it is automated.
    pub(crate) fn fx_auto_value(&self, fx: moody_model::FxId, param: &str) -> Option<f64> {
        self.automated_value(self.fx_owner(fx), &AutoTarget::Param { fx, param: param.to_string() })
    }

    /// The control of `target` on `owner` is let go: in touch its lane goes back to its curve.
    pub(crate) fn let_go(&mut self, owner: AutoOwner, target: &AutoTarget) {
        let Some(id) = self.lane_for(owner, target).map(|l| l.id) else { return };
        let at = self.engine.pos();
        let Some(pass) = self.autos.passes.iter_mut().find(|p| p.lane == id && p.held && p.mode == AutoMode::Touch) else {
            return;
        };
        pass.held = false;
        let value = pass.value;
        if let Some(stretch) = pass.stretches.last_mut() {
            stretch.push(AutoPoint::new(at, value));
        }
        self.close_stretch(id, at);
        self.engine.touch(id, None);
    }

    /// The lane `id` goes back to its curve from `at`, over `RETURN`.
    fn close_stretch(&mut self, id: AutoId, at: f64) {
        let back = self.curve_at(id, at + RETURN);
        let Some(pass) = self.autos.passes.iter_mut().find(|p| p.lane == id) else { return };
        if let (Some(stretch), Some(back)) = (pass.stretches.last_mut(), back)
            && !stretch.is_empty()
        {
            stretch.push(AutoPoint::new(at + RETURN, back));
        }
    }

    /// What lane `id` was at `t` before the pass: its curve, or its control's value.
    fn curve_at(&self, id: AutoId, t: f64) -> Option<f64> {
        let (owner, lane) = self.auto_lane(id)?;
        lane.value_at(t).or_else(|| self.control_value(owner, &lane.target))
    }

    /// Writes what lane `id` holds at `at` into its pass, when the transport has moved on
    /// far enough; a transport that went back (a loop) begins a new stretch.
    fn write_now(&mut self, id: AutoId, at: f64) {
        let Some(pass) = self.autos.passes.iter_mut().find(|p| p.lane == id && p.held) else { return };
        let value = pass.value;
        let Some(stretch) = pass.stretches.last_mut() else { return };
        match stretch.last() {
            Some(last) if at < last.t - 1e-9 => {
                // Round the loop: the stretch so far ends where it was, and another begins.
                stretch.push(AutoPoint::new(last.t, value));
                pass.stretches.push(vec![AutoPoint::new(at, value)]);
            }
            Some(last) if at - last.t < EVERY && stretch.len() > 2 => {
                // Too soon after the last: it moves to the new value instead.
                let n = stretch.len();
                stretch[n - 1] = AutoPoint::new(last.t.max(at), value);
            }
            _ => stretch.push(AutoPoint::new(at, value)),
        }
    }

    /// Once a frame: each lane held writes at the transport's position, and a pass ends
    /// when the transport has stopped.
    pub(crate) fn tick_automation(&mut self) {
        if self.autos.passes.is_empty() {
            return;
        }
        if !self.playing {
            self.finish_passes();
            return;
        }
        let at = self.engine.pos();
        let held: Vec<AutoId> = self.autos.passes.iter().filter(|p| p.held).map(|p| p.lane).collect();
        for id in held {
            self.write_now(id, at);
        }
    }

    /// The transport stopped: latched lanes end where it stopped, and everything the pass
    /// wrote becomes one undo step.
    fn finish_passes(&mut self) {
        let at = self.engine.pos();
        let latched: Vec<AutoId> = self.autos.passes.iter().filter(|p| p.held).map(|p| p.lane).collect();
        for id in latched {
            self.write_now(id, at);
            self.close_stretch(id, at);
        }
        self.engine.release_touches();
        let passes = std::mem::take(&mut self.autos.passes);
        let mut writes = Vec::new();
        for pass in passes {
            let Some((_, lane)) = self.auto_lane(pass.lane) else { continue };
            for stretch in pass.stretches.into_iter().filter(|s| s.len() > 1) {
                let mut points = stretch;
                points.sort_by(|a, b| a.t.total_cmp(&b.t));
                let (start, end) = (points[0].t, points[points.len() - 1].t);
                writes.push((pass.lane, start, end, thin(lane, &points, THIN)));
            }
        }
        if writes.is_empty() {
            return;
        }
        self.store_plugin_states();
        let result = self.session.edit("Write automation", |t| {
            for (lane, start, end, points) in &writes {
                moody_core::write_automation(t, &lane.to_string(), *start, *end, points)?;
            }
            Ok(())
        });
        if let Err(e) = result {
            self.message = e.to_string();
        }
    }

    /// The points written so far in a pass on lane `id`, for drawing.
    pub(crate) fn pass_points(&self, id: AutoId) -> Vec<Vec<AutoPoint>> {
        self.autos.passes.iter().filter(|p| p.lane == id).flat_map(|p| p.stretches.clone()).collect()
    }

    /// Whether a pass is writing lane `id`.
    pub(crate) fn writing(&self, id: AutoId) -> bool {
        self.autos.passes.iter().any(|p| p.lane == id && p.held)
    }

    /// What `automation.add` can add to the selected tracks, or `track` when it is named:
    /// the fader, pan and mute, each send's level and every parameter of each fx.
    pub(crate) fn automation_choices(&self) -> Vec<Choice> {
        let selected = self.session.view().selection.tracks.clone();
        self.automation_choices_of(&selected)
    }

    /// As `automation_choices`, for `of` in place of the selected tracks.
    pub(crate) fn automation_choices_of(&self, of: &BTreeSet<TrackId>) -> Vec<Choice> {
        let project = self.session.project();
        let tracks: Vec<_> = project.tracks_flat().into_iter().map(|(t, _)| t).filter(|t| of.contains(&t.id)).collect();
        let one = tracks.len() == 1;
        let mut out = vec![
            Choice::new("Gain", "gain").noted("the fader"),
            Choice::new("Pan", "pan").noted("L100 to R100"),
            Choice::new("Mute", "mute").noted("on or off"),
        ];
        // What only one track has, when only one is chosen.
        let Some(track) = tracks.first().filter(|_| one) else { return out };
        let has = |target: &AutoTarget| track.automation.of(target).is_some();
        out.retain(|c| AutoTarget::parse(&c.value).is_none_or(|t| !has(&t)));
        // A track that plays MIDI: its controllers first, by the names its map gives them.
        let controllers = self.controller_choices(track);
        if !controllers.is_empty() {
            let mix = std::mem::take(&mut out);
            out = controllers.into_iter().take_while(|c| !c.title.starts_with("CC ")).collect();
            out.extend(mix);
            out.extend(self.controller_choices(track).into_iter().filter(|c| c.title.starts_with("CC ")));
        }
        for send in &track.props.sends {
            let to = project.track(send.to).map_or(String::new(), |t| t.props.name.clone());
            let target = AutoTarget::Send { send: send.id };
            if !has(&target) {
                out.push(Choice::new(format!("Send → {to}"), target.key()).noted("its level"));
            }
        }
        for slot in &track.props.fx {
            let title = crate::mixer::slot_title(slot);
            if moody_core::board::is_board(slot) {
                for (key, what) in moody_core::board::keys(slot) {
                    let target = AutoTarget::Param { fx: slot.id, param: key };
                    if !has(&target) {
                        out.push(Choice::new(format!("{title} · {what}"), target.key()).noted(&title));
                    }
                }
                continue;
            }
            match &slot.kind {
                FxKind::Builtin { name, .. } => {
                    for desc in builtin(name).map(|b| b.params).unwrap_or_default() {
                        let target = AutoTarget::Param { fx: slot.id, param: desc.name.to_string() };
                        let what =
                            if desc.group.is_empty() { desc.title.to_string() } else { format!("{} {}", desc.group, desc.title) };
                        if !has(&target) {
                            out.push(Choice::new(format!("{title} · {what}"), target.key()).noted(&title));
                        }
                    }
                }
                FxKind::Plugin { .. } => {
                    for p in self.plugins.params(slot.id).into_iter().filter(|p| !p.hidden && !p.read_only && p.automatable) {
                        let target = AutoTarget::Param { fx: slot.id, param: p.id.to_string() };
                        if !has(&target) {
                            out.push(Choice::new(format!("{title} · {}", p.name), target.key()).noted(&title));
                        }
                    }
                }
            }
        }
        out
    }

    /// Tells the session what the running plug-ins say of their parameters, so that
    /// `automation.add` can name and scale a lane of one. Before such an action runs.
    pub(crate) fn describe_plugins(&mut self) {
        let project = self.session.project();
        let mut slots: Vec<moody_model::FxId> = project.props.master.fx.iter().map(|s| s.id).collect();
        for (track, _) in project.tracks_flat() {
            slots.extend(track.props.fx.iter().filter(|s| matches!(s.kind, FxKind::Plugin { .. })).map(|s| s.id));
        }
        for fx in slots {
            let params = self.plugins.params(fx);
            if params.is_empty() {
                continue;
            }
            let described = params
                .into_iter()
                .map(|p| moody_core::PluginParam {
                    id: p.id,
                    name: p.name,
                    min: p.min,
                    max: p.max,
                    stepped: p.stepped || p.is_enum,
                })
                .collect();
            self.session.set_plugin_params(fx, described);
        }
    }

    /// The points of lane `id` that are selected, in order.
    pub fn auto_points_selected(&self, id: AutoId) -> Vec<usize> {
        self.auto_selected(id).into_iter().collect()
    }

    /// The points selected in lane `id`.
    pub(crate) fn auto_selected(&self, id: AutoId) -> BTreeSet<usize> {
        // An undo may have taken points away since they were picked.
        let len = self.auto_lane(id).map_or(0, |(_, l)| l.points.len());
        self.autos.points.get(&id).map(|points| points.iter().copied().filter(|n| *n < len).collect()).unwrap_or_default()
    }

    /// The points in `band` of the automation rows in the lanes at `lanes`, by lane.
    pub(crate) fn auto_points_in(&self, band: eframe::egui::Rect, lanes: eframe::egui::Rect) -> Picked {
        let mut found = Picked::new();
        for row in self.auto_rows(lanes) {
            let Some((_, lane)) = self.auto_lane(row.lane) else { continue };
            let inside = lane.points.iter().enumerate().filter(|(_, q)| band.contains(self.auto_point_pos(&row, lane, **q)));
            let chosen: BTreeSet<usize> = inside.map(|(n, _)| n).collect();
            if !chosen.is_empty() {
                found.insert(row.lane, chosen);
            }
        }
        found
    }

    /// `picked` as the automation actions take the points of several lanes.
    pub(crate) fn picks_arg(picked: impl IntoIterator<Item = (AutoId, Vec<usize>)>) -> String {
        let lanes = picked.into_iter().map(|(lane, points)| {
            let list: Vec<String> = points.iter().map(|n| n.to_string()).collect();
            format!("{lane}:{}", list.join(","))
        });
        lanes.collect::<Vec<_>>().join(";")
    }

    /// Backspace or Delete with points selected deletes them. Whether it did.
    pub(crate) fn delete_auto_points(&mut self) -> bool {
        let taken = std::mem::take(&mut self.autos.points);
        // Points of a lane out of sight (its track hidden or folded away, or the lanes not
        // shown) are not deleted unseen.
        let rows = self.track_rows();
        let shown = taken.keys().copied().filter(|lane| rows.iter().any(|r| r.autos.contains(lane)));
        // An undo may have taken points away since they were picked.
        let len = |lane: AutoId| self.auto_lane(lane).map_or(0, |(_, l)| l.points.len());
        let picked: Vec<(AutoId, Vec<usize>)> = shown
            .map(|lane| (lane, taken.get(&lane).into_iter().flatten().copied().filter(|n| *n < len(lane)).collect()))
            .filter(|(_, points): &(_, Vec<usize>)| !points.is_empty())
            .collect();
        if picked.is_empty() {
            return false;
        }
        self.act("automation.delete_points", serde_json::json!({ "picks": Self::picks_arg(picked) }));
        true
    }

    /// Sets the control of `target` on `owner` itself, as a preview: what a drag of an
    /// automation row's value does where its automation has no say (`automate`). A
    /// controller has no control of its own.
    pub(crate) fn set_control(&mut self, owner: AutoOwner, target: &AutoTarget, value: f64) {
        let AutoOwner::Track(track) = owner else { return };
        match target {
            AutoTarget::Gain => {
                self.only_track(track);
                self.preview("track.set_gain", serde_json::json!({ "db": value }));
            }
            AutoTarget::Pan => {
                self.only_track(track);
                self.preview("track.set_pan", serde_json::json!({ "pan": value }));
            }
            AutoTarget::Mute => {
                self.preview("track.set_mute", serde_json::json!({ "on": value >= 0.5, "tracks": track.to_string() }))
            }
            AutoTarget::Send { send } => {
                self.preview("send.set_level", serde_json::json!({ "send": send.to_string(), "db": value }))
            }
            AutoTarget::Param { fx, param } => {
                let plugin = self.find_fx(*fx).is_some_and(|(_, slot)| matches!(slot.kind, FxKind::Plugin { .. }));
                match (plugin, param.parse()) {
                    (true, Ok(id)) => _ = self.plugins.set_param(*fx, id, value),
                    (true, Err(_)) => {}
                    (false, _) => {
                        self.preview("fx.set_param", serde_json::json!({ "fx": fx.to_string(), "param": param, "value": value }))
                    }
                }
            }
            AutoTarget::Cc { .. } | AutoTarget::Bend | AutoTarget::Pressure | AutoTarget::Program => {}
        }
    }

    /// The lanes a pass writes now, and the values held: for tests.
    pub fn held_automation(&self) -> Vec<(AutoId, f64)> {
        self.autos.passes.iter().filter(|p| p.held).map(|p| (p.lane, p.value)).collect()
    }
}
