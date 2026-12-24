use crate::label::{IntoTextSource, TextSource};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};

pub struct TextBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    text: Binding<String>,
    placeholder: TextSource,
    placeholder_key: Option<Message>,
    font_size: f64,
    width: ReactiveProp<f64>,
    padding: Insets,
    clearable: ReactiveProp<bool>,
}

/// Creates a single-line editable `TextBox` with caret, selection, undo/redo, clear button,
/// validation error display, and clipboard support.
pub fn text_box(text: impl Bind<String>) -> TextBox {
    TextBox {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        text: text.bind(),
        placeholder: "".into_text_source(),
        placeholder_key: None,
        font_size: CONTROL_FONT_SIZE,
        width: 240.0.into_reactive(),
        padding: Insets::new(10.0, CONTROL_PADDING_Y, 10.0, CONTROL_PADDING_Y),
        clearable: false.into_reactive(),
    }
}

impl TextBox {
    crate::form::input_methods!(String);
    crate::form::string_methods!();
    pub fn placeholder(mut self, text: impl IntoTextSource) -> Self {
        self.placeholder = text.into_text_source();
        self.placeholder_key = None;
        self
    }

    /// Sets placeholder text that follows the tree's active locale.
    pub fn localized_placeholder(mut self, message: Message) -> Self {
        self.placeholder_key = Some(message);
        self
    }

    pub fn font_size(mut self, size: impl Into<f64>) -> Self {
        let size = size.into();
        self.font_size = size;
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive();
        self.hug_width()
    }

    pub fn clearable(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.clearable = enabled.into_reactive();
        self
    }
}

struct TextBoxWidget {
    editor: SingleLineEditor,
    placeholder_source: TextSource,
    placeholder: String,
    placeholder_key: Option<Message>,
    width_prop: ReactiveProp<f64>,
    width: f64,
    clearable_prop: ReactiveProp<bool>,
    clearable: bool,
    layout_changed: bool,
}

impl TextBox {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for TextBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let placeholder = match self.placeholder_key {
                Some(key) => tree.localization().message(key).to_owned(),
                None => String::new(),
            };
            std::mem::take(&mut self.options).insert(
                tree,
                self.text.clone(),
                TextBoxWidget {
                    editor: SingleLineEditor::new(self.text, self.font_size, self.padding),
                    placeholder_source: self.placeholder,
                    placeholder,
                    placeholder_key: self.placeholder_key,
                    width_prop: self.width,
                    width: 240.0,
                    clearable_prop: self.clearable,
                    clearable: false,
                    layout_changed: false,
                },
            )
        };
        modifiers.apply(tree, id)
    }
}

const CLEAR_BUTTON_WIDTH: f64 = 24.0;

impl TextBoxWidget {
    fn clear_button_width(&self) -> f64 {
        if self.clearable && !self.editor.cached_text().is_empty() {
            CLEAR_BUTTON_WIDTH
        } else {
            0.0
        }
    }
}

impl Widget for TextBoxWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(key) = self.placeholder_key {
            localization.message(key).clone_into(&mut self.placeholder);
        }
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Text)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (text_changed, mut deps) = self.editor.update_reactive();
        let mut changed = text_changed;
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let mut any = false;
            if self.placeholder_key.is_none() {
                let next_ph = self.placeholder_source.eval();
                if next_ph != self.placeholder {
                    self.placeholder = next_ph;
                    any = true;
                }
            }
            let width_changed = self.width_prop.update(&mut self.width);
            let clear_changed = self.clearable_prop.update(&mut self.clearable);
            self.layout_changed = text_changed || width_changed;
            any || width_changed || clear_changed
        });
        deps.extend(pdeps);
        changed |= prop_changed;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let font_size = self.editor.font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let h = (self.editor.line_height + self.editor.padding.y_value())
            .max(f64::from(cx.theme().input.height));
        Size::new(w, h)
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.editor.right_reserve = self.clear_button_width();
        self.editor.arrange(bounds);
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        Some(self.editor.caret_rect(bounds))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let box_rect = bounds;
        self.editor.paint(cx, box_rect, state, &self.placeholder);
        if self.clear_button_width() > 0.0 {
            let c = Point::new(box_rect.x1 - 14.0, box_rect.center().y);
            crate::icons::draw_close_x(cx, c, 4.0, cx.theme().colors.muted);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let box_rect = bounds;
        self.editor.right_reserve = self.clear_button_width();
        if self.clear_button_width() > 0.0
            && let Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } = *event
            && pos.x >= box_rect.x1 - CLEAR_BUTTON_WIDTH
            && pos.y <= box_rect.y1
        {
            let outcome = self.editor.buf.replace_all("");
            return self.editor.finish(cx, box_rect, outcome);
        }
        self.editor.handle_event(cx, event, box_rect, state)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
        bounds: Rect,
        state: NodeFlags,
    ) {
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::SetValue
            && let Some(sagui_core::accesskit::ActionData::Value(val)) = &req.data
        {
            let outcome = self.editor.buf.replace_all(val);
            self.editor.finish(cx, bounds, outcome);
        }
    }
}
