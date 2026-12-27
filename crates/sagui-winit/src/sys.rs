//! The windows and events of the system, by the names of `winit`: on Windows from code
//! of our own in `win`, which has only what sagui uses, elsewhere from `winit` itself.
//! The host above it is the same on both.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
#[cfg(not(windows))]
pub use winit::*;
