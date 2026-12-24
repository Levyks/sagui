//! An implementation detail of `sagui`: the renderers of its `native` feature.
//! Depend on `sagui` instead.

#[cfg(windows)]
pub use sagui_d2d as d2d;
#[cfg(windows)]
pub use sagui_gdi as gdi;

#[cfg(target_arch = "wasm32")]
pub use sagui_canvas as canvas;

#[cfg(not(any(windows, target_arch = "wasm32")))]
pub use sagui_sw as sw;
