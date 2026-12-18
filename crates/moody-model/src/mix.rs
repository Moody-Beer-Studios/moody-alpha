//! What flows through the mix: a track's fx chain and sends, and the master. Signal flow
//! is the engine's business (ARCHITECTURE §7); this is only what the document stores and
//! the rule that routing never loops.

use crate::{Board, Error, FxId, Project, SendId, Track, TrackId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One processor in a chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FxSlot {
    pub id: FxId,
    pub kind: FxKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass: bool,
    /// A sound file the processor plays from, by its path: a convolution's response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A pedal board's graph: only a "board" has one, and one without is In straight to Out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Box<Board>>,
    /// A Drum machine's pads, in order: what each plays and the key that plays it. Only a
    /// "drums" has them, and one without plays the Moody kit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pads: Vec<Pad>,
}

/// A pad of a Drum machine. Its key and name are the track's drum map: the rows of the drum
/// grid are the pads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pad {
    pub key: u8,
    pub name: String,
    /// None for an empty pad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<PadSound>,
    /// Its choke group: one of the group played stops the others. 0 for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub choke: u8,
    /// The track it plays on, a track of its own that hears this one's MIDI, instead of in
    /// the kit; none in the kit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<crate::TrackId>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// What a pad plays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadSound {
    /// A sound Moody makes as it plays, by its name ("kick", "open_hat").
    Voice(String),
    /// A sound file, by its path.
    File(String),
    /// A stretch of a sound file, from frame `from` to `to` of it: a slice of an item.
    Slice { file: String, from: u64, to: u64 },
}

/// What a slot runs. Externally tagged, so that a plug-in is another kind and the files
/// that hold only built-ins read and write as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FxKind {
    /// One of Moody's own processors, by name, with its parameters by name. A parameter
    /// that is not stored has its default.
    Builtin {
        name: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, f64>,
    },
    /// A plug-in, by its format and the id its format gives it. The name is kept so that a
    /// plug-in that is not installed can still be shown. The state is the plug-in's own
    /// bytes in base64; Moody never reads it, so a missing plug-in keeps it as it was.
    Plugin {
        format: PluginFormat,
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
    },
}

/// How a plug-in is hosted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFormat {
    Clap,
    /// Its id is the class id as 32 hex digits.
    Vst3,
}

impl PluginFormat {
    /// What it is called in an fx's key, as in `clap:com.vendor.plugin`.
    pub fn prefix(self) -> &'static str {
        match self {
            PluginFormat::Clap => "clap",
            PluginFormat::Vst3 => "vst3",
        }
    }

    /// What it is called where people read it.
    pub fn title(self) -> &'static str {
        match self {
            PluginFormat::Clap => "CLAP",
            PluginFormat::Vst3 => "VST3",
        }
    }
}

impl FxKind {
    pub fn builtin(name: impl Into<String>) -> Self {
        FxKind::Builtin { name: name.into(), params: BTreeMap::new() }
    }

    /// A plug-in with no state yet: it starts as it starts.
    pub fn plugin(format: PluginFormat, id: impl Into<String>, name: impl Into<String>) -> Self {
        FxKind::Plugin { format, id: id.into(), name: name.into(), state: None }
    }

    /// The name shown for it.
    pub fn name(&self) -> &str {
        match self {
            FxKind::Builtin { name, .. } | FxKind::Plugin { name, .. } => name,
        }
    }

    /// Whether `other` is the same processor, whatever its settings: an instance made for
    /// one serves the other.
    pub fn same_processor(&self, other: &FxKind) -> bool {
        match (self, other) {
            (FxKind::Builtin { name: a, .. }, FxKind::Builtin { name: b, .. }) => a == b,
            (FxKind::Plugin { format: f, id: a, .. }, FxKind::Plugin { format: g, id: b, .. }) => f == g && a == b,
            _ => false,
        }
    }

    /// What `fx.add` calls it: a built-in's name, or `clap:<id>` or `vst3:<id>` for a plug-in.
    pub fn key(&self) -> String {
        match self {
            FxKind::Builtin { name, .. } => name.clone(),
            FxKind::Plugin { format, id, .. } => format!("{}:{id}", format.prefix()),
        }
    }

    /// A plug-in's stored state as bytes: `None` when it has none, an error when the text
    /// is not base64.
    pub fn plugin_state(&self) -> Option<Result<Vec<u8>, Error>> {
        match self {
            FxKind::Plugin { state: Some(state), .. } => Some(base64::decode(state)),
            _ => None,
        }
    }
}

impl FxSlot {
    pub fn new(kind: FxKind) -> Self {
        Self { id: FxId::new(), kind, bypass: false, file: None, board: None, pads: Vec::new() }
    }

