//! Choosing the audio devices, from the settings window's Audio place and from the palette,
//! and the monitor section beside the master (X-8). Both are this machine's settings
//! (`machine.rs`): never the document, never an undo step, never in a render. Where a
//! track's outputs go (T-5) is the document's, set with `track.set_output`; what the
//! device has of them is said here.
//!
//! Real devices are opened on the engine's device thread, so choosing one never stalls
//! the window: the window says "Opening…" until the engine says how it went.

use crate::app::App;
use crate::machine::MonitorSection;
use crate::mixer::{FLOOR_DB, db_text};
use crate::palette::Choice;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, pos2, vec2};
use moody_engine::{BUFFERS, Choice as Devices, DeviceInfo, RENDER_AHEAD_MS, StopMode, has_output, pick};
use moody_model::{Output, Track};
use serde_json::Value;

/// The height of the monitor strip's buttons, and of its fx rows.
const BUTTON_H: f32 = 18.0;

/// The monitor strip's width, right of the master's.
pub(crate) const MONITOR_W: f32 = 72.0;

/// The monitor strip, right of the master's (X-8).
#[derive(Clone, Debug)]
pub struct MonitorLayout {
    pub rect: Rect,
    /// Dim, Mono, Swap and Mute.
    pub buttons: [Rect; 4],
    pub fader: Rect,
    pub level: Rect,
    pub name: Rect,
    /// The monitor fx in sight, a row each, and the row that adds one; where they all are,
    /// the place in the chain of the first shown and how many are not shown.
    pub fx: Vec<(moody_model::FxId, Rect)>,
    pub fx_add: Rect,
    pub fx_area: Rect,
    pub fx_first: usize,
    pub fx_hidden: usize,
}

impl MonitorLayout {
    /// In `rect`, its fader beside the master's `fader`, lower when its `fx` need the room
    /// but never shorter than `min_fader`: what does not fit of the fx scrolls, by
    /// `scroll` points, a row at a time.
    pub(crate) fn new(
        rect: Rect,
        fader: Rect,
        (level_h, name_h, min_fader): (f32, f32, f32),
        fx: &[moody_model::FxId],
        scroll: f32,
    ) -> Self {
        let (left, right) = (rect.left() + 4.0, rect.right() - 4.0);
        let total = fx.len();
        let top = rect.top() + 6.0;
        let room = |buttons_h: f32| ((fader.bottom() - min_fader - 6.0 - (top + buttons_h + 2.0)) / BUTTON_H).floor();
        // A button a row; two a row when that leaves no room for a single fx.
        let paired = total > 0 && room(4.0 * (BUTTON_H + 4.0)) < 2.0;
        let buttons = [0, 1, 2, 3].map(|n| match paired {
            false => Rect::from_min_size(pos2(left, top + n as f32 * (BUTTON_H + 4.0)), vec2(right - left, BUTTON_H)),
            true => {
                let w = (right - left - 3.0) / 2.0;
                let at = pos2(left + (n % 2) as f32 * (w + 3.0), top + (n / 2) as f32 * (BUTTON_H + 4.0));
                Rect::from_min_size(at, vec2(w, BUTTON_H))
            }
        });
        let mut y = buttons[3].bottom() + 4.0 + 2.0;
        let rows = (((fader.bottom() - min_fader - 6.0 - y) / BUTTON_H).floor().max(1.0) as usize).min(total + 1);
        let shown = total.min(rows - 1);
        let first = ((scroll / BUTTON_H).round().max(0.0) as usize).min(total - shown);
        let row = |n: usize| {
            Rect::from_min_max(pos2(left - 2.0, y + n as f32 * BUTTON_H), pos2(right + 2.0, y + (n + 1) as f32 * BUTTON_H))
        };
        let fx_area = Rect::from_min_max(row(0).min, row(rows - 1).max);
        let fx_add = row(shown);
        let fx = fx[first..first + shown].iter().enumerate().map(|(n, id)| (*id, row(n))).collect();
        y = fx_area.bottom();
        let name = Rect::from_min_max(pos2(rect.left(), rect.bottom() - name_h), rect.max);
        let level = Rect::from_min_max(pos2(left, name.top() - 2.0 - level_h), pos2(right, name.top() - 2.0));
        let fader = Rect::from_min_max(pos2(left, fader.top().max(y + 6.0)), pos2(right, fader.bottom()));
        Self { rect, buttons, fader, level, name, fx, fx_add, fx_area, fx_first: first, fx_hidden: total - shown }
    }

