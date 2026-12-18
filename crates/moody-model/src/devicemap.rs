//! Device maps (I-4): what an instrument or a pedal calls its controllers, their values
//! and its programs, so that a lane reads *CC 69 · Snapshot* and *Clean, Crunch, Lead*
//! rather than 0, 1, 2. A map is a small text file of the user's (`device-maps/*.toml`),
//! read by the window; here is what it holds, for the core and the window to look up. A
//! track names its map by id (`TrackProps::device_map`).

use crate::midi::program_of;
use crate::{AutoTarget, ControlKind};

/// How a controller moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControllerKind {
    /// Any value in its range, moved smoothly: an expression pedal, a filter.
    #[default]
    Continuous,
    /// One of its values, held until the next: a snapshot, a channel, a mode.
    Stepped,
    /// Off (its least) or on (its most): a footswitch.
    Toggle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Controller {
    /// A CC, the pitch bend or the pressure.
    pub control: ControlKind,
    pub name: String,
    pub kind: ControllerKind,
    /// The values it takes, in the message's own numbers.
    pub min: u16,
    pub max: u16,
    /// What its values are called, by value: "Clean" for 0.
    pub values: Vec<(u16, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramName {
    /// The bank selected before it (MSB × 128 + LSB), when the device wants one.
    pub bank: Option<u16>,
    /// 0–127, as sent.
    pub number: u8,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceMap {
    /// The file's name without `.toml`: what a track keeps.
    pub id: String,
    /// What it is called where people read it: "Example pedal".
    pub name: String,
    /// The channel the device listens on by default, 0–15: a track given the map plays
    /// there unless told otherwise.
    pub channel: Option<u8>,
    pub controllers: Vec<Controller>,
    pub programs: Vec<ProgramName>,
}

impl Controller {
    pub fn stepped(&self) -> bool {
        self.kind != ControllerKind::Continuous
    }

    /// What `value` is called, when the map says.
    pub fn label(&self, value: u16) -> Option<&str> {
        if let Some((_, name)) = self.values.iter().find(|(v, _)| *v == value) {
            return Some(name);
        }
        match self.kind {
            ControllerKind::Toggle if value == self.min => Some("Off"),
            ControllerKind::Toggle if value == self.max => Some("On"),
            _ => None,
        }
    }

    /// The lane's range: its labelled values when it is stepped and they say, else its
    /// least and most.
    pub fn range(&self) -> (u16, u16) {
        match (self.stepped(), self.values.iter().map(|(v, _)| *v).min(), self.values.iter().map(|(v, _)| *v).max()) {
            (true, Some(lo), Some(hi)) if self.kind == ControllerKind::Stepped => (lo, hi),
            _ => (self.min, self.max),
        }
    }
}

impl DeviceMap {
    /// The controller the map names for a lane's target.
    pub fn controller(&self, target: &AutoTarget) -> Option<&Controller> {
        let kind = target.control()?;
        self.controllers.iter().find(|c| c.control == kind)
    }

    /// The program a program lane's value selects, when the map names it.
    pub fn program(&self, value: f64) -> Option<&ProgramName> {
        let (bank, number) = program_of(value);
        let same = |p: &&ProgramName| p.number == number && p.bank == bank;
        // A map that names programs without banks names them in any bank selected.
        self.programs.iter().find(same).or_else(|| self.programs.iter().find(|p| p.number == number && p.bank.is_none()))
    }

    /// A value of a lane of `target` as people read it: the controller's label ("Lead"),
    /// or a program's number and name ("12 · Big Lead"). None when the map does not say.
    pub fn label(&self, target: &AutoTarget, value: f64) -> Option<String> {
        if *target == AutoTarget::Program {
            let p = self.program(value)?;
            return Some(format!("{} · {}", p.number, p.name));
        }
        self.controller(target)?.label(value.round().max(0.0) as u16).map(str::to_string)
    }
}

/// A program lane's value as a number to read, when no map names it: "12", or with its
/// bank "12 (bank 1)".
pub fn program_text(value: f64) -> String {
    match program_of(value) {
        (None, n) => n.to_string(),
        (Some(b), n) => format!("{n} (bank {b})"),
    }
}
