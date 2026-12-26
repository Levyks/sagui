//! Core reactive, layout, input, and retained rendering primitives for `sagui`.
//!
//! The guides are in the package `sagui`, in `docs`. AI agents start with
//! [`docs/ai-agents.md`](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md).
//!
//! This crate intentionally has zero OS, windowing, or GPU dependencies so it
//! compiles quickly, targets WebAssembly cleanly, and runs headless tests in parallel.

#[cfg(feature = "a11y")]
pub use accesskit;

pub mod animation;
pub mod app;
pub mod channel;
pub mod color;
pub mod command;
pub mod diagnostics;
pub mod event;
#[doc(hidden)]
pub mod fonts;
pub mod geometry;
pub mod host;
pub mod id;
pub mod layout;
#[doc(hidden)]
pub mod line_break;
pub mod localization;
pub mod platform;
pub mod reactive;
pub mod render;
pub mod style;
pub mod system;
pub mod task;
pub mod timer;
pub mod touch;
pub mod tree;