    /// The cap's travel: its centre at the foot and at the top.
    pub fn travel(&self) -> (f32, f32) {
        (self.fader.bottom() - 8.0, self.fader.top() + 8.0)
    }

    /// How far the fx list scrolls, in points: to its last row, by the rows `new` lays out.
    pub(crate) fn fx_scroll_most(&self) -> f32 {
        self.fx_hidden as f32 * BUTTON_H
    }
}

/// How a rate is written on a button.
pub(crate) fn rate_text(rate: u32) -> String {
    let k = rate as f64 / 1000.0;
    if k.fract() == 0.0 { format!("{k:.0}") } else { format!("{k:.1}") }
}

/// A rate as typed: 48000, 48k, "48 kHz", 44.1.
fn parse_rate(text: &str) -> Option<u32> {
    let t = text.trim().to_lowercase();
    let t = t.trim_end_matches("hz").trim_end_matches('k').trim();
    let n: f64 = t.replace(',', ".").parse().ok()?;
    let hz = if n < 1000.0 { n * 1000.0 } else { n };
    (hz.is_finite() && hz > 0.0).then_some(hz.round() as u32)
}

/// What the window says of outputs a device does not have, for the track or master named.
fn not_there(name: &str, output: Output, device: &str, channels: u16, track: bool) -> String {
    let goes = if track { "it plays through the master" } else { "it plays on 1–2" };
    format!("{name}: outputs {} are not on {device} ({channels} outputs); {goes}", output.label())
}

impl App {
    /// On the simulated devices, makes them stand for these (the first the system's
    /// default): to try choosing a device without hardware. Before the first frame.
    pub fn simulate_devices(&mut self, devices: Vec<moody_engine::SimSpec>) {
        self.engine.sim_set_devices(devices);
    }

    /// On the simulated devices: takes the device `name` away, as a cable pulled.
    pub fn simulate_removing(&mut self, name: &str) {
        self.engine.sim_remove(name);
    }

    /// On the simulated devices: plugs one in, or brings one back.
    pub fn simulate_adding(&mut self, device: moody_engine::SimSpec) {
        self.engine.sim_add(device);
    }

    /// On the simulated devices: a dropout, as a device reports one.
    pub fn simulate_xrun(&mut self) {
        self.engine.sim_xrun();
    }

    /// Runs the simulated device (`Drive::Stepped`) on for `secs` and returns what every
    /// one of its outputs played, interleaved.
    pub fn hear_all_outputs(&mut self, secs: f64) -> Vec<f32> {
        self.engine.advance_heard_all(secs)
    }

    /// The devices chosen, as the engine has them.
    pub fn devices_chosen(&self) -> Devices {
        self.engine.choice().clone()
    }

    /// How far ahead playback renders, ms (0 off), and what a stop does, as the engine has them.
    pub fn playback_ahead(&self) -> (u32, StopMode) {
        (self.engine.anticipate(), self.engine.stop_mode())
    }

    /// The output device that plays, and how many outputs it has.
    pub fn output_device_in_use(&self) -> Option<(String, u16)> {
        Some((self.engine.device()?.to_string(), self.engine.channels()?))
    }

    /// The monitor section as this machine has it.
    pub(crate) fn monitor_section(&self) -> MonitorSection {
        self.machine.monitor
    }

    /// Whether the monitor section dims, makes mono, swaps or mutes, and its level.
    pub fn monitor_state(&self) -> (f64, [bool; 4]) {
        let m = self.machine.monitor;
        (m.level_db, [m.dim, m.mono, m.swap, m.mute])
    }

    /// Changes the monitor section: heard at once, kept for this machine when `keep`
    /// (not while its fader is being dragged).
    pub(crate) fn set_monitor(&mut self, change: impl FnOnce(&mut MonitorSection), keep: bool) {
        let mut monitor = self.machine.monitor;
        change(&mut monitor);
        self.engine.set_listen(monitor.listen());
        self.machine.monitor = monitor;
        if keep && let Err(e) = self.machine.set_monitor(monitor) {
            self.message = format!("the monitor section is not kept: {e}");
        }
    }

