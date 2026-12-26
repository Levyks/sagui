//! Tinted rows, for `.row_tone()`.
use crate::BadgeTone;
use crate::engine::Engine;
use sagui_core::{color::Color, style::Colors};
use std::{hash::Hash, rc::Rc};

/// The tint of a row, if it has one.
pub(crate) type Paint = Rc<dyn Fn(&Colors, usize) -> Option<Color>>;

/// See-through, so that selection and hover show under it.
const ALPHA: u8 = 34;

pub(crate) fn paint<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: Engine<T, K>,
    tone: impl Fn(&T) -> Option<BadgeTone> + 'static,
) -> Paint {
    Rc::new(move |c, row| {
        let tone = engine.with(|rows| rows.item(row).and_then(&tone))?;
        let ink = match tone {
            BadgeTone::Neutral => c.muted,
            BadgeTone::Accent => c.accent,
            BadgeTone::Success => c.success,
            BadgeTone::Warning => c.warning,
            BadgeTone::Danger => c.danger,
        };
        Some(ink.with_alpha(ALPHA))
    })
}
