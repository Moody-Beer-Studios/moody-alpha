//! The plug-ins' states the undo history refers to, each kept once. A state is cut into
//! pieces of `PIECE` characters, each kept once by its hash, so that two states that differ
//! in a few bytes (a knob turned: Helix Native's 93 KB differ in 5) share all but a piece.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Characters of base64 in a piece: 3 KB of the plug-in's bytes, so that a byte changed in
/// place changes one piece.
pub(crate) const PIECE: usize = 4096;

/// A piece's hash: 128 bits of FNV-1a, which only has to tell pieces apart, not resist anyone,
/// and so needs no dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct PieceId(pub(crate) u128);

impl PieceId {
    fn of(text: &str) -> PieceId {
        const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
        let hash = text.bytes().fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |h, b| (h ^ b as u128).wrapping_mul(PRIME));
        PieceId(hash)
    }

    pub(crate) fn text(self) -> String {
        format!("{:032x}", self.0)
    }

    pub(crate) fn parse(text: &str) -> Option<PieceId> {
        u128::from_str_radix(text, 16).ok().map(PieceId)
    }
}

/// A state as its pieces, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StateRef(pub(crate) Vec<PieceId>);

#[derive(Default)]
pub(crate) struct States {
    pieces: HashMap<PieceId, Arc<str>>,
}

impl States {
    /// Keeps `state` and gives what refers to it.
    pub(crate) fn put(&mut self, state: &str) -> StateRef {
        let mut ids = Vec::with_capacity(state.len().div_ceil(PIECE));
        let mut rest = state;
        while !rest.is_empty() {
            // base64 is ASCII, but a state is only ever text: cut on a character's edge.
            let mut at = rest.len().min(PIECE);
            while !rest.is_char_boundary(at) {
                at -= 1;
            }
            let (piece, after) = rest.split_at(at);
            let id = PieceId::of(piece);
            self.pieces.entry(id).or_insert_with(|| piece.into());
            ids.push(id);
            rest = after;
        }
        StateRef(ids)
    }

    /// The state `state` refers to, or none when a piece of it is not kept.
    pub(crate) fn get(&self, state: &StateRef) -> Option<String> {
        state.0.iter().map(|id| self.pieces.get(id).map(|p| &**p)).collect()
    }

    /// Forgets every piece no state in `live` refers to.
    pub(crate) fn keep_only<'a>(&mut self, live: impl IntoIterator<Item = &'a StateRef>) {
        let live: HashSet<PieceId> = live.into_iter().flat_map(|s| s.0.iter().copied()).collect();
        self.pieces.retain(|id, _| live.contains(id));
    }

    pub(crate) fn pieces(&self) -> impl Iterator<Item = (PieceId, &str)> {
        self.pieces.iter().map(|(id, p)| (*id, &**p))
    }

    /// Keeps a piece read back from a file; false when it is not the piece its id names.
    pub(crate) fn insert(&mut self, id: PieceId, piece: &str) -> bool {
        let fits = PieceId::of(piece) == id;
        if fits {
            self.pieces.insert(id, piece.into());
        }
        fits
    }

    /// How many characters the pieces hold.
    pub(crate) fn bytes(&self) -> usize {
        self.pieces.values().map(|p| p.len()).sum()
    }
}
