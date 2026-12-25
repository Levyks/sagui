//! Widgets for sagui that most applications do not need: [`hex_view`].

mod hex;
mod strings;

pub use hex::{HexColumn, HexHighlight, HexSelection, HexView, format_hex, format_text, hex_view};
