//! [`tooltip`] and [`tooltip_view`], the wrapper forms of the tree's tooltips.

use crate::label::{IntoTextSource, TextSource};
use sagui_core::id::NodeId;
use sagui_core::tree::{Tooltip, UiTree, View};
use std::time::Duration;

pub use sagui_core::tree::TooltipPlacement as ToolTipPlacement;

pub struct ToolTip<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    tooltip: Tooltip,
}

/// Wraps a child view so that resting the pointer on it shows `text` in a floating card.
///
/// The card appears after 500 ms (see [`ToolTip::delay`]); moving to a neighbour right
/// after shows the neighbour's at once. It takes no input and wraps long text. The
/// `.tooltip(..)` modifier does the same for any view.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn tooltip<C: View>(child: C, text: impl IntoTextSource) -> ToolTip<C> {
    let text: TextSource = text.into_text_source();
    ToolTip {
        modifiers: Default::default(),
        child,
        tooltip: Tooltip::text(move || text.eval()),
    }
}

/// [`tooltip`] showing a view, built each time the card appears. The card takes no
/// input, so do not put controls in it.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn tooltip_view<C: View, V: View + 'static>(
    child: C,
    content: impl Fn() -> V + 'static,
) -> ToolTip<C> {
    ToolTip {
        modifiers: Default::default(),
        child,
        tooltip: Tooltip::view(content),
    }
}

impl<C> ToolTip<C> {
    pub fn placement(mut self, placement: ToolTipPlacement) -> Self {
        self.tooltip = self.tooltip.placement(placement);
        self
    }

    /// How long the pointer rests before the card appears. Default 500 ms.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.tooltip = self.tooltip.delay(delay);
        self
    }
}

impl<C: View> ToolTip<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<C: View> View for ToolTip<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = self.child.build(tree);
        tree.set_tooltip(id, self.tooltip);
        modifiers.apply(tree, id)
    }
}
