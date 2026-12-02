//! Masked password input control (`PasswordBox`) with clickable Show/Hide toggle.

use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::RwSignal;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct PasswordBox {
    text: RwSignal<String>,
    placeholder: String,
    font_size: f64,
    width: f64,
    padding: Insets,
    mask_char: char,
    out_id: Option<*mut NodeId>,
}

/// Creates a masked single-line `PasswordBox` with a built-in Show/Hide toggle button.
pub fn password_box(text: RwSignal<String>) -> PasswordBox {
    PasswordBox {
        text,
        placeholder: String::new(),
        font_size: 14.0,
        width: 240.0,
        padding: Insets::new(10.0, 7.0, 10.0, 7.0),
        mask_char: '•',
        out_id: None,
    }
}

impl PasswordBox {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn mask_char(mut self, ch: char) -> Self {
        self.mask_char = ch;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct PasswordBoxWidget {
    editor: SingleLineEditor,
    placeholder: String,
    width: f64,
    mask_char: char,
    revealed: bool,
    toggle_width: f64,
}

impl View for PasswordBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            PasswordBoxWidget {
                editor: SingleLineEditor::new(self.text, self.font_size, self.padding),
                placeholder: self.placeholder,
                width: self.width,
                mask_char: self.mask_char,
                revealed: false,
                toggle_width: 44.0,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl PasswordBoxWidget {
    fn display_text(&self) -> String {
        if self.revealed {
            self.editor.cached_text().to_owned()
        } else {
            self.mask_char
                .to_string()
                .repeat(self.editor.cached_text().chars().count())
        }
    }

    fn toggle_rect(&self, bounds: Rect) -> Rect {
        Rect::new(
            (bounds.x1 - self.toggle_width).max(bounds.x0),
            bounds.y0 + 2.0,
            bounds.x1 - 2.0,
            bounds.y1 - 2.0,
        )
    }
}

impl Widget for PasswordBoxWidget {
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
        let display = self.display_text();
        self.editor
            .recompute_char_offsets(&display, |s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let h = self.editor.line_height + self.editor.padding.y_value();
        Size::new(w, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let display = self.display_text();
        self.editor.paint(
            cx,
            bounds,
            state,
            &display,
            &self.placeholder,
            self.toggle_width,
        );

        let toggle = self.toggle_rect(bounds);
        let lbl = if self.revealed { "Hide" } else { "Show" };
        let lbl_size = 11.5;
        let ly = bounds.y0 + (bounds.height() - lbl_size * 1.2) * 0.5;
        cx.draw_text(
            lbl,
            Point::new(toggle.x0 + 6.0, ly),
            lbl_size,
            cx.theme().accent,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if self.toggle_rect(bounds).contains(*pos) {
                self.revealed = !self.revealed;
                let font_size = self.editor.font_size;
                let display = self.display_text();
                self.editor
                    .recompute_char_offsets(&display, |s| cx.measure_text(s, font_size));
                cx.request_paint();
                return Propagation::Stop;
            }
        }
        if let Event::PointerMove { pos, .. } = event {
            if state.contains(NodeFlags::PRESSED) && self.toggle_rect(bounds).contains(*pos) {
                return Propagation::Stop;
            }
        }
        let display = self.display_text();
        self.editor
            .handle_event(cx, event, bounds, state, &display, self.revealed)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node =
            sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::PasswordInput);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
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