    /// Chooses devices, a rate or a buffer size: reopened at once (on the device thread
    /// for a real device), and kept for this machine. A new output device comes with the
    /// rate and buffer it was last used at.
    pub(crate) fn choose_devices(&mut self, change: impl FnOnce(&mut Devices)) {
        let mut choice = self.engine.choice().clone();
        let before = choice.output.clone();
        change(&mut choice);
        if choice.output != before {
            (choice.rate, choice.buffer) = choice.output.as_deref().map_or((None, None), |d| self.machine.device_settings(d));
        }
        match self.engine.choose(choice.clone()) {
            Ok(event) => {
                if let Some(event) = event {
                    self.note(&event);
                }
                let device = choice.output.clone().or_else(|| self.engine.device().map(str::to_string));
                if let Err(e) = self.machine.set_devices(self.engine.choice().clone(), device.as_deref()) {
                    self.message = format!("the devices chosen are not kept: {e}");
                }
            }
            Err(e) => self.message = format!("the audio devices stay as they are: {e}"),
        }
    }

    /// Renders ahead by `ms` (`None`: the engine's own, `MOODY_ANTICIPATE_MS` or Moody's) and stops as `stop_mode` says from the
    /// next start; remembered for this machine.
    pub(crate) fn set_playback(&mut self, ms: Option<u32>, stop_mode: StopMode) {
        self.engine.set_anticipate(ms.unwrap_or(self.engine.own_anticipate()));
        self.engine.set_stop_mode(stop_mode);
        if let Err(e) = self.machine.set_playback(ms, stop_mode) {
            self.message = format!("how playback renders ahead is not kept: {e}");
        }
    }

    /// The output device that runs, or would: listed, with why it is not the one chosen.
    fn output_device(&self) -> Option<DeviceInfo> {
        let list = self.engine.devices()?;
        let choice = self.engine.choice();
        match self.engine.device() {
            Some(name) => list.outputs.iter().find(|d| d.name == name).cloned(),
            None => pick(&list.outputs, choice.output.as_deref(), None).map(|(d, _)| d.clone()),
        }
    }

    /// The outputs of the master and of top-level tracks that the device does not have:
    /// they play through the master, or on 1–2, and the window says so.
    pub fn outputs_not_there(&self) -> Vec<String> {
        let (Some(channels), Some(device)) = (self.engine.channels(), self.engine.device()) else { return Vec::new() };
        let project = self.session.project();
        let mut out = Vec::new();
        if let Some(o) = project.props.master.output.filter(|o| !has_output(*o, Some(channels))) {
            out.push(not_there("Master", o, device, channels, false));
        }
        for track in &project.tracks {
            if let Some(o) = track.props.output.filter(|o| !has_output(*o, Some(channels))) {
                out.push(not_there(&track.props.name, o, device, channels, true));
            }
        }
        out
    }

    /// What the status line says about the devices, besides a lost one: a device not the
    /// one chosen, and outputs it does not have.
    pub(crate) fn audio_notices(&self) -> Vec<String> {
        let mut out: Vec<String> = self.engine.fallback().map(str::to_string).into_iter().collect();
        let missing = self.outputs_not_there();
        match missing.len() {
            0 => {}
            1 => out.extend(missing),
            n => {
                out.push(format!("{n} outputs are not on {}; they play through the master", self.engine.device().unwrap_or("?")))
            }
        }
        out.extend(self.silent_midi_notices());
        out
    }

    /// How a strip names where it goes: the master, its folder, or device outputs, and
    /// whether the device lacks them.
    pub(crate) fn output_label(&self, track: Option<&Track>) -> (String, bool) {
        let channels = self.engine.channels();
        let missing = |o: Output| channels.is_some() && !has_output(o, channels);
        match track {
            None => {
                let o = self.session.project().props.master.output.unwrap_or(Output::MAIN);
                (format!("→ {}", o.label()), missing(o))
            }
            Some(track) => {
                let folder = self.session.project().slot_of(track.id).and_then(|slot| match slot.parent {
                    moody_model::Parent::Track(folder) => self.session.project().track(folder),
                    _ => None,
                });
                match (folder, track.props.output) {
                    (Some(folder), _) => (format!("→ {}", folder.props.name), false),
                    (None, Some(o)) => (format!("→ {}", o.label()), missing(o)),
                    // Its MIDI leaves for a port (I-5): that is where it goes.
                    (None, None) if track.props.midi_out.is_some() => {
                        let gone =
                            self.midi_open && track.props.midi_out.as_ref().is_some_and(|o| !self.midi_port_there(&o.port));
                        (crate::controllers::output_label(track.props.midi_out.as_ref()), gone)
                    }
                    (None, None) => ("→ Master".into(), false),
                }
            }
        }
    }

