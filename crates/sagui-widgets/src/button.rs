use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct Button {
    text: String,
    font_size: f64,
    padding: Insets,
    corner_radius: f64,
    disabled: bool,
    on_click: Option<Box<dyn FnMut(&mut Cx<'_>) + 'static>>,
    out_id: Option<*mut NodeId>,
}

/// Creates a focusable, clickable `Button` (activates via left-click, Enter, or Space).
pub fn button(text: impl Into<String>) -> Button {
    Button {
        text: text.into(),
        font_size: 15.0,
        padding: Insets::new(16.0, 9.0, 16.0, 9.0),
        corner_radius: 6.0,
        disabled: false,
        on_click: None,
        out_id: None,
    }
}

impl Button {
    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn padding(mut self, padding: impl Into<Insets>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = radius;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, handler: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Captures the created `NodeId` when built (handy for tests or imperative focus).
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ButtonWidget {
    text: String,
    font_size: f64,
    padding: Insets,
    corner_radius: f64,
    disabled: bool,
    text_size: Size,
    on_click: Option<Box<dyn FnMut(&mut Cx<'_>) + 'static>>,
}

impl View for Button {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ButtonWidget {
                text: self.text,
                font_size: self.font_size,
                padding: self.padding,
                corner_radius: self.corner_radius,
                disabled: self.disabled,
                text_size: Size::ZERO,
                on_click: self.on_click,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            // SAFETY: `capture_id` borrows `&mut NodeId` only for the synchronous `build` call.
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        if self.disabled {
            NodeFlags::FOCUSABLE | NodeFlags::DISABLED
        } else {
            NodeFlags::FOCUSABLE
        }
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.text, self.font_size);
        Size::new(
            self.text_size.width + self.padding.x_value(),
            self.text_size.height + self.padding.y_value(),
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let bg = if state.contains(NodeFlags::DISABLED) {
            theme.muted_text
        } else if state.contains(NodeFlags::PRESSED) {
            theme.accent_pressed
        } else if state.contains(NodeFlags::HOVERED) {
            theme.accent_hover
        } else {
            theme.accent
        };

        let rounded = RoundedRect::from_rect(bounds, self.corner_radius);
        cx.fill_rounded_rect(rounded, bg);
        cx.stroke_rounded_rect(rounded, theme.accent_pressed, 1.0);

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let focus_rect = RoundedRect::from_rect(bounds.inflate(2.0, 2.0), self.corner_radius + 2.0);
            cx.stroke_rounded_rect(focus_rect, theme.focus_ring, 2.0);
        }

        let text_x = bounds.x0 + (bounds.width() - self.text_size.width).max(0.0) * 0.5;
        let text_y = bounds.y0 + (bounds.height() - self.text_size.height).max(0.0) * 0.5;
        cx.draw_text(
            self.text.clone(),
            Point::new(text_x, text_y),
            self.font_size,
            theme.accent_text,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                if let Some(handler) = &mut self.on_click {
                    handler(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(handler) = &mut self.on_click {
                    handler(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.text.clone());
        node.add_action(sagui_core::accesskit::Action::Click);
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
        if req.action == sagui_core::accesskit::Action::Click {
            if let Some(handler) = &mut self.on_click {
                handler(cx);
            }
            cx.request_paint();
        }
    }
}
