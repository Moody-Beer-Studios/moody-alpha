//! The click (M-4, M-5): a pattern of clicks laid on the bars and beats of the tempo map.
//! A click item is a window onto that pattern, so moving the item changes where the
//! clicks are heard, never where they fall. Single bars can play otherwise (`BarClick`):
//! they are kept by the song's bar, as the clicks themselves are, so trimming, splitting
//! and moving a region never shifts them against the music.

use crate::TempoMap;
use serde::{Deserialize, Serialize};

/// What a click region plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClickPattern {
    /// Clicks per beat of the signature's beat unit: 1 is on the beat, 2 eighths in x/4.
    pub subdivision: u32,
    /// Level from 0 to 1 of each click in a bar, cycling when the bar has more clicks.
    /// Empty is the default: 1 on the bar, 0.6 on the other beats, 0.3 between them.
    pub accents: Vec<f64>,
    /// The pitch of each click in a bar, cycling as the accents do: semitones from the
    /// sound's own. None is as the level has it, an accent a fifth up. Not written when
    /// none has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitches: Vec<Option<i8>>,
    pub sound: ClickSound,
    /// Bars that play otherwise, sorted by bar, each bar once (M-5). Not written when
    /// there are none, so documents from before read unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bars: Vec<BarClick>,
}

/// One bar of a click region with a pattern of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BarClick {
    /// The song's bar, counted from 0.
    pub bar: u32,
    /// Clicks per beat in this bar.
    pub subdivision: u32,
    /// The level of each click of the bar, 0 (silent) to 1 (an accent). A bar that a
    /// signature change made longer plays the default levels past the end of these; one
    /// made shorter plays as many as it has room for.
    pub levels: Vec<f64>,
    /// The pitch of each click of the bar, as the region's; those past the end have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitches: Vec<Option<i8>>,
}

/// The levels the click editor steps through: an accent, a beat, a click between beats,
/// and silence.
pub const CLICK_LEVELS: [f64; 4] = [1.0, 0.6, 0.3, 0.0];

/// The most semitones a click is pitched up or down.
pub const MAX_CLICK_PITCH: i8 = 12;

/// Pitches of clicks split `from` to a beat as they are when split `to`: the beats keep
/// theirs, and the clicks between them have none.
pub fn resplit(pitches: &[Option<i8>], from: u32, to: u32) -> Vec<Option<i8>> {
    let (from, to) = (from.max(1) as usize, to.max(1) as usize);
    if from == to {
        return pitches.to_vec();
    }
    let mut out = vec![None; pitches.len().div_ceil(from) * to];
    pitches.iter().step_by(from).zip(out.iter_mut().step_by(to)).for_each(|(p, o)| *o = *p);
    tidy(out)
}

/// Nothing at all where no click has a pitch, so that such a pattern is as one never pitched.
fn tidy(pitches: Vec<Option<i8>>) -> Vec<Option<i8>> {
    if pitches.iter().all(Option::is_none) { Vec::new() } else { pitches }
}

/// The built-in sounds, synthesised by the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickSound {
    /// A short sine.
    #[default]
    Beep,
    /// A wooden knock.
    Block,
    /// A noisy rim shot.
    Rim,
}

impl ClickSound {
    pub const ALL: [ClickSound; 3] = [ClickSound::Beep, ClickSound::Block, ClickSound::Rim];

    pub fn name(self) -> &'static str {
        match self {
            ClickSound::Beep => "beep",
            ClickSound::Block => "block",
            ClickSound::Rim => "rim",
        }
    }

    pub fn from_name(name: &str) -> Option<ClickSound> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// The most clicks a beat may be divided into.
pub const MAX_SUBDIVISION: u32 = 16;

/// One click: when, how loud, whether it is an accent, which sounds higher unless it has a
/// pitch, and that pitch. Where it
/// falls in the bar is kept for drawing, which thins the clicks out when they are dense.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub secs: f64,
    pub level: f64,
    pub accent: bool,
    /// Semitones from the sound's own pitch; None as the level has it.
    pub pitch: Option<i8>,
    /// The bar it is in, counted from 0.
    pub bar: u32,
    /// It falls on a beat, not between two.
    pub beat: bool,
    /// It is the first click of its bar.
    pub downbeat: bool,
}

impl Default for ClickPattern {
    fn default() -> Self {
        Self { subdivision: 1, accents: Vec::new(), pitches: Vec::new(), sound: ClickSound::Beep, bars: Vec::new() }
    }
}

impl ClickPattern {
    /// The level of the `n`th click of a bar whose beats are split into `subdivision`.
    pub fn level(&self, n: usize) -> f64 {
        self.default_level(n, self.subdivision)
    }

    /// The level the region gives the `n`th click of a bar split into `sub` per beat: its
    /// accents when it has them and the bar is split as the region is, otherwise 1 on the
    /// bar, 0.6 on the other beats and 0.3 between them.
    pub fn default_level(&self, n: usize, sub: u32) -> f64 {
        if !self.accents.is_empty() && sub == self.subdivision {
            return self.accents[n % self.accents.len()];
        }
        match (n, n % sub.max(1) as usize) {
            (0, _) => 1.0,
            (_, 0) => 0.6,
            _ => 0.3,
        }
    }

