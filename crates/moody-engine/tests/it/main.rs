//! moody-engine's integration tests, in one binary: each file a module.

// Any allocation inside `Processor::process` aborts the test run (B-5). The check is per
// thread, so tests outside `assert_no_alloc` allocate freely.
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod ahead;
mod automation;
mod board;
mod capture;
mod decode;
mod disk;
mod engine;
mod flatten;
mod formats;
mod freeze;
mod gain_line;
mod groups;
mod hear;
mod inplace;
mod listen;
mod loop_record;
mod midi;
mod midi_input;
mod midi_out;
mod midi_takes;
mod midifile;
mod mix;
mod modular;
mod outputs;
mod parallel;
mod quantize;
mod rates;
mod recorder;
mod recording_over;
mod render;
mod reverse;
mod ripple;
mod simulated;
mod takes;
mod tune;
mod warp;
