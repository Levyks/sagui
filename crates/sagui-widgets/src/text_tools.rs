//! The bar a finger gets next to selected text.

use crate::button::{Button, localized_button};
use crate::chrome;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::localization::Message;
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Align, Cx, NodeFlags, PopupFocus, Side, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;

pub(crate) type Tool = (Message, BoxFn<dyn Fn(&mut Cx<'_>)>);

/// Below the text the handles need this much.
const HANDLES: f64 = 26.0;

/// Opens the bar over `area`, or under it and its handles.
pub(crate) fn open(cx: &mut Cx<'_>, area: Rect, tools: Vec<Tool>) {
    if tools.is_empty() {
        return;
    }
    // Room for the handles below. Above, the gap does.
    let anchor = Rect::new(area.x0, area.y0, area.x1, area.y1 + HANDLES);
    cx.popup(Bar { tools })
        .anchor(anchor)
        .side(Side::Top)
        .align(Align::Center)
        .gap(8.0)
        .focus(PopupFocus::KeepOwner)
        .press_through()
        .beside_own()
        .open();
}

struct Bar {
    tools: Vec<Tool>,
}

impl View for Bar {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let buttons: SmallVec<[NodeId; 8]> = self
            .tools
            .into_iter()
            .map(|(message, run)| {
                let button: Button = localized_button(message).quiet();
                button
                    .on_click_with(move |cx| {
                        cx.close_popup();
                        run(cx);
                    })
                    .build(tree)
            })
            .collect();
        tree.insert_widget(BarWidget, buttons)
    }
}

struct BarWidget;

impl BarWidget {
    fn pad(cx: &TreeLayoutCx<'_>) -> Insets {
        Insets::uniform(f64::from(cx.theme().floating.padding))
    }
}

impl Widget for BarWidget {
    fn debug_name(&self) -> &'static str {
        "text_tools"
    }

    // The text keeps the focus, and with it the keyboard.
    fn keeps_focus_on_press(&self, _: Point, _: Rect) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let pad = Self::pad(cx);
        let mut size = Size::ZERO;
        for &child in children {
            let own = cx.measure_child(child, BoxConstraints::loose(constraints.max));
            size.width += own.width;
            size.height = size.height.max(own.height);
        }
        Size::new(size.width + pad.x_value(), size.height + pad.y_value())
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let inner = bounds - Self::pad(cx);
        let mut x = inner.x0;
        for &child in children {
            let width = cx
                .measure_child(child, BoxConstraints::loose(inner.size()))
                .width;
            // In a window too narrow for all of them the last ones are cut.
            let end = (x + width).min(inner.x1);
            cx.arrange_child(child, Rect::new(x, inner.y0, end.max(x), inner.y1));
            x = end;
        }
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(chrome::SHADOW, chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        chrome::floating(cx, bounds);
    }
}