    /// A board's graph, In straight to Out where it has none.
    pub fn board(&self) -> std::borrow::Cow<'_, Board> {
        match &self.board {
            Some(b) => std::borrow::Cow::Borrowed(b),
            None => std::borrow::Cow::Owned(Board::default()),
        }
    }

    /// The slot a pedal board's node runs as: its own id, made from the board's and the
    /// node's (`FxId::of_node`), so that a plug-in there is loaded, kept and has its
    /// settings stored as one in a chain is.
    pub fn node_slot(&self, node: &crate::board::Node) -> FxSlot {
        FxSlot { file: node.file.clone(), ..FxSlot { id: self.id.of_node(node.id), ..FxSlot::new(node.kind.clone()) } }
    }

    /// The plug-ins this slot runs, by the id each is loaded under, with its stored
    /// settings: itself, or the plug-in nodes of its board.
    pub fn plugins(&self) -> Vec<(FxId, &Option<String>)> {
        match (&self.kind, &self.board) {
            (FxKind::Plugin { state, .. }, _) => vec![(self.id, state)],
            (FxKind::Builtin { .. }, Some(board)) => board
                .nodes
                .iter()
                .filter_map(|n| match &n.kind {
                    FxKind::Plugin { state, .. } => Some((self.id.of_node(n.id), state)),
                    FxKind::Builtin { .. } => None,
                })
                .collect(),
            (FxKind::Builtin { .. }, None) => Vec::new(),
        }
    }

    /// Calls `f` with the stored settings of each plug-in this slot runs, by its id.
    pub fn plugins_mut(&mut self, mut f: impl FnMut(FxId, &mut Option<String>)) {
        let id = self.id;
        match (&mut self.kind, &mut self.board) {
            (FxKind::Plugin { state, .. }, _) => f(id, state),
            (FxKind::Builtin { .. }, Some(board)) => {
                for n in &mut board.nodes {
                    if let FxKind::Plugin { state, .. } = &mut n.kind {
                        f(id.of_node(n.id), state);
                    }
                }
            }
            (FxKind::Builtin { .. }, None) => {}
        }
    }
}

/// A copy of the track's signal to another track, on top of what goes to its parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub id: SendId,
    pub to: TrackId,
    pub gain_db: f64,
    /// Taken before the fader, pan and mute of the sending track; otherwise after them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mute: bool,
}

impl Send {
    pub fn new(to: TrackId, gain_db: f64) -> Self {
        Self { id: SendId::new(), to, gain_db, pre: false, mute: false }
    }
}

/// Where every top-level track ends up: the sum, its fx, its fader, the output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Master {
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx: Vec<FxSlot>,
    /// The device outputs the mix goes to; the first two when none is set (T-5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
    /// The master's automation lanes (X-7).
    #[serde(default, skip_serializing_if = "crate::Automation::is_empty")]
    pub automation: crate::Automation,
}

/// The channels a track's bus carries (E-8): everything it hears is brought to this many
/// before its fx, and its pan places the result between left and right. Externally
/// tagged, so that a format wider than stereo can be added as a variant with its channel
/// count without changing how these two are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelFormat {
    /// One channel: a stereo source is summed and halved, the fx run on one channel, and
    /// the pan places it.
    Mono,
    #[default]
    Stereo,
}

impl ChannelFormat {
    pub fn channels(self) -> usize {
        match self {
            ChannelFormat::Mono => 1,
            ChannelFormat::Stereo => 2,
        }
    }

    pub fn is_stereo(&self) -> bool {
        *self == ChannelFormat::Stereo
    }

    /// As the window and the actions name it.
    pub fn title(self) -> &'static str {
        match self {
            ChannelFormat::Mono => "Mono",
            ChannelFormat::Stereo => "Stereo",
        }
    }

    /// What `track.set_format` takes.
    pub fn key(self) -> &'static str {
        match self {
            ChannelFormat::Mono => "mono",
            ChannelFormat::Stereo => "stereo",
        }
    }
}

/// Device outputs (T-5): `count` channels, one or two, from `first`, counted from 1 as
/// `Input` counts inputs. A track with one goes there instead of to the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    pub first: u16,
    pub count: u16,
}

impl Output {
    /// Where the mix goes unless told otherwise.
    pub const MAIN: Output = Output { first: 1, count: 2 };

    pub fn pair(first: u16) -> Self {
        Self { first, count: 2 }
    }

    /// The last channel it uses, counted from 1.
    pub fn last(self) -> u16 {
        self.first + self.count.max(1) - 1
    }

    /// As people name outputs: "3–4", or "3" for one.
    pub fn label(self) -> String {
        match self.count {
            0 | 1 => format!("{}", self.first),
            _ => format!("{}–{}", self.first, self.last()),
        }
    }
}

impl Master {
    /// Not written when it is this, so that documents without a master read and write
    /// unchanged.
    pub fn is_default(&self) -> bool {
        *self == Master::default()
    }
}

/// A level an edit may set: a number, or silence.
pub(crate) fn check_gain(db: f64, what: &str) -> Result<(), Error> {
    if db.is_finite() || db == f64::NEG_INFINITY { Ok(()) } else { Err(Error::Invalid(format!("the {what} is not a number"))) }
}