    /// The bar's own pattern, if it has one.
    pub fn bar(&self, bar: u32) -> Option<&BarClick> {
        self.bars.binary_search_by_key(&bar, |b| b.bar).ok().map(|n| &self.bars[n])
    }

    /// How `bar` plays when it has `beats` beats: its clicks per beat and the level of each
    /// of its clicks.
    pub fn bar_levels(&self, bar: u32, beats: u32) -> (u32, Vec<f64>) {
        let own = self.bar(bar);
        let sub = own.map_or(self.subdivision, |b| b.subdivision).clamp(1, MAX_SUBDIVISION);
        let level = |n: usize| own.and_then(|b| b.levels.get(n).copied()).unwrap_or_else(|| self.default_level(n, sub));
        (sub, (0..(beats * sub) as usize).map(level).collect())
    }

    /// The pitch of each click of `bar` when it has `beats` beats, as many as `bar_levels`
    /// gives: the bar's own when it has a pattern of its own, else the region's.
    pub fn bar_pitches(&self, bar: u32, beats: u32) -> Vec<Option<i8>> {
        let own = self.bar(bar);
        let sub = own.map_or(self.subdivision, |b| b.subdivision).clamp(1, MAX_SUBDIVISION);
        let pitch = |n: usize| match own {
            Some(own) => own.pitches.get(n).copied().flatten(),
            None if self.pitches.is_empty() => None,
            None => self.pitches[n % self.pitches.len()],
        };
        (0..(beats * sub) as usize).map(pitch).collect()
    }

    /// Gives `bar` a pattern of its own, or with None gives it back to the region's.
    pub fn set_bar(&mut self, bar: u32, own: Option<BarClick>) {
        let own = own.map(|b| BarClick { pitches: tidy(b.pitches), ..b });
        match (self.bars.binary_search_by_key(&bar, |b| b.bar), own) {
            (Ok(n), Some(own)) => self.bars[n] = BarClick { bar, ..own },
            (Err(n), Some(own)) => self.bars.insert(n, BarClick { bar, ..own }),
            (Ok(n), None) => {
                self.bars.remove(n);
            }
            (Err(_), None) => {}
        }
    }

    /// Makes `bar`, of `beats` beats, what the region plays wherever a bar has no pattern of
    /// its own; it then has none itself.
    pub fn spread_bar(&mut self, bar: u32, beats: u32) {
        let pitches = tidy(self.bar_pitches(bar, beats));
        (self.subdivision, self.accents) = self.bar_levels(bar, beats);
        self.pitches = pitches;
        self.set_bar(bar, None);
    }

    /// Whether the two are the same but for bars of their own: what two regions side by
    /// side must share to be joined into one.
    pub fn same_but_bars(&self, other: &ClickPattern) -> bool {
        self.subdivision == other.subdivision
            && self.accents == other.accents
            && self.pitches == other.pitches
            && self.sound == other.sound
    }

    /// Why the pattern cannot be played, if it cannot.
    pub fn problem(&self) -> Option<String> {
        let subdivisions = std::iter::once(self.subdivision).chain(self.bars.iter().map(|b| b.subdivision));
        if let Some(sub) = subdivisions.into_iter().find(|s| !(1..=MAX_SUBDIVISION).contains(s)) {
            return Some(format!("a beat is split into 1 to {MAX_SUBDIVISION} clicks, not {sub}"));
        }
        let levels = self.bars.iter().flat_map(|b| &b.levels);
        if self.accents.iter().chain(levels).any(|a| !(0.0..=1.0).contains(a)) {
            return Some("click levels are between 0 and 1".into());
        }
        let pitches = self.pitches.iter().chain(self.bars.iter().flat_map(|b| &b.pitches));
        if pitches.flatten().any(|p| !(-MAX_CLICK_PITCH..=MAX_CLICK_PITCH).contains(p)) {
            return Some(format!("a click is pitched {MAX_CLICK_PITCH} semitones up or down at most"));
        }
        if self.bars.windows(2).any(|w| w[0].bar >= w[1].bar) {
            return Some("the bars of a click pattern are in order, each once".into());
        }
        None
    }

    /// The clicks from `from` up to `to` seconds, in order, each bar as its own pattern
    /// says. A click at full level is an accent; a silent one is listed, at level 0.
    pub fn clicks(&self, tempo: &TempoMap, from: f64, to: f64) -> Vec<Click> {
        let mut out = Vec::new();
        if !(to.is_finite() && to > from) {
            return out;
        }
        let (mut bar, _) = tempo.bar_at(tempo.beat_at(from.max(0.0)));
        loop {
            let signature = tempo.signature_at_bar(bar);
            let start = tempo.beat_of_bar(bar);
            let (sub, levels) = self.bar_levels(bar, signature.beats_per_bar);
            let pitches = self.bar_pitches(bar, signature.beats_per_bar);
            let step = 4.0 / (signature.beat_unit * sub) as f64;
            for (n, (&level, &pitch)) in levels.iter().zip(&pitches).enumerate() {
                let secs = tempo.secs_at(start + n as f64 * step);
                if secs >= to {
                    return out;
                }
                if secs >= from {
                    let beat = n % sub as usize == 0;
                    out.push(Click { secs, level, accent: level >= 1.0, pitch, bar, beat, downbeat: n == 0 });
                }
            }
            bar += 1;
        }
    }
}
