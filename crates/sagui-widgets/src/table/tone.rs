//! Tinted rows, for `.row_tone()`.
use crate::BadgeTone;
use sagui_core::{color::Color, style::Colors};

/// The tint of a row with a tone. Only `.row_tone()` names [`tint`].
pub(crate) type Tint = fn(&Colors, BadgeTone) -> Color;

/// See-through, so that selection and hover show under it.
const ALPHA: u8 = 34;

pub(crate) fn tint(c: &Colors, tone: BadgeTone) -> Color {
    let ink = match tone {
        BadgeTone::Neutral => c.muted,
        BadgeTone::Accent => c.accent,
        BadgeTone::Success => c.success,
        BadgeTone::Warning => c.warning,
        BadgeTone::Danger => c.danger,
    };
    ink.with_alpha(ALPHA)
}
