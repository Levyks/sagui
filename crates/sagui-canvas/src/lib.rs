//! Draws sagui frames with the browser's Canvas 2D context.
//!
//! Every [`RenderCommand`](sagui_core::render::RenderCommand) maps onto the context,
//! and text is measured with the same browser font that draws it. The browser does
//! shaping and per-character font fallback, so nothing here rasterizes or ships a font.
//!
//! The crate is empty on targets other than `wasm32`.

mod css;

#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(target_arch = "wasm32")]
mod text;

#[cfg(target_arch = "wasm32")]
pub use renderer::{CanvasRenderer, register_font};
#[cfg(target_arch = "wasm32")]
pub use text::CanvasTextMeasurer;
