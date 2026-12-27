//! Absolute-positioning `Canvas` layout panel (equivalent to MewUI/WPF `Panels/Canvas`).
//!
//! Children specify coordinates relative to the canvas bounds using [`CanvasExt`] methods
//! (`.canvas_pos(x, y)`, `.canvas_left(x)`, `.canvas_top(y)`, `.canvas_right(r)`, `.canvas_bottom(b)`).

use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, Default)]
pub struct CanvasSlot {
    pub left: Option<f64>,
    pub top: Option<f64>,
    pub right: Option<f64>,
    pub bottom: Option<f64>,
}

/// Child entry inside a [`Canvas`] panel with optional attached edge offsets.
pub struct CanvasItem {
    slot: CanvasSlot,
    builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

impl CanvasItem {
    #[inline(never)]
    pub fn left(mut self, x: f64) -> Self {
        self.slot.left = Some(x);
        self
    }

    #[inline(never)]
    pub fn top(mut self, y: f64) -> Self {
        self.slot.top = Some(y);
        self
    }

    #[inline(never)]
    pub fn right(mut self, r: f64) -> Self {
        self.slot.right = Some(r);
        self
    }

    #[inline(never)]
    pub fn bottom(mut self, b: f64) -> Self {
        self.slot.bottom = Some(b);
        self
    }
}

/// Extension trait to position any [`View`] inside a [`Canvas`] layout panel.
pub trait CanvasExt: View + Sized + 'static {
    fn canvas_pos(self, left: f64, top: f64) -> CanvasItem {
        CanvasItem {
            slot: CanvasSlot {
                left: Some(left),
                top: Some(top),
                right: None,
                bottom: None,
            },
            builder: Box::new(move |tree| self.build(tree)),
        }
    }

    fn canvas_left(self, left: f64) -> CanvasItem {
        CanvasItem {
            slot: CanvasSlot {
                left: Some(left),
                ..Default::default()
            },
            builder: Box::new(move |tree| self.build(tree)),
        }
    }

    fn canvas_top(self, top: f64) -> CanvasItem {
        CanvasItem {
            slot: CanvasSlot {
                top: Some(top),
                ..Default::default()
            },
            builder: Box::new(move |tree| self.build(tree)),
        }
    }

    fn canvas_right(self, right: f64) -> CanvasItem {
        CanvasItem {
            slot: CanvasSlot {
                right: Some(right),
                ..Default::default()
            },
            builder: Box::new(move |tree| self.build(tree)),
        }
    }

    fn canvas_bottom(self, bottom: f64) -> CanvasItem {
        CanvasItem {
            slot: CanvasSlot {
                bottom: Some(bottom),
                ..Default::default()
            },
            builder: Box::new(move |tree| self.build(tree)),
        }
    }
}

impl<V: View + Sized + 'static> CanvasExt for V {}

/// Absolute-positioning layout panel.
pub struct Canvas {
    modifiers: sagui_core::tree::Modifiers,
    items: Vec<CanvasItem>,
    width: Option<f64>,
    height: Option<f64>,
    clip_children: bool,
}

/// Creates an absolute-positioning [`Canvas`] layout panel.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn canvas(items: Vec<CanvasItem>) -> Canvas {
    Canvas {
        modifiers: Default::default(),
        items,
        width: None,
        height: None,
        clip_children: false,
    }
}

impl Canvas {
    #[inline(never)]
    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.width = Some(width.max(0.0));
        self.height = Some(height.max(0.0));
        self
    }

    #[inline(never)]
    pub fn clip_children(mut self, clip: bool) -> Self {
        self.clip_children = clip;
        self
    }
}

struct CanvasWidget {
    slots: SmallVec<[CanvasSlot; 8]>,
    measured_sizes: SmallVec<[Size; 8]>,
    width: Option<f64>,
    height: Option<f64>,
    clip_children: bool,
}

impl Canvas {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for Canvas {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let mut children = SmallVec::new();
            let mut slots = SmallVec::new();
            for item in self.items {
                slots.push(item.slot);
                children.push((item.builder)(tree));
            }
            tree.insert_widget(
                CanvasWidget {
                    slots,
                    measured_sizes: SmallVec::new(),
                    width: self.width,
                    height: self.height,
                    clip_children: self.clip_children,
                },
                children,
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for CanvasWidget {
    fn child_clip(&self, bounds: Rect, _child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        self.clip_children
            .then_some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.measured_sizes.clear();
        let loose = BoxConstraints::loose(Size::new(f64::INFINITY, f64::INFINITY));
        let mut max_w = 0.0_f64;
        let mut max_h = 0.0_f64;
        for (idx, &child) in children.iter().enumerate() {
            let sz = cx.measure_child(child, loose);
            self.measured_sizes.push(sz);
            let slot = self.slots.get(idx).copied().unwrap_or_default();
            let right_edge = slot.left.unwrap_or(0.0) + sz.width + slot.right.unwrap_or(0.0);
            let bottom_edge = slot.top.unwrap_or(0.0) + sz.height + slot.bottom.unwrap_or(0.0);
            max_w = max_w.max(right_edge);
            max_h = max_h.max(bottom_edge);
        }
        let w = self.width.unwrap_or(max_w);
        let h = self.height.unwrap_or(max_h);
        constraints.constrain(Size::new(w, h))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for (idx, &child) in children.iter().enumerate() {
            let slot = self.slots.get(idx).copied().unwrap_or_default();
            let sz = self.measured_sizes.get(idx).copied().unwrap_or(Size::ZERO);
            let (x, w) = match (slot.left, slot.right) {
                (Some(l), Some(r)) => (bounds.x0 + l, (bounds.width() - l - r).max(0.0)),
                (Some(l), None) => (bounds.x0 + l, sz.width),
                (None, Some(r)) => (bounds.x1 - r - sz.width, sz.width),
                (None, None) => (bounds.x0, sz.width),
            };
            let (y, h) = match (slot.top, slot.bottom) {
                (Some(t), Some(b)) => (bounds.y0 + t, (bounds.height() - t - b).max(0.0)),
                (Some(t), None) => (bounds.y0 + t, sz.height),
                (None, Some(b)) => (bounds.y1 - b - sz.height, sz.height),
                (None, None) => (bounds.y0, sz.height),
            };
            cx.arrange_child(
                child,
                Rect::from_origin_size(Point::new(x, y), Size::new(w, h)),
            );
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
