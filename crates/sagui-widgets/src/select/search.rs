//! `search()`: text typed in the field itself, matched without case or accents.
//!
//! Nothing here is linked into a select without it: the builder keeps a function
//! pointer to reach each part.

use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::tree::TextInputState;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{Insets, Rect},
    id::SignalId,
    reactive::RwSignal,
    render::PaintCx,
    tree::{Cx, NodeFlags, TreeLayoutCx},
};
use std::time::Duration;

/// The text editor inside a searching field.
pub(crate) trait Editor {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>);
    fn input_state(&self) -> Option<TextInputState<'_>>;
    fn layout(&mut self, cx: &mut TreeLayoutCx<'_>, rect: Rect);
    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        rect: Rect,
        state: NodeFlags,
    ) -> Propagation;
    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect, state: NodeFlags, placeholder: &str);
    fn caret(&self, rect: Rect) -> Rect;
    /// For a finger, see `Widget::touch_info`.
    fn selection_ends(&self, rect: Rect) -> Option<[Option<Rect>; 2]>;
    fn tick(&mut self, now: Duration) -> (bool, bool);
}

struct Line(SingleLineEditor);

impl Editor for Line {
    fn input_state(&self) -> Option<TextInputState<'_>> {
        self.0.input_state()
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.0.update_reactive()
    }

    fn layout(&mut self, cx: &mut TreeLayoutCx<'_>, rect: Rect) {
        let size = f64::from(cx.theme().typography.body.size);
        self.0.font_size = size;
        self.0.measure(|s| cx.measure_text(s, size));
        self.0.arrange(rect);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        rect: Rect,
        state: NodeFlags,
    ) -> Propagation {
        self.0.handle_event(cx, event, rect, state)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect, state: NodeFlags, placeholder: &str) {
        self.0.paint_text(cx, rect, state, placeholder);
    }

    fn caret(&self, rect: Rect) -> Rect {
        self.0.caret_rect(rect)
    }

    fn selection_ends(&self, rect: Rect) -> Option<[Option<Rect>; 2]> {
        self.0.selection_ends(rect)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.0.tick(now)
    }
}

pub(crate) fn editor(text: RwSignal<String>) -> Box<dyn Editor> {
    // The size is replaced by the theme's at the first layout.
    Box::new(Line(SingleLineEditor::new(text, 1., Insets::ZERO)))
}
