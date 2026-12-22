//! Reaper's project files (`.rpp`), for bringing a band's projects into Moody and sending
//! tracks back into them (the plan: "Reaper projects in and out of Moody").
//!
//! `rpp` reads a file into its chunks and writes it back byte for byte, keeping every line
//! it does not understand: what makes it safe to change one track of somebody else's
//! project and leave the rest as Reaper wrote it.

#![forbid(unsafe_code)]

pub mod fx;
pub mod import;
pub mod rpp;

pub use import::{Imported, Media, Render, import};
pub use rpp::{Chunk, Error, Line, Node, Rpp, quote, tokens};
