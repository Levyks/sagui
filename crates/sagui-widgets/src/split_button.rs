//! `DropDownButton` and `SplitButton` controls with attached `PopupMenu` overlays.

use crate::menu::{MenuItem, popup_menu};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

// ---------------------------------------------------------------------------
// DropDownButton
// ---------------------------------------------------------------------------

pub struct DropDownButton {
    label: String,
    items: Vec<MenuItem>,
    out_id: Option<*mut NodeId>,
}

/// Button with a trailing chevron that opens a `PopupMenu` below it on click.
pub fn drop_down_button(label: impl Into<String>, items: Vec<MenuItem>) -> DropDownButton {
    DropDownButton {
        label: label.into(),
        items,
        out_id: None,
    }
}

impl DropDownButton {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct DropDownButtonWidget {
    label: String,
    items: Vec<MenuItem>,
    text_size: Size,
}

impl View for DropDownButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            DropDownButtonWidget {
                label: self.label,
                items: self.items,
                text_size: Size::ZERO,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for DropDownButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.label, 14.0);
        Size::new(self.text_size.width + 38.0, self.text_size.height + 14.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        let bg = if state.contains(NodeFlags::PRESSED) {
            theme.border
        } else if state.contains(NodeFlags::HOVERED) {
            theme.surface_alt_bg
        } else {
            theme.surface_bg
        };
        cx.fill_rounded_rect(rr, bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + 12.0, ty),
            14.0,
            theme.text,
        );
        // Crisp vector down-chevron (no font-glyph dependency)
        let cx_mid = bounds.x1 - 14.0;
        let cy_mid = bounds.y0 + bounds.height() * 0.5;
        cx.draw_line(
            Point::new(cx_mid - 3.5, cy_mid - 1.5),
            Point::new(cx_mid, cy_mid + 2.0),
            theme.muted_text,
            1.6,
        );
        cx.draw_line(
            Point::new(cx_mid, cy_mid + 2.0),
            Point::new(cx_mid + 3.5, cy_mid - 1.5),
            theme.muted_text,
            1.6,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                cx.open_popup(
                    Point::new(bounds.x0, bounds.y1 + 2.0),
                    popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                );
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                cx.open_popup(
                    Point::new(bounds.x0, bounds.y1 + 2.0),
                    popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                );
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}

// ---------------------------------------------------------------------------
// SplitButton
// ---------------------------------------------------------------------------

pub struct SplitButton {
    label: String,
    on_click: Option<Box<dyn FnMut(&mut Cx<'_>)>>,
    items: Vec<MenuItem>,
    out_id: Option<*mut NodeId>,
}

/// Primary action button paired with a separate dropdown chevron segment.
pub fn split_button(
    label: impl Into<String>,
    on_click: impl FnMut(&mut Cx<'_>) + 'static,
    items: Vec<MenuItem>,
) -> SplitButton {
    SplitButton {
        label: label.into(),
        on_click: Some(Box::new(on_click)),
        items,
        out_id: None,
    }
}

impl SplitButton {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct SplitButtonWidget {
    label: String,
    on_click: Option<Box<dyn FnMut(&mut Cx<'_>)>>,
    items: Vec<MenuItem>,
    text_size: Size,
    hover_arrow: bool,
}

impl View for SplitButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            SplitButtonWidget {
                label: self.label,
                on_click: self.on_click,
                items: self.items,
                text_size: Size::ZERO,
                hover_arrow: false,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl SplitButtonWidget {
    const ARROW_W: f64 = 28.0;

    fn divider_x(bounds: Rect) -> f64 {
        (bounds.x1 - Self::ARROW_W).max(bounds.x0)
    }
}

impl Widget for SplitButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.label, 14.0);
        Size::new(
            self.text_size.width + 24.0 + Self::ARROW_W,
            self.text_size.height + 14.0,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        let bg = if state.contains(NodeFlags::HOVERED) {
            theme.surface_alt_bg
        } else {
            theme.surface_bg
        };
        cx.fill_rounded_rect(rr, bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        let div_x = Self::divider_x(bounds);
        cx.draw_line(
            Point::new(div_x, bounds.y0 + 4.0),
            Point::new(div_x, bounds.y1 - 4.0),
            theme.border,
            1.0,
        );

        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + 12.0, ty),
            14.0,
            theme.text,
        );
        let arrow_col = if self.hover_arrow {
            theme.accent
        } else {
            theme.muted_text
        };
        let cx_mid = div_x + Self::ARROW_W * 0.5;
        let cy_mid = bounds.y0 + bounds.height() * 0.5;
        cx.draw_line(
            Point::new(cx_mid - 3.5, cy_mid - 1.5),
            Point::new(cx_mid, cy_mid + 2.0),
            arrow_col,
            1.6,
        );
        cx.draw_line(
            Point::new(cx_mid, cy_mid + 2.0),
            Point::new(cx_mid + 3.5, cy_mid - 1.5),
            arrow_col,
            1.6,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { pos, .. } => {
                let over_arrow = pos.x >= Self::divider_x(bounds);
                if over_arrow != self.hover_arrow {
                    self.hover_arrow = over_arrow;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hover_arrow {
                    self.hover_arrow = false;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                if pos.x >= Self::divider_x(bounds) {
                    cx.open_popup(
                        Point::new(bounds.x0, bounds.y1 + 2.0),
                        popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                    );
                } else if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