/// A chain names each slot once, and every stored parameter is a number.
pub(crate) fn check_chain(fx: &[FxSlot]) -> Result<(), Error> {
    for (n, slot) in fx.iter().enumerate() {
        if fx[..n].iter().any(|other| other.id == slot.id) {
            return Err(Error::Invalid(format!("fx {} is in the chain twice", slot.id)));
        }
        match &slot.kind {
            FxKind::Builtin { name, params } => {
                if name.is_empty() {
                    return Err(Error::Invalid("a built-in fx needs a name".into()));
                }
                if let Some((param, _)) = params.iter().find(|(_, v)| !v.is_finite()) {
                    return Err(Error::Invalid(format!("the parameter {param} of fx {} is not a number", slot.id)));
                }
            }
            FxKind::Plugin { id, .. } if id.is_empty() => return Err(Error::Invalid("a plug-in fx needs an id".into())),
            FxKind::Plugin { .. } => {}
        }
        if let Some(board) = &slot.board {
            board.check()?;
        }
    }
    Ok(())
}

/// Outputs are counted from 1, one or two at a time.
pub(crate) fn check_output(output: Option<Output>) -> Result<(), Error> {
    match output {
        Some(o) if o.first == 0 || !(1..=2).contains(&o.count) || o.first > 1024 => {
            Err(Error::Invalid("outputs are one or two, counted from 1".into()))
        }
        _ => Ok(()),
    }
}

pub(crate) fn check_sends(track: TrackId, sends: &[Send]) -> Result<(), Error> {
    for (n, send) in sends.iter().enumerate() {
        if sends[..n].iter().any(|other| other.id == send.id) {
            return Err(Error::Invalid(format!("send {} is on the track twice", send.id)));
        }
        if send.to == track {
            return Err(Error::Invalid("a track cannot send to itself".into()));
        }
        check_gain(send.gain_db, "send level")?;
    }
    Ok(())
}

impl Project {
    /// Where each track's signal goes: its parent (or nowhere, for the master) and the
    /// targets of its sends.
    pub fn routes(&self) -> BTreeMap<TrackId, Vec<TrackId>> {
        fn walk(tracks: &[Track], parent: Option<TrackId>, out: &mut BTreeMap<TrackId, Vec<TrackId>>) {
            for t in tracks {
                out.insert(t.id, parent.into_iter().chain(t.props.sends.iter().map(|s| s.to)).collect());
                walk(&t.children, Some(t.id), out);
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.tracks, None, &mut out);
        // A send to a track that is not here goes nowhere.
        let ids: Vec<TrackId> = out.keys().copied().collect();
        for to in out.values_mut() {
            to.retain(|id| ids.contains(id));
        }
        out
    }

    /// Whether the signal of `from` reaches `to`, through folders and sends.
    pub fn reaches(&self, from: TrackId, to: TrackId) -> bool {
        reaches(&self.routes(), from, to)
    }

    /// Whether `track`'s signal comes back to it.
    pub fn loops_through(&self, track: TrackId) -> bool {
        let routes = self.routes();
        routes.get(&track).is_some_and(|next| next.iter().any(|n| reaches(&routes, *n, track)))
    }
}

/// Base64 (RFC 4648, padded) for plug-in state: small enough to write here rather than
/// take a crate for it.
pub mod base64 {
    use crate::Error;

    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
            let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
            for i in 0..4 {
                out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }

    pub fn decode(text: &str) -> Result<Vec<u8>, Error> {
        let bad = || Error::Invalid("a plug-in state is not base64".into());
        let text = text.trim_end_matches('=').as_bytes();
        if text.len() % 4 == 1 {
            return Err(bad());
        }
        let mut out = Vec::with_capacity(text.len() * 3 / 4);
        for chunk in text.chunks(4) {
            let mut n = 0u32;
            for (i, c) in chunk.iter().enumerate() {
                n |= (ALPHABET.iter().position(|a| a == c).ok_or_else(bad)? as u32) << (18 - 6 * i);
            }
            out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..chunk.len() - 1]);
        }
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn bytes_of_every_length_round_trip_as_the_standard_writes_them() {
            assert_eq!(encode(b""), "");
            assert_eq!(encode(b"f"), "Zg==");
            assert_eq!(encode(b"fo"), "Zm8=");
            assert_eq!(encode(b"foo"), "Zm9v");
            assert_eq!(encode(b"foobar"), "Zm9vYmFy");
            let all: Vec<u8> = (0..=255).rev().collect();
            for len in 0..all.len() {
                assert_eq!(decode(&encode(&all[..len])).unwrap(), &all[..len]);
            }
            assert!(decode("Zm9v!").is_err());
            assert!(decode("Z").is_err());
        }
    }
}

/// Whether `to` is `from` or lies downstream of it.
pub fn reaches(routes: &BTreeMap<TrackId, Vec<TrackId>>, from: TrackId, to: TrackId) -> bool {
    let mut seen = vec![from];
    let mut todo = vec![from];
    while let Some(at) = todo.pop() {
        if at == to {
            return true;
        }
        for next in routes.get(&at).into_iter().flatten() {
            if !seen.contains(next) {
                seen.push(*next);
                todo.push(*next);
            }
        }
    }
    false
}
