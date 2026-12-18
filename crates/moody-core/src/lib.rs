//! Moody's headless core. A `Session` holds an open project; every change to it is an
//! action from the registry, run inside a transaction that becomes one undo step. The GUI,
//! the CLI and scripts are all frontends to this and have no other way in.

mod actions;
pub mod align;
mod args;
mod arrangements;
pub mod attacks;
mod automation;
mod comments;
pub mod controllers;
mod crossfade;
mod flatten;
pub mod follow;
pub mod free;
mod frozen;
pub mod gain;
mod groups;
mod inplace;
mod item_controls;
pub use item_controls::of_kind;
pub mod board;
pub mod drums;
mod history;
mod journal;
mod levels;
mod lock;
mod macros;
mod midi;
mod mix;
mod pitch;
mod presets;
pub mod quantize;
mod record;
pub mod replace;
pub mod retakes;
mod reverse;
mod ripple;
mod session;
mod silence;
mod states;
mod store;
mod takes;
pub mod templates;
pub mod transients;
mod visibility;
pub mod warp;

pub use actions::{ActionDef, Context, Run, retime};
pub use args::{Args, Kind, Lit, Param};
pub use automation::write as write_automation;
pub use crossfade::CROSSFADE_MAX;
pub use flatten::{Flatten, FlattenPlan, Flattened, flatten, flatten_plan};
pub use groups::NEAR as GROUP_NEAR;
pub use history::{KEPT_STEPS, Kept, kept_steps, load_history, save_history};
pub use inplace::{Rendered, add_rendered, in_place_refusal};
pub use journal::Journal;
pub use levels::loudness;
pub use lock::{Held, Lock, host_name};
pub use macros::{MACRO_PREFIX, Macro, MacroStep, Macros, Planned};
/// What `Session::set_analysis` takes, for those that analyse a file themselves (tests).
pub use moody_analysis::Analysis;
pub use record::{
    CutShort, Pass, Phase, Placement, Punch, Recorded, RecordedMidi, add_captures, add_captures_with_midi, add_loop_recordings,
    add_recordings, add_recordings_with_midi, passes, placement,
};
pub use ripple::{RangeClip, TrackClip, insert_time};
pub use session::{
    Author, Change, HISTORY_BYTES, HistoryLine, InstalledPlugin, Placed, PluginParam, Selection, Session, Txn, View, secs_at,
    ticks_at,
};
pub use store::{Copied, EXTENSION, Store, StoreError, canonical, canonical_parent, local_time, new_idea_dir};
pub use takes::land;

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    UnknownAction(String),
    /// The arguments do not match what the action declares.
    Args {
        action: &'static str,
        why: String,
    },
    /// The action has nothing to work on right now.
    Disabled(&'static str),
    /// The action ran and declined; nothing was changed.
    Refused(String),
    Model(moody_model::Error),
}

impl From<moody_model::Error> for Error {
    fn from(e: moody_model::Error) -> Self {
        Error::Model(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::UnknownAction(id) => write!(f, "there is no action \"{id}\""),
            Error::Args { action, why } => write!(f, "{action}: {why}"),
            Error::Disabled(id) => write!(f, "{id} has nothing to work on"),
            Error::Refused(why) => f.write_str(why),
            Error::Model(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}
