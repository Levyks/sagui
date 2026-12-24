//! Masked password input control (`PasswordBox`) with clickable Show/Hide toggle.

use crate::label::{IntoTextSource, TextSource};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use crate::text_edit::{Outcome, SingleLineEditor};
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

pub struct PasswordBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    text: Binding<String>,
    placeholder: TextSource,
    font_size: f64,
    width: ReactiveProp<f64>,
    padding: Insets,
    mask_char: char,
}

/// Creates a masked single-line `PasswordBox` with a built-in Show/Hide toggle button.
pub fn password_box(text: impl Bind<String>) -> PasswordBox {
    PasswordBox {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        text: text.bind(),
        placeholder: "".into_text_source(),
        font_size: CONTROL_FONT_SIZE,
        width: 240.0.into_reactive(),
        padding: Insets::new(10.0, CONTROL_PADDING_Y, 10.0, CONTROL_PADDING_Y),
        mask_char: '•',
    }
}

impl PasswordBox {
    crate::form::input_methods!(String);
    crate::form::string_methods!();
    pub fn placeholder(mut self, text: impl IntoTextSource) -> Self {
        self.placeholder = text.into_text_source();
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive();
        self.hug_width()
    }

    pub fn mask_char(mut self, ch: char) -> Self {
        self.mask_char = ch;
        self
    }
}

struct PasswordBoxWidget {
    locale: Localization,
    editor: SingleLineEditor,
    placeholder_source: TextSource,
    placeholder: String,
    width_prop: ReactiveProp<f64>,
    width: f64,
    layout_changed: bool,
    mask_char: char,
    revealed: bool,
    redact: bool,
    toggle_hovered: bool,
    toggle_width: f64,
}

impl PasswordBox {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for PasswordBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let mut editor = SingleLineEditor::new(self.text.clone(), self.font_size, self.padding);
            editor.mask = Some(self.mask_char);
            std::mem::take(&mut self.options).insert(
                tree,
                self.text.clone(),
                PasswordBoxWidget {
                    locale: tree.localization().clone(),
                    editor,
                    placeholder_source: self.placeholder,
                    placeholder: String::new(),
                    width_prop: self.width,
                    width: 240.0,
                    layout_changed: false,
                    mask_char: self.mask_char,
                    revealed: false,
                    redact: false,
                    toggle_hovered: false,
                    toggle_width: 44.0,
                },
            )
        };
        modifiers.apply(tree, id)
    }
}

impl PasswordBoxWidget {
    const TOGGLE_FONT_SIZE: f64 = 11.5;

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
    fn set_sensitive_redaction(&mut self, enabled: bool) {
        self.redact = enabled;
        self.editor.mask = (self.redact || !self.revealed).then_some(self.mask_char);
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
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

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (text_changed, mut deps) = self.editor.update_reactive();
        let mut changed = text_changed;
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let next_ph = self.placeholder_source.eval();
            let ph_changed = next_ph != self.placeholder;
            self.placeholder = next_ph;
            let width_changed = self.width_prop.update(&mut self.width);
            self.layout_changed = text_changed || width_changed;
            ph_changed || width_changed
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
        self.toggle_width = [Message::PasswordShow, Message::PasswordHide]
            .into_iter()
            .map(|key| {
                cx.measure_text(self.locale.message(key), Self::TOGGLE_FONT_SIZE)
                    .width
                    + 12.0
            })
            .fold(44.0, f64::max);
        let w = self.width.min(constraints.max.width);
        let h = (self.editor.line_height + self.editor.padding.y_value())
            .max(f64::from(cx.theme().input.height));
        Size::new(w, h)
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.editor.right_reserve = self.toggle_width;
        self.editor.arrange(bounds);
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.toggle_hovered {
            CursorType::Pointer
        } else {
            CursorType::Text
        })
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        Some(self.editor.caret_rect(bounds))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.editor.paint(cx, bounds, state, &self.placeholder);

        let toggle = self.toggle_rect(bounds);
        let key = if self.revealed {
            Message::PasswordHide
        } else {
            Message::PasswordShow
        };
        let lbl = self.locale.message(key);
        let lbl_size = Self::TOGGLE_FONT_SIZE;
        let ly = bounds.y0 + (bounds.height() - lbl_size * 1.2) * 0.5;
        cx.draw_text(
            lbl,
            Point::new(toggle.x0 + 6.0, ly),
            lbl_size,
            cx.theme().colors.accent,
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
            && self.toggle_rect(bounds).contains(*pos)
        {
            self.revealed = !self.revealed;
            self.editor.mask = (self.redact || !self.revealed).then_some(self.mask_char);
            return self.editor.finish(cx, bounds, Outcome::Edited);
        }
        if let Event::PointerMove { pos, .. } = event {
            self.toggle_hovered = self.toggle_rect(bounds).contains(*pos);
        }
        self.editor.handle_event(cx, event, bounds, state)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::PasswordInput);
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
