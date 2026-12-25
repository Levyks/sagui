//! Connects a running sagui application to `sagui-inspect`, the inspector.
//!
//! An application turns it on with the `inspect` feature of `sagui`. It is only part of
//! builds with debug assertions, listens on this computer alone, and does nothing until
//! an inspector connects with the token from a file that only the user can read.

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub mod adb;
pub mod client;
#[cfg(feature = "engine")]
pub mod engine;
pub mod job;
pub mod limits;
#[cfg(all(feature = "listen", not(target_arch = "wasm32")))]
pub mod listen;
#[cfg(feature = "engine")]
pub mod problems;
#[cfg(feature = "proof")]
pub mod proof;
pub mod protocol;
#[cfg(feature = "engine")]
pub mod server;
