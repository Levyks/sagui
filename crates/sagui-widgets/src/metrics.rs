//! Shared default control metrics.
//!
//! `button`, `text_box`, `password_box` and `combo_box` all default to
//! [`CONTROL_FONT_SIZE`] and size their height as
//! `measure_text("Ag", CONTROL_FONT_SIZE).height + 2 * CONTROL_PADDING_Y`, so a toolbar
//! row mixing them lines up without per-call overrides (≈32–33px with Segoe UI).

/// Default font size of buttons and single-line text inputs.
pub const CONTROL_FONT_SIZE: f64 = 14.0;
/// Default vertical padding (top and bottom) of buttons and single-line text inputs.
pub const CONTROL_PADDING_Y: f64 = 7.0;
