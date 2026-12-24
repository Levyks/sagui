//! The failed state of a dropdown. Its button takes no focus: focus leaving the
//! field would close the dropdown before the click lands.

use crate::status::Retry;
use sagui_core::{
    event::{Event, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::NodeId,
    localization::{Localization, Message},
    render::PaintCx,
    style::Alignment,
    tree::{AnyView, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};

pub(crate) fn view(message: String, retry: Retry) -> AnyView {
    crate::vstack((crate::label(message), Again(retry)))
        .align(Alignment::Center)
        .boxed()
}

struct Again(Retry);

impl View for Again {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            Button {
                retry: self.0,
                text: String::new(),
                size: Size::ZERO,
            },
            Default::default(),
        )
    }
}

struct Button {
    retry: Retry,
    text: String,
    /// Of the painted text.
    size: Size,
}

impl Widget for Button {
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
        self.size = cx.measure_text(&self.text, f64::from(theme.typography.body.size));
        let width = self.size.width + 2. * f64::from(theme.button.padding_x);
        constraints.constrain(Size::new(width, f64::from(theme.button.height)))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let shape = crate::chrome::rounded(bounds, theme.button.radius);
        if state.contains(NodeFlags::HOVERED) {
            cx.fill_rounded_rect(shape, theme.colors.hover);
        }
        cx.stroke_rounded_rect(shape, theme.colors.hairline, 1.);
        let at = Point::new(
            bounds.center().x - self.size.width * 0.5,
            bounds.center().y - self.size.height * 0.5,
        );
        cx.draw_text(
            self.text.clone(),
            at,
            f64::from(theme.typography.body.size),
            theme.colors.text,
        );
    }

    fn event(&mut self, _: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if let Event::PointerDown {
            button: MouseButton::Left,
            ..
        } = event
        {
            (self.retry)();
            return Propagation::Stop;
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Button);
        node.set_label(self.text.clone());
        node.add_action(Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            (self.retry)();
        }
    }
}
