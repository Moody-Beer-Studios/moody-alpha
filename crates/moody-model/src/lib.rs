//! Moody's document model: the types a project is made of, their ids, the primitive edits
//! that change them, and the text format they are stored in. No audio, no UI, no I/O.

#![forbid(unsafe_code)]

mod arrangement;
pub mod automation;
pub mod board;
mod click;
pub mod comments;
pub mod devicemap;
pub mod follow;
mod gain;
mod groups;
mod id;
mod key;
pub mod lanes;
pub mod midi;
pub mod migrate;
mod mix;
mod op;
pub mod pads;
pub mod pitch;
pub mod played;
mod preset;
mod project;
pub mod ripple;
mod section;
pub mod smf;
pub mod takes;
mod tempo;
mod visibility;
pub mod warp;

pub use arrangement::{Arrangement, Entry, Leg, MAX_REPEATS};
pub use automation::{
    AutoLane, AutoMode, AutoOwner, AutoPoint, AutoTarget, Automation, FADER_FLOOR_DB, FADER_TOP_DB, Law, fader_db, fader_pos,
};
pub use board::{Board, Cable, Exposed, MidiCable, Node, Ports, ValueKey, Wire};
pub use click::{BarClick, CLICK_LEVELS, Click, ClickPattern, ClickSound, MAX_CLICK_PITCH, MAX_SUBDIVISION, resplit};
pub use comments::{
    ASSISTANT, ASSISTANT_NAME, Comments, Conversation, Event, Message, Proposal, Said, Target, What, mark_names, name_mark,
    named, pieces,
};
pub use devicemap::{Controller, ControllerKind, DeviceMap, ProgramName};
pub use follow::{Fills, Follow, PadPoint, Pieces};
pub use gain::{GAIN_LINE_RANGE, GAIN_POINT_GAP, GainLine};
pub use groups::{EditGroup, Grouped};
pub use id::{
    ArrangementId, AuthorId, AutoId, ConversationId, EventId, FxId, GroupId, ItemId, LaneId, SectionId, SendId, SetId, SourceId,
    TrackId,
};
pub use key::{Key, KeyChange, Scale, key_at_bar, set_key};
pub use lanes::{Crossfade, OVERLAP_MIN, PUNCH_FADE, Piece};
pub use midi::{Clip, Control, ControlKind, Midi, MidiIn, MidiOut, Note, PPQ, TRACK_PORT_PREFIX, TRACKPAD_PORT};
pub use mix::{ChannelFormat, FxKind, FxSlot, Master, Output, Pad, PadSound, PluginFormat, Send, base64, reaches};
pub use op::Op;
pub use pads::{Held, Moves, NoteLayout, NotePads};
pub use pitch::{End, NoteEdit, NoteValues, PitchEdits};
pub use played::{Played, PlayedControl, PlayedNote, PlayedPiece};
pub use preset::{Applied, LostSend, PresetFx, PresetSend, TrackPreset};
pub use project::{
    Colour, Content, FORMAT, Fade, FadeShape, Freeze, FreezeTap, Input, Item, ItemRef, LOG_RANGE_DB, Lane, MIN_ITEM_LEN, Parent,
    Project, ProjectProps, Source, StretchMode, Timebase, Track, TrackProps, TrackSlot,
};
pub use section::{Section, region_at, section_rows};
pub use takes::{Cut, Flat, LANE_COLOURS, Reach};
pub use tempo::{BPM_RANGE, Signature, TempoMap, TempoPoint};
pub use visibility::VisibilitySet;
pub use warp::{MARKER_GAP, STRETCH_RANGE, Warp, WarpMarker};

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// Something referred to by id is not in the project.
    Missing { what: &'static str, id: String },
    /// The edit would leave the project in a state that makes no sense.
    Invalid(String),
    /// The text is not a project this build can read.
    Format(String),
}

impl Error {
    pub(crate) fn missing(what: &'static str, id: impl fmt::Display) -> Self {
        Error::Missing { what, id: id.to_string() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Missing { what, id } => write!(f, "there is no {what} {id}"),
            Error::Invalid(why) => f.write_str(why),
            Error::Format(why) => write!(f, "cannot read the project: {why}"),
        }
    }
}

impl std::error::Error for Error {}
