//! Tinted rows, for `.row_tone()`.
use crate::BadgeTone;
use crate::engine::Engine;
use sagui_core::{geometry::Rect, render::PaintCx};
use std::{hash::Hash, rc::Rc};

/// Paints the tint of a row, if it has one.
pub(crate) type Paint = Rc<dyn Fn(&mut PaintCx<'_>, usize, Rect)>;

/// See-through, so that selection and hover show under it.
const ALPHA: u8 = 34;

pub(crate) fn paint<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: Engine<T, K>,
    tone: impl Fn(&T) -> Option<BadgeTone> + 'static,
) -> Paint {
    Rc::new(move |cx, row, area| {
        let Some(tone) = engine.with(|rows| rows.item(row).and_then(&tone)) else {
            return;
        };
        let theme = cx.theme();
        let c = theme.colors;
        let ink = match tone {
            BadgeTone::Neutral => c.muted,
            BadgeTone::Accent => c.accent,
            BadgeTone::Success => c.success,
            BadgeTone::Warning => c.warning,
            BadgeTone::Danger => c.danger,
        };
        let radius = theme.row.radius;
        cx.fill_rounded_rect(crate::chrome::rounded(area, radius), ink.with_alpha(ALPHA));
    })
}
