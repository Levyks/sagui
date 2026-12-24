//! The failed state of a dropdown. Its button is painted here and takes no focus: focus leaving the
//! field would close the dropdown before the click lands.

use crate::status::Retry;
use sagui_core::{
    event::{Event, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::NodeId,
    localization::{Localization, Message},
    render::PaintCx,
    tree::{AnyView, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};

pub(crate) fn view(message: String, retry: Retry) -> AnyView {
    Failed {
        message,
        retry,
        text: String::new(),
        size: Size::ZERO,
        line: Size::ZERO,
        button: Rect::ZERO,
    }
    .boxed()
}

/// A message above its button, painted by one widget.
struct Failed {
    message: String,
    retry: Retry,
    /// "Retry".
    text: String,
    /// Of the button's text and of the message.
    size: Size,
    line: Size,
    button: Rect,
}

impl View for Failed {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Failed {
    fn localization_changed(&mut self, localization: &Localization) {
        localization
            .message(Message::Retry)
            .clone_into(&mut self.text);
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let size = f64::from(theme.typography.body.size);
        self.size = cx.measure_text(&self.text, size);
        self.line = cx.measure_text(&self.message, size);
        let button = self.size.width + 2. * f64::from(theme.button.padding_x);
        let gap = f64::from(theme.metrics.gap_label);
        constraints.constrain(Size::new(
            self.line.width.max(button) + 2. * gap,
            self.line.height + f64::from(theme.button.height) + 3. * gap,
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let gap = f64::from(theme.metrics.gap_label);
        let half = self.size.width * 0.5 + f64::from(theme.button.padding_x);
        let top = bounds.y0 + 2. * gap + self.line.height;
        self.button = Rect::new(
            bounds.center().x - half,
            top,
            bounds.center().x + half,
            top + f64::from(theme.button.height),
        );
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let size = f64::from(theme.typography.body.size);
        let gap = f64::from(theme.metrics.gap_label);
        let at = Point::new(bounds.center().x - self.line.width * 0.5, bounds.y0 + gap);
        cx.draw_text(self.message.clone(), at, size, theme.colors.muted);
        let shape = crate::chrome::rounded(self.button, theme.button.radius);
        if state.contains(NodeFlags::HOVERED) {
            cx.fill_rounded_rect(shape, theme.colors.hover);
        }
        cx.stroke_rounded_rect(shape, theme.colors.hairline, 1.);
        let at = Point::new(
            self.button.center().x - self.size.width * 0.5,
            self.button.center().y - self.size.height * 0.5,
        );
        cx.draw_text(self.text.clone(), at, size, theme.colors.text);
    }

    fn event(&mut self, _: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *event
            && self.button.contains(pos)
        {
            (self.retry)();
            return Propagation::Stop;
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::Status);
        node.set_label(self.message.clone());
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Button);
        node.set_label(self.text.clone());
        node.add_action(Action::Click);
        vec![sagui_core::tree::SemanticChild::new(
            "retry",
            self.button,
            node,
        )]
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(&mut self, _: &mut Cx<'_>, _: &str, action: sagui_core::accesskit::Action) {
        if action == sagui_core::accesskit::Action::Click {
            (self.retry)();
        }
    }
}
