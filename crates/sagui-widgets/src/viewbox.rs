//! `Viewbox` container — scales its single child to fit available bounds according to [`Stretch`]
//! and [`StretchDirection`] (equivalent to MewUI's `Controls/Viewbox`).

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stretch {
    None,
    Fill,
    #[default]
    Uniform,
    UniformToFill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StretchDirection {
    UpOnly,
    DownOnly,
    #[default]
    Both,
}

impl IntoReactive<Stretch> for Stretch {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

impl IntoReactive<StretchDirection> for StretchDirection {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

pub struct Viewbox<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    stretch: ReactiveProp<Stretch>,
    direction: ReactiveProp<StretchDirection>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn viewbox<C: View>(child: C) -> Viewbox<C> {
    Viewbox {
        modifiers: Default::default(),
        child,
        stretch: ReactiveProp::Static(Stretch::Uniform),
        direction: ReactiveProp::Static(StretchDirection::Both),
    }
}

impl<C> Viewbox<C> {
    pub fn stretch(mut self, stretch: impl IntoReactive<Stretch>) -> Self {
        self.stretch = stretch.into_reactive();
        self
    }

    pub fn direction(mut self, direction: impl IntoReactive<StretchDirection>) -> Self {
        self.direction = direction.into_reactive();
        self
    }
}

struct ViewboxWidget {
    source_stretch: ReactiveProp<Stretch>,
    source_direction: ReactiveProp<StretchDirection>,
    stretch: Stretch,
    direction: StretchDirection,
    child_desired: Size,
}

impl<C: View> Viewbox<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for Viewbox<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(
                ViewboxWidget {
                    source_stretch: self.stretch,
                    source_direction: self.direction,
                    stretch: Stretch::Uniform,
                    direction: StretchDirection::Both,
                    child_desired: Size::ZERO,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ViewboxWidget {
    fn compute_scale(&self, available: Size, content: Size) -> (f64, f64) {
        if content.width <= 0.0 || content.height <= 0.0 {
            return (1.0, 1.0);
        }
        let sx = if available.width.is_finite() {
            available.width / content.width
        } else {
            1.0
        };
        let sy = if available.height.is_finite() {
            available.height / content.height
        } else {
            1.0
        };
        let (mut sx, mut sy) = match self.stretch {
            Stretch::None => (1.0, 1.0),
            Stretch::Fill => (sx, sy),
            Stretch::Uniform => {
                let s = sx.min(sy);
                (s, s)
            }
            Stretch::UniformToFill => {
                let s = sx.max(sy);
                (s, s)
            }
        };
        match self.direction {
            StretchDirection::UpOnly => {
                sx = sx.max(1.0);
                sy = sy.max(1.0);
            }
            StretchDirection::DownOnly => {
                sx = sx.min(1.0);
                sy = sy.min(1.0);
            }
            StretchDirection::Both => {}
        }
        (sx, sy)
    }
}

impl Widget for ViewboxWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_stretch.update(&mut self.stretch)
                | self.source_direction.update(&mut self.direction)
        })
    }

    fn child_clip(&self, bounds: Rect, _child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let Some(&child) = children.first() else {
            return Size::ZERO;
        };
        let desired = cx.measure_child(
            child,
            BoxConstraints::loose(Size::new(f64::INFINITY, f64::INFINITY)),
        );
        self.child_desired = desired;
        let (sx, sy) = self.compute_scale(constraints.max, desired);
        constraints.constrain(Size::new(desired.width * sx, desired.height * sy))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let Some(&child) = children.first() else {
            return;
        };
        let (sx, sy) = self.compute_scale(bounds.size(), self.child_desired);
        let w = self.child_desired.width * sx;
        let h = self.child_desired.height * sy;
        let x = bounds.x0 + (bounds.width() - w) * 0.5;
        let y = bounds.y0 + (bounds.height() - h) * 0.5;
        cx.arrange_child(
            child,
            Rect::from_origin_size(Point::new(x, y), Size::new(w, h)),
        );
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
