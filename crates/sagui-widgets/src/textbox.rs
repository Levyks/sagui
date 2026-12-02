use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::RwSignal;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct TextBox {
    text: RwSignal<String>,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    out_id: Option<*mut NodeId>,
}

/// Creates a single-line editable `TextBox` with caret, selection, undo/redo, and clipboard support.
pub fn text_box(text: RwSignal<String>) -> TextBox {
    TextBox {
        text,
        placeholder: String::new(),
        font_size: 14.0,
        width: 240.0,
        padding: Insets::new(10.0, 7.0, 10.0, 7.0),
        out_id: None,
    }
}

impl TextBox {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct TextBoxWidget {
    editor: SingleLineEditor,
    placeholder: String,
    width: f64,
}

impl View for TextBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            TextBoxWidget {
                editor: SingleLineEditor::new(self.text, self.font_size, self.padding),
                placeholder: self.placeholder,
                width: self.width,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for TextBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.editor.update_reactive()
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let font_size = self.editor.font_size;
        let display = self.editor.cached_text().to_owned();
        self.editor
            .recompute_char_offsets(&display, |s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let h = self.editor.line_height + self.editor.padding.y_value();
        Size::new(w, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.editor.paint(
            cx,
            bounds,
            state,
            self.editor.cached_text(),
            &self.placeholder,
            0.0,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let display = self.editor.cached_text().to_owned();
        self.editor
            .handle_event(cx, event, bounds, state, &display, true)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::TextInput);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        node.set_value(self.editor.cached_text().to_owned());
        node.add_action(sagui_core::accesskit::Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::SetValue {
            if let Some(sagui_core::accesskit::ActionData::Value(val)) = &req.data {
                self.editor.set_full_text(val.to_string());
                cx.request_layout();
            }
        }
    }
}
