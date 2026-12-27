//! The windows and events of the system, by the names of `winit`: on Windows from code
//! of our own in `win` and in a browser from that in `web`, which have only what sagui
//! uses, elsewhere from `winit` itself. The host above it is the same on all.

#[cfg(any(windows, target_arch = "wasm32"))]
mod names;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod win;
#[cfg(target_arch = "wasm32")]
pub use web::*;
#[cfg(windows)]
pub use win::*;
#[cfg(not(any(windows, target_arch = "wasm32")))]
pub use winit::*;
