use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct WindowDragArea {
    modifiers: sagui_core::tree::Modifiers,
    child: sagui_core::tree::AnyView,
    double_click_maximize: bool,
}

/// Makes any view act as a native OS window drag region (and double-click to maximize/restore).
///
/// Interactive child controls inside `child` (such as buttons, menus, tabs, or text inputs)
/// still receive pointer events normally without triggering a window drag.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn window_drag_area<C: View>(child: C) -> WindowDragArea {
    WindowDragArea {
        modifiers: Default::default(),
        child: child.into_child(),
        double_click_maximize: true,
    }
}

impl WindowDragArea {
    pub fn double_click_maximize(mut self, enabled: bool) -> Self {
        self.double_click_maximize = enabled;
        self
    }
}

struct WindowDragAreaWidget {
    double_click_maximize: bool,
}

impl WindowDragArea {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for WindowDragArea {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(
                WindowDragAreaWidget {
                    double_click_maximize: self.double_click_maximize,
                },
                smallvec![child_id],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for WindowDragAreaWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn claims_touch_drag(&self, _pos: Point, _dx: f64, _dy: f64, _bounds: Rect) -> bool {
        true
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            button: MouseButton::Left,
            click_count,
            ..
        } = *event
        {
            if self.double_click_maximize && click_count == 2 {
                cx.toggle_maximize_window();
            } else {
                cx.drag_window();
            }
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}
