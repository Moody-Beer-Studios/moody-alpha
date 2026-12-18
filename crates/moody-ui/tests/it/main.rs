//! moody-ui's integration tests, in one binary: each file a module, `rig` the window they
//! drive. The editor tests need the main thread and are a binary of their own
//! (`tests/editors.rs`).

mod rig;

mod arrangement_panel;
mod audio;
mod audio_editor;
mod budget;
mod builtins;
mod capture;
mod click;
mod controllers;
mod drum_maps;
mod editor;
mod editor_channels;
mod editor_lanes;
mod follow;
mod formats;
mod freeze;
mod ghost;
mod import;
mod inplace;
mod instruments;
mod kit;
mod look;
mod m5_seams;
mod macros;
mod media;
mod midi;
mod midifile;
mod pace;
mod plugins;
mod rates;
mod render;
mod sample;
mod setlist;
mod showcase;
mod site;
mod trackpad;
mod trackpad_notes;
mod window;
mod zone;
