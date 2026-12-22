//! The assistant (O-5, O-6; DESIGN §16): Moody talks to models itself, on this computer or
//! hosted, in the two formats that cover them (`Format`), with keys in the system's
//! keychain. The window asks it from a conversation; `moody mcp` gives the same tools to an
//! assistant outside (`mcp`).
//!
//! It is sent text, never audio: what a conversation is on, described, with an analysis of
//! it. Nothing here touches a device or the window: the requests are blocking and run on a
//! thread of their own (`Pending`).

#![forbid(unsafe_code)]

pub mod ask;
mod connection;
pub mod describe;
mod http;
mod keys;
pub mod mcp;
pub mod relay;
pub mod tools;
pub mod wire;

pub use connection::{Connection, Connections, Format, KNOWN, Known, host_of, is_local};
pub use http::{Client, Failure, Http, Method, Pending, Request, StandIn, Transport};
pub use keys::{Keychain, Keys, MemoryKeys, Remembered, shown};
pub use wire::{Call, Chat, Reply, Tool};
