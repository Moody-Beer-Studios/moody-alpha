//! Moody's audio engine. A project is compiled into an immutable plan for one sample
//! rate; a processor plays the plan on the audio thread, or renders it offline. Positions
//! are seconds until the last moment, so no rate is special (E-1, E-2).

mod ahead;
mod auto;
mod capture;
mod click;
#[cfg(target_os = "macos")]
mod coreaudio;
pub mod decode;
mod device;
mod devices;
mod engine;
pub mod flatten;
pub mod freeze;
pub mod inplace;
mod latency;
mod media;
mod midi;
mod midi_io;
mod midi_lanes;
mod midi_out;
mod monitor;
mod plan;
mod pool;
mod processor;
mod rack;
mod reader;
mod recorder;
pub mod render;
pub mod sim;
mod tune;
mod warp;
mod workgroup;

pub use ahead::{DEFAULT_MS as RENDER_AHEAD_MS, StopMode};
pub use capture::{CAPTURE_SECS, CaptureSpec, Captured, MIN_PIECE_SECS, capture_bytes};
pub use device::Load;
pub use devices::{BUFFERS, Choice, DeviceInfo, DeviceList, RATES, pick};
pub use engine::{Costs, Engine, Event};
pub use latency::{Probe, probe, round_trip};
pub use media::{Audio, AudioCache, Media, Samples, own_source, save_wav};
pub use midi::{Heard, LiveIn, RawMidi};
pub use midi_io::{ControlIn, MidiPorts, MidiTake, SIM_INPUT, SIM_OUTPUT, StepNote, TrackpadIn};
pub use midi_out::{Inbox, OutMsg, SentMidi, port_key};
pub use monitor::{Hear, Monitor, MonitorIn};
pub use moody_dsp::fx::{BUILTINS, Builtin, Fx, ParamDesc, Readout, Unit, builtin};
pub use moody_dsp::resample::Quality;
pub use plan::{KernelCache, Plan, RecordMute, compile, compile_auditioning, compile_in, compile_with, has_output};
pub use pool::{Pool, Threads};
pub use processor::{Cmd, Control, Listen, MAX_BLOCK, Processor, Route, Scratch, Shared, render};
pub use rack::{FxFactory, Layout, Lend, Rack, board_param_id, builtins, make_board, make_builtin, make_builtin_slot, pad_specs};
pub use recorder::{Feed, LIVE_BINS_PER_SECOND, LiveTake, Recorder, Sync, Take, TakeSpec};
pub use sim::{Drive, SimSpec};
pub use workgroup::Workgroup;

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct Error(pub String);

impl Error {
    pub(crate) fn from_display(e: impl fmt::Display) -> Self {
        Error(e.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
