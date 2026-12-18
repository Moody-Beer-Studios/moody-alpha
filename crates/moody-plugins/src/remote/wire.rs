//! What Moody and a helper say to each other off the audio thread: lines of JSON, asks down
//! the helper's stdin and what it tells up its stdout. An ask that has an answer gets it
//! under its own number; the rest of what the helper tells is news, unasked.

use std::path::PathBuf;

use moody_model::PluginFormat;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{EditorLook, EditorTry};
use crate::editor::{EditorBar, Place};
use crate::plugin::ParamChange;
use crate::{ParamInfo, PluginInfo};

/// Both sides must be of one build of Moody: the block in shared memory is laid out by it.
/// Count it up with every change to the block or to these messages.
pub const PROTOCOL: u32 = 5;

/// A number as its bits: a value comes back as it was, an infinite tail included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bits(pub f64);

impl Serialize for Bits {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0.to_bits())
    }
}

impl<'de> Deserialize<'de> for Bits {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Bits, D::Error> {
        u64::deserialize(deserializer).map(|bits| Bits(f64::from_bits(bits)))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub ask: Ask,
}

/// What Moody asks of a helper. Those without an answer say so.
#[derive(Debug, Serialize, Deserialize)]
pub enum Ask {
    /// Always the first: makes the plug-in, restores `state` (base64) and maps the block
    /// called `shm`, of `block` bytes. Answered with `Loaded`.
    Load { protocol: u32, format: PluginFormat, bundle: PathBuf, id: String, state: Option<String>, shm: String, block: usize },
    /// `Fx::prepare`, on the helper's main thread. Answered with `Prepared`.
    Prepare { rate: Bits, max_block: usize },
    /// `Fx::set_channels`. Answered with `Channels`.
    SetChannels { channels: usize },
    /// No answer: its value comes back with the news.
    SetParam { id: u32, value: Bits },
    /// Answered with `Text`.
    ParamText { id: u32, value: Bits },
    /// Answered with `Value`.
    ParamFromText { id: u32, text: String },
    /// Answered with `State`.
    SaveState,
    /// Answered with `Done`.
    LoadState { state: String },
    /// Answered with `Flag`.
    SetOffline,
    /// The audio half was dropped: the plug-in is deactivated. No answer.
    DropFx,
    /// Opens the editor in a window of the helper's, or brings the open one to the front;
    /// `off_screen` keeps it (and every later one) off the screen, for tests. Answered with
    /// `Editor`.
    OpenEditor { title: String, place: Option<Place>, bar: EditorBar, off_screen: bool },
    /// What the host bar over the editor shows from now on. No answer.
    EditorBar(EditorBar),
    /// Answered with `Done`.
    CloseEditor,
    /// Neither Moody nor any of its helpers is the active app (or one is again): the
    /// editor's window goes off the screen (or comes back, with Moody's windows). No answer.
    EditorsAway(bool),
    /// For tests, and for looking: what the editor's window is like and holds, with its
    /// picture as a PNG when `picture`, and with `colour` (sRGB) as the picture's colour
    /// space has it. Answered with `Looked`.
    LookAtEditor { picture: bool, colour: Option<(f64, f64, f64)> },
    /// For tests: what a user's hands would do to the editor's window. Answered with
    /// `Tried`.
    TryEditor(EditorTry),
    /// For tests: what a function of a library loaded in the helper writes
    /// (`fn(buf, len) -> len`), as the test plug-ins tell how their host behaved. Answered
    /// with `Said`.
    Said { library: PathBuf, symbol: String },
    /// The helper's audio thread is to join the workgroup whose port Moody has just sent to
    /// the helper's own port (`ports.rs`), leaving the one it is in; in the block it says
    /// `serial` once it has. No answer.
    JoinWorkgroup { serial: u32 },
    /// It is to leave the workgroup it is in. No answer.
    LeaveWorkgroup,
    /// Whether the helper's main run loop still turns: answered with `Pong` from that loop
    /// itself, also while the plug-in runs it inside a call (a dialog of its own), and not
    /// while the main thread is stuck or busy without it.
    Ping,
    /// Lets go of the plug-in and ends the process. No answer.
    Quit,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Loaded(Box<Loaded>),
    Prepared {
        active: bool,
        latency: usize,
        tail: Bits,
        channels: Option<u32>,
        takes_notes: bool,
    },
    Channels {
        fits: bool,
        active: bool,
        channels: Option<u32>,
    },
    Text {
        id: u32,
        value: Bits,
        text: Option<String>,
    },
    Value(Option<Bits>),
    State(String),
    Done,
    Pong,
    Flag(bool),
    Said(String),
    /// Whether it has an editor as far as is known now, whether one is open and where, and
    /// why it did not open.
    Editor {
        has: bool,
        open: bool,
        place: Option<Place>,
        error: Option<String>,
    },
    Looked(Option<Box<EditorLook>>),
    Tried(Option<(f64, f64)>),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Loaded {
    pub info: PluginInfo,
    pub params: Vec<ParamInfo>,
    pub values: Vec<(u32, Bits)>,
    pub channels: Option<u32>,
    pub latency: usize,
    /// Why the state it was to start with could not be restored.
    pub state_error: Option<String>,
    pub misbehaviour: u32,
    pub has_editor: bool,
}

/// What a helper tells.
#[derive(Debug, Serialize, Deserialize)]
pub enum Tell {
    Answer { re: u64, reply: Result<Reply, String> },
    News(News),
}

/// What happened in a helper, unasked.
#[derive(Debug, Serialize, Deserialize)]
pub enum News {
    /// The parameters were read again, with the value of each, `after` that ask.
    Params { after: u64, params: Vec<ParamInfo>, values: Vec<(u32, Bits)> },
    /// The values that are no longer what Moody was last told, read `after` that ask was
    /// obeyed: a value Moody has set since is newer than what is told here.
    Values { after: u64, values: Vec<(u32, Bits)> },
    /// What the plug-in's `tick` gave, when it gave anything. `restart` is told once for
    /// each time the plug-in asks, until it is prepared again.
    Tick {
        restart: bool,
        latency_changed: bool,
        params_changed: bool,
        state_dirty: bool,
        changes: Vec<Change>,
        misbehaviour: u32,
        editor_closed: bool,
        space: u32,
        bypass: u32,
        keys: Vec<String>,
        /// What was chosen under the host bar's name to take the plug-in's place.
        #[serde(default)]
        replace: Option<String>,
    },
    /// Whether the editor is open and shown, and where its window is, when either changed
    /// by itself: the user moved the window, the plug-in hid its editor.
    Editor { open: bool, place: Option<Place> },
    /// The helper became the active app (the user clicked its editor), or stopped being it.
    Active(bool),
}

/// A `ParamChange`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Change {
    Value(u32, Bits),
    Begin(u32),
    End(u32),
}

impl From<ParamChange> for Change {
    fn from(change: ParamChange) -> Change {
        match change {
            ParamChange::Value { id, value } => Change::Value(id, Bits(value)),
            ParamChange::Begin { id } => Change::Begin(id),
            ParamChange::End { id } => Change::End(id),
        }
    }
}

impl From<Change> for ParamChange {
    fn from(change: Change) -> ParamChange {
        match change {
            Change::Value(id, value) => ParamChange::Value { id, value: value.0 },
            Change::Begin(id) => ParamChange::Begin { id },
            Change::End(id) => ParamChange::End { id },
        }
    }
}
