//! Placeholder shapes shown while content loads: [`skeleton`] and [`skeleton_text`].

use crate::chrome;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// The view made by [`skeleton`] and [`skeleton_text`].
pub struct Skeleton {
    modifiers: sagui_core::tree::Modifiers,
    /// Lines of text, or none for one block.
    lines: Option<usize>,
}

/// A still block where something will appear. It fills the width offered and is one
/// line of text high; give it the size of what it stands for with `.size(..)`.
///
/// It says nothing to assistive technology.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn skeleton() -> Skeleton {
    Skeleton {
        modifiers: Default::default(),
        lines: None,
    }
}

/// A still block for each of `lines` lines of body text, the last one shorter.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn skeleton_text(lines: usize) -> Skeleton {
    Skeleton {
        modifiers: Default::default(),
        lines: Some(lines),
    }
}

impl Skeleton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Skeleton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(Bars { lines: self.lines }, SmallVec::new());
        modifiers.apply(tree, id)
    }
}

struct Bars {
    lines: Option<usize>,
}

impl Widget for Bars {
    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let body = cx.theme().typography.body;
        let height = f64::from(body.line_height) * self.lines.unwrap_or(1) as f64;
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            f64::from(body.size) * 16.0
        };
        constraints.constrain(Size::new(width, height))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let fill = theme.colors.track;
        let radius = theme.button.radius;
        let Some(lines) = self.lines else {
            cx.fill_rounded_rect(chrome::rounded(bounds, radius), fill);
            return;
        };
        let line = f64::from(theme.typography.body.line_height);
        let bar = f64::from(theme.typography.body.size) * 0.8;
        for i in 0..lines {
            let top = bounds.y0 + i as f64 * line + (line - bar) * 0.5;
            let share = if i + 1 == lines && lines > 1 {
                0.6
            } else {
                1.0
            };
            let rect = Rect::new(
                bounds.x0,
                top,
                bounds.x0 + bounds.width() * share,
                top + bar,
            );
            cx.fill_rounded_rect(chrome::rounded(rect, radius), fill);
        }
    }
}
