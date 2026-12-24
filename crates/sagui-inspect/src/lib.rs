//! Connects a running sagui application to `sagui-inspect`, the inspector.
//!
//! An application turns it on with the `inspect` feature of `sagui`. It is only part of
//! builds with debug assertions, listens on this computer alone, and does nothing until
//! an inspector connects with the token from a file that only the user can read.

pub mod client;
#[cfg(feature = "engine")]
pub mod engine;
#[cfg(feature = "engine")]
pub mod problems;
pub mod protocol;
#[cfg(feature = "engine")]
pub mod server;
