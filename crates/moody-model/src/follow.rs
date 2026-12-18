//! A drum part that follows a track (16b, `#follow`): what a MIDI item's notes are made
//! from. The notes themselves are kept in the item as any MIDI item's; this is the recipe
//! the core makes them from again whenever it or the source changes.

use crate::{SectionId, TrackId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A place on the pad: `x` from few hits (0) to many (1), `y` from light (0) to hard (1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PadPoint {
    pub x: f64,
    pub y: f64,
}

impl PadPoint {
    pub const MIDDLE: PadPoint = PadPoint { x: 0.5, y: 0.5 };

    /// The point with both values kept to the pad.
    pub fn clamped(x: f64, y: f64) -> Self {
        let keep = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        Self { x: keep(x), y: keep(y) }
    }
}

/// The kit pieces a part plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pieces {
    pub kick: bool,
    pub snare: bool,
    pub hats: bool,
    pub toms: bool,
    pub cymbals: bool,
}

impl Default for Pieces {
    fn default() -> Self {
        Self { kick: true, snare: true, hats: true, toms: true, cymbals: true }
    }
}

/// Where a part plays fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fills {
    /// In the last bar of each section (of the part, with no sections).
    #[default]
    Ends,
    /// In every fourth bar of a section, and its last.
    EveryFour,
    None,
}

/// What a following part's notes are made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    /// The track whose hits it follows; none plays a groove of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TrackId>,
    /// A point per section, by its id; a section that has none (or no section) takes `point`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub points: BTreeMap<SectionId, PadPoint>,
    pub point: PadPoint,
    /// How closely the kick and the accents keep to the source's hits, 0 to 1.
    pub tight: f64,
    #[serde(default)]
    pub pieces: Pieces,
    #[serde(default)]
    pub fills: Fills,
    /// Whether the off-steps are played late, swung.
    #[serde(default)]
    pub swing: bool,
    /// Which of the takes the rule can make with these settings: the choices the source
    /// leaves open (a ghost note, an open hat) come from it.
    #[serde(default)]
    pub take: u32,
    /// Where the drum track's map puts each piece: General MIDI's key to the map's. A piece
    /// left out plays on its General MIDI key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kit: BTreeMap<u8, u8>,
}

impl Follow {
    /// How closely a new part follows.
    pub const TIGHT: f64 = 0.7;

    pub fn new(source: Option<TrackId>) -> Self {
        Self {
            source,
            points: BTreeMap::new(),
            point: PadPoint::MIDDLE,
            tight: Self::TIGHT,
            pieces: Pieces::default(),
            fills: Fills::Ends,
            swing: false,
            take: 1,
            kit: BTreeMap::new(),
        }
    }

    /// The point of the section `id` (none: outside every section).
    pub fn point_of(&self, id: Option<SectionId>) -> PadPoint {
        id.and_then(|id| self.points.get(&id)).copied().unwrap_or(self.point)
    }
}
