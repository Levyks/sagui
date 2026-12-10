use crate::label::{IntoTextSource, TextSource};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal, ValidationError};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;

pub struct TextBox {
    text: RwSignal<String>,
    placeholder: TextSource,
    placeholder_key: Option<Message>,
    font_size: f64,
    width: ReactiveProp<f64>,
    padding: Insets,
    clearable: ReactiveProp<bool>,
    validation_error: Option<ReactiveProp<Option<ValidationError>>>,
}

/// Creates a single-line editable `TextBox` with caret, selection, undo/redo, clear button,
/// validation error display, and clipboard support.
pub fn text_box(text: RwSignal<String>) -> TextBox {
    TextBox {
        text,
        placeholder: "".into_text_source(),
        placeholder_key: None,
        font_size: CONTROL_FONT_SIZE,
        width: 240.0.into_reactive(),
        padding: Insets::new(10.0, CONTROL_PADDING_Y, 10.0, CONTROL_PADDING_Y),
        clearable: false.into_reactive(),
        validation_error: None,
    }
}

impl TextBox {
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

    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive();
        self
    }

    pub fn clearable(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.clearable = enabled.into_reactive();
        self
    }

    pub fn validation_error(mut self, err: impl IntoReactive<Option<ValidationError>>) -> Self {
        self.validation_error = Some(err.into_reactive());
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
    validation_error: Option<ReactiveProp<Option<ValidationError>>>,
    cached_error: Option<ValidationError>,
    layout_changed: bool,
}

impl View for TextBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let placeholder = match self.placeholder_key {
            Some(key) => tree.localization().message(key).to_owned(),
            None => String::new(),
        };
        tree.insert_widget(
            TextBoxWidget {
                editor: SingleLineEditor::new(self.text, self.font_size, self.padding),
                placeholder_source: self.placeholder,
                placeholder,
                placeholder_key: self.placeholder_key,
                width_prop: self.width,
                width: 240.0,
                clearable_prop: self.clearable,
                clearable: false,
                validation_error: self.validation_error,
                cached_error: None,
                layout_changed: false,
            },
            SmallVec::new(),
        )
    }
}

impl Widget for TextBoxWidget {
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
        let (mut changed, mut deps) = self.editor.update_reactive();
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
            let mut err_layout = false;
            if let Some(err_sig) = &self.validation_error {
                let err = err_sig.eval();
                if err != self.cached_error {
                    err_layout = err.is_some() != self.cached_error.is_some();
                    self.cached_error = err;
                    any = true;
                }
            }
            self.layout_changed = width_changed || err_layout;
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
        let display = self.editor.cached_text().to_owned();
        self.editor
            .recompute_char_offsets(&display, |s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let extra_h = if self.cached_error.is_some() {
            18.0
        } else {
            0.0
        };
        let h = self.editor.line_height + self.editor.padding.y_value() + extra_h;
        Size::new(w, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let box_h = self.editor.line_height + self.editor.padding.y_value();
        let box_rect = Rect::from_origin_size(bounds.origin(), Size::new(bounds.width(), box_h));
        let right_pad = if self.clearable && !self.editor.cached_text().is_empty() {
            24.0
        } else {
            0.0
        };
        self.editor.paint(
            cx,
            box_rect,
            state,
            self.editor.cached_text(),
            &self.placeholder,
            right_pad,
        );
        if self.clearable && !self.editor.cached_text().is_empty() {
            let c = Point::new(box_rect.x1 - 14.0, box_rect.center().y);
            crate::icons::draw_close_x(cx, c, 4.0, cx.theme().muted_text);
        }
        if let Some(ref err) = self.cached_error {
            let red = Color::from_hex(0xEF4444);
            cx.stroke_rounded_rect(RoundedRect::from_rect(box_rect, 6.0), red, 1.5);
            cx.draw_text(
                err.message.clone(),
                Point::new(box_rect.x0 + 2.0, box_rect.y1 + 3.0),
                11.5,
                red,
            );
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if self.clearable && !self.editor.cached_text().is_empty() {
            if let Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } = *event
            {
                let box_h = self.editor.line_height + self.editor.padding.y_value();
                if pos.x >= bounds.x1 - 24.0 && pos.y <= bounds.y0 + box_h {
                    self.editor.set_full_text(String::new());
                    cx.request_layout();
                    return Propagation::Stop;
                }
            }
        }
        let display = self.editor.cached_text().to_owned();
        self.editor
            .handle_event(cx, event, bounds, state, &display, true)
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