    /// What the palette and the settings window offer for an argument of the audio
    /// commands, of `track.set_output` and of `project.set_rate`.
    pub(crate) fn audio_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        let list = self.engine.devices();
        let in_use = |name: &str, current: Option<&str>| if current == Some(name) { " · in use" } else { "" };
        match (id, param) {
            ("audio.choose_output" | "audio.choose_input", "device") => {
                let outputs = id == "audio.choose_output";
                let devices = list.map(|l| if outputs { l.outputs } else { l.inputs }).unwrap_or_default();
                let current = if outputs { self.engine.device() } else { self.engine.input().map(|i| i.0) };
                let default = devices.iter().find(|d| d.default).map_or(String::new(), |d| d.name.clone());
                let mut choices = vec![Choice { title: "System default".into(), note: default, value: "default".into() }];
                let what = if outputs { "outputs" } else { "inputs" };
                choices.extend(devices.iter().map(|d| Choice {
                    title: d.name.clone(),
                    note: format!("{} {what}{}", d.channels, in_use(&d.name, current)),
                    value: d.name.clone(),
                }));
                Some(choices)
            }
            ("audio.set_rate", "rate") => {
                let rates = self.output_device().map(|d| d.rates).unwrap_or_default();
                let mut choices = vec![Choice::new("The device's own", "own")];
                choices.extend(rates.iter().map(|r| Choice::new(format!("{} kHz", rate_text(*r)), r.to_string())));
                Some(choices)
            }
            ("audio.set_buffer", "frames") => {
                let rate = self.engine.rate().unwrap_or(48_000) as f64;
                let mut choices = vec![Choice::new("The device's own", "own")];
                choices.extend(self.buffers().into_iter().map(|b| Choice {
                    title: format!("{b} frames"),
                    note: format!("{:.1} ms", b as f64 / rate * 1000.0),
                    value: b.to_string(),
                }));
                Some(choices)
            }
            ("audio.render_ahead", "ms") => {
                let mut choices = vec![Choice::new("Off", "off").noted("every track live")];
                choices.extend([50u32, 100, 200].map(|ms| {
                    let choice = Choice::new(ahead_text(ms), ms.to_string());
                    if ms == RENDER_AHEAD_MS { choice.noted("Moody's own") } else { choice }
                }));
                Some(choices)
            }
            ("audio.when_stopped", "mode") => Some(vec![
                Choice::new(stop_text(StopMode::Instant), "at_once").noted("the tails rendered ahead cut"),
                Choice::new(stop_text(StopMode::RingOut), "ring_out").noted("heard up to the render-ahead time late"),
            ]),
            ("project.set_rate", "rate") => {
                let own = rate_text(moody_engine::render::project_rate(self.session.project()));
                let mut choices = vec![Choice::new("As the audio files", "files").noted(&format!("{own} kHz"))];
                let rates = [44_100u32, 48_000, 88_200, 96_000, 176_400, 192_000];
                choices.extend(rates.iter().map(|r| Choice::new(format!("{} kHz", rate_text(*r)), r.to_string())));
                Some(choices)
            }
            ("project.keep_history", "steps") => {
                let default = crate::settingswindow::steps_text(moody_core::KEPT_STEPS);
                let mut choices = vec![Choice::new(format!("The last {default}"), "default").noted("as it comes")];
                choices.extend(
                    [200usize, 500, 1_000, 5_000, 10_000]
                        .map(|n| Choice::new(format!("The last {}", crate::settingswindow::steps_text(n)), n.to_string())),
                );
                choices.push(Choice::new("Not kept", "off").noted("undo ends when the project closes"));
                Some(choices)
            }
            ("track.set_output", "to") => {
                let channels = self.engine.channels().unwrap_or(8).max(2);
                let mut choices =
                    vec![Choice { title: "Master".into(), note: "the master itself: 1–2".into(), value: "master".into() }];
                let pairs = (1..channels).step_by(2).map(|first| Output::pair(first).label());
                choices.extend(pairs.map(|label| Choice::new(format!("Outputs {label}"), label)));
                choices.extend((1..=channels).map(|n| Choice {
                    title: format!("Output {n}"),
                    note: "one".into(),
                    value: n.to_string(),
                }));
                Some(choices)
            }
            _ => None,
        }
    }

    /// The buffer sizes the device allows, of those offered.
    fn buffers(&self) -> Vec<u32> {
        let range = self.output_device().and_then(|d| d.buffers);
        BUFFERS.iter().copied().filter(|b| range.is_none_or(|(lo, hi)| (lo..=hi).contains(b))).collect()
    }

    /// The window's commands for devices and the monitor section.
    pub(crate) fn audio_command(&mut self, id: &str, args: &Value) {
        let text = |name: &str| args[name].as_str().unwrap_or("").trim().to_string();
        let device = |name: String| (!name.is_empty() && name != "default").then_some(name);
        match id {
            // The devices are a place of the settings window.
            "audio.panel" => self.open_settings_at(crate::settingswindow::Place::Audio),
            "audio.choose_output" => {
                let name = device(text("device"));
                self.choose_devices(|c| c.output = name);
            }
            "audio.choose_input" => {
                let name = device(text("device"));
                self.choose_devices(|c| c.input = name);
            }
            "audio.set_rate" => match text("rate").as_str() {
                "" | "own" => self.choose_devices(|c| c.rate = None),
                typed => match parse_rate(typed) {
                    Some(rate) => self.choose_devices(|c| c.rate = Some(rate)),
                    None => self.message = format!("not a sample rate: \"{typed}\""),
                },
            },
            "audio.set_buffer" => match text("frames").as_str() {
                "" | "own" => self.choose_devices(|c| c.buffer = None),
                typed => match typed.parse::<u32>().ok().filter(|b| (16..=8192).contains(b)) {
                    Some(frames) => self.choose_devices(|c| c.buffer = Some(frames)),
                    None => self.message = format!("a buffer is 16 to 8192 frames, not \"{typed}\""),
                },
            },
            "audio.render_ahead" => match text("ms").as_str() {
                "" | "default" => self.set_playback(None, self.machine.stop_mode),
                "off" | "0" => self.set_playback(Some(0), self.machine.stop_mode),
                typed => match typed.trim_end_matches("ms").trim().parse::<u32>().ok().filter(|ms| (1..=1_000).contains(ms)) {
                    Some(ms) => self.set_playback(Some(ms), self.machine.stop_mode),
                    None => self.message = format!("rendering ahead is off or 1 to 1000 ms, not \"{typed}\""),
                },
            },
            "audio.when_stopped" => match text("mode").as_str() {
                "at_once" | "" => self.set_playback(self.machine.render_ahead, StopMode::Instant),
                "ring_out" => self.set_playback(self.machine.render_ahead, StopMode::RingOut),
                typed => self.message = format!("a stop is at_once or ring_out, not \"{typed}\""),
            },
            "monitor.toggle_dim" => self.set_monitor(|m| m.dim = !m.dim, true),
            "monitor.toggle_mono" => self.set_monitor(|m| m.mono = !m.mono, true),
            "monitor.toggle_swap" => self.set_monitor(|m| m.swap = !m.swap, true),
            "monitor.toggle_mute" => self.set_monitor(|m| m.mute = !m.mute, true),
            "monitor.set_level" => match args["db"].as_f64() {
                Some(db) => {
                    self.set_monitor(|m| m.level_db = db.clamp(FLOOR_DB, crate::mixer::TOP_DB), true);
                }
                None => self.message = "the monitor level is a number of dB".into(),
            },
            _ => {}
        }
    }

    /// The monitor strip: Dim, Mono, Swap and Mute, the monitor level on the faders' law,
    /// and its name. Lit buttons say that what is heard is not the mix as rendered.
    pub(crate) fn draw_monitor(&self, painter: &Painter, m: &MonitorLayout, held: bool) {
        let t = &self.theme;
        let small = FontId::proportional(10.0);
        let section = self.machine.monitor;
        painter.rect_filled(m.rect, 4.0, t.strip);
        let states = [
            ("Dim", section.dim, t.solo),
            ("Mono", section.mono, t.accent),
            ("Swap", section.swap, t.accent),
            ("Mute", section.mute, t.muted),
        ];
        for (r, (text, on, lit)) in m.buttons.iter().zip(states) {
            crate::kit::button::text_in(painter, t, *r, text, crate::kit::State::Rest, on.then_some(lit));
        }
        // The monitor fx: a switch that bypasses and the name, as on a strip; "+ fx" adds.
        for (id, row) in &m.fx {
            let Some(slot) = self.monitor_slot(*id) else { continue };
            let open = self.mixer.open_fx == Some(*id);
            if open {
                painter.rect_filled(*row, 3.0, t.line);
            }
            let dot = pos2(row.left() + 6.0, row.center().y);
            crate::kit::button::bypass(painter, t, dot, crate::kit::button::Bypass::Strip, !slot.bypass);
            let ink = if slot.bypass {
                t.faint
            } else if open {
                t.accent
            } else {
                t.text
            };
            let name = crate::scroll::fitted(painter, crate::mixer::slot_title(slot), small.clone(), ink, row.width() - 15.0);
            painter.galley(pos2(row.left() + 13.0, row.center().y - name.size().y * 0.5), name, ink);
        }
        // More than fit: "+" and how many are out of sight, and where the list is scrolled.
        if m.fx_hidden > 0 {
            let r = m.fx_add;
            painter.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "+", small.clone(), t.faint);
            let more = format!("{} more", m.fx_hidden);
            painter.text(pos2(r.right() - 2.0, r.center().y), Align2::RIGHT_CENTER, more, small.clone(), t.faint);
            let track = Rect::from_min_max(pos2(m.rect.right() - 3.0, m.fx_area.top()), pos2(m.rect.right() - 1.5, r.top()));
            let all = m.fx.len() + m.fx_hidden;
            crate::scroll::draw_bar(painter, t, track, m.fx.len() as f32, all as f32, m.fx_first as f32);
        } else {
            painter.text(m.fx_add.center(), Align2::CENTER_CENTER, "+ fx", small.clone(), t.faint);
        }
        let (foot, top) = m.travel();
        let fader = crate::kit::fader::Fader { x: m.fader.center().x + 8.0, foot, top };
        fader.draw_scale(painter, t, crate::kit::fader::MONITOR_MARKS);
        let state = if held { crate::kit::State::Press } else { crate::kit::State::Rest };
        fader.draw(painter, t, section.level_db, state);
        let level = format!("{} dB", db_text(section.level_db));
        painter.text(m.level.center(), Align2::CENTER_CENTER, level, FontId::monospace(11.0), t.text);
        let band = Rect::from_min_max(pos2(m.name.left(), m.name.bottom() - 3.0), m.name.max);
        // Not the mix: its band is quiet unless the section changes what is heard.
        let fx = self.monitor_fx().iter().any(|s| !s.bypass);
        let changed = section.dim || section.mono || section.swap || section.mute || section.level_db != 0.0 || fx;
        let ink: Color32 = if changed { t.solo } else { t.faint };
        painter.rect_filled(band, egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, ink);
        let words = Rect::from_min_max(m.name.min, pos2(m.name.right(), band.top()));
        painter.text(
            words.center(),
            Align2::CENTER_CENTER,
            "Monitor",
            FontId::proportional(11.0),
            if changed { t.solo } else { t.dim },
        );
    }
}

/// A horizon of rendering ahead as the settings say it.
pub(crate) fn ahead_text(ms: u32) -> String {
    if ms == 0 { "Off".into() } else { format!("{ms} ms") }
}

/// What a stop does, as the settings say it.
pub(crate) fn stop_text(mode: StopMode) -> &'static str {
    match mode {
        StopMode::Instant => "Stop at once",
        StopMode::RingOut => "Let effects ring out",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_read_as_typed_and_written_short() {
        assert_eq!(parse_rate("48000"), Some(48_000));
        assert_eq!(parse_rate("44.1"), Some(44_100));
        assert_eq!(parse_rate("96k"), Some(96_000));
        assert_eq!(parse_rate("88,2 kHz"), Some(88_200));
        assert_eq!(parse_rate("fast"), None);
        assert_eq!((rate_text(44_100), rate_text(48_000)), ("44.1".to_string(), "48".to_string()));
    }
}
