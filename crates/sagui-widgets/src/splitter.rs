use crate::stack::Orientation;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct Splitter<A, B> {
    orientation: Orientation,
    ratio: RwSignal<f64>,
    min_ratio: f64,
    max_ratio: f64,
    bar_thickness: f64,
    first: A,
    second: B,
    out_id: Option<*mut NodeId>,
}

/// Creates a horizontally split container (`first` on left, `second` on right) with a draggable divider.
pub fn hsplitter<A: View, B: View>(ratio: RwSignal<f64>, first: A, second: B) -> Splitter<A, B> {
    Splitter {
        orientation: Orientation::Horizontal,
        ratio,
        min_ratio: 0.15,
        max_ratio: 0.85,
        bar_thickness: 6.0,
        first,
        second,
        out_id: None,
    }
}

/// Creates a vertically split container (`first` on top, `second` on bottom) with a draggable divider.
pub fn vsplitter<A: View, B: View>(ratio: RwSignal<f64>, first: A, second: B) -> Splitter<A, B> {
    Splitter {
        orientation: Orientation::Vertical,
        ratio,
        min_ratio: 0.15,
        max_ratio: 0.85,
        bar_thickness: 6.0,
        first,
        second,
        out_id: None,
    }
}

impl<A, B> Splitter<A, B> {
    pub fn clamp(mut self, min_ratio: f64, max_ratio: f64) -> Self {
        self.min_ratio = min_ratio.clamp(0.05, 0.95);
        self.max_ratio = max_ratio.clamp(self.min_ratio, 0.95);
        self
    }

    pub fn bar_thickness(mut self, px: f64) -> Self {
        self.bar_thickness = px.max(2.0);
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct SplitterWidget {
    orientation: Orientation,
    ratio: RwSignal<f64>,
    cached_ratio: f64,
    min_ratio: f64,
    max_ratio: f64,
    bar_thickness: f64,
    dragging: bool,
    hovered_bar: bool,
}

impl<A: View, B: View> View for Splitter<A, B> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let a = self.first.build(tree);
        let b = self.second.build(tree);
        let id = tree.insert_widget(
            SplitterWidget {
                orientation: self.orientation,
                ratio: self.ratio,
                cached_ratio: 0.5,
                min_ratio: self.min_ratio,
                max_ratio: self.max_ratio,
                bar_thickness: self.bar_thickness,
                dragging: false,
                hovered_bar: false,
            },
            smallvec![a, b],
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl SplitterWidget {
    fn split_rects(&self, bounds: Rect) -> (Rect, Rect, Rect) {
        let t = self.cached_ratio.clamp(self.min_ratio, self.max_ratio);
        match self.orientation {
            Orientation::Horizontal => {
                let avail = (bounds.width() - self.bar_thickness).max(0.0);
                let first_w = avail * t;
                let second_w = avail - first_w;
                let r1 = Rect::from_origin_size(bounds.origin(), Size::new(first_w, bounds.height()));
                let bar = Rect::from_origin_size(
                    Point::new(bounds.x0 + first_w, bounds.y0),
                    Size::new(self.bar_thickness, bounds.height()),
                );
                let r2 = Rect::from_origin_size(
                    Point::new(bar.x1, bounds.y0),
                    Size::new(second_w, bounds.height()),
                );
                (r1, bar, r2)
            }
            Orientation::Vertical => {
                let avail = (bounds.height() - self.bar_thickness).max(0.0);
                let first_h = avail * t;
                let second_h = avail - first_h;
                let r1 = Rect::from_origin_size(bounds.origin(), Size::new(bounds.width(), first_h));
                let bar = Rect::from_origin_size(
                    Point::new(bounds.x0, bounds.y0 + first_h),
                    Size::new(bounds.width(), self.bar_thickness),
                );
                let r2 = Rect::from_origin_size(
                    Point::new(bounds.x0, bar.y1),
                    Size::new(bounds.width(), second_h),
                );
                (r1, bar, r2)
            }
        }
    }

    fn update_ratio_from_pos(&mut self, pos: Point, bounds: Rect) {
        let next = match self.orientation {
            Orientation::Horizontal => {
                let avail = (bounds.width() - self.bar_thickness).max(1.0);
                (pos.x - bounds.x0 - self.bar_thickness * 0.5) / avail
            }
            Orientation::Vertical => {
                let avail = (bounds.height() - self.bar_thickness).max(1.0);
                (pos.y - bounds.y0 - self.bar_thickness * 0.5) / avail
            }
        };
        let clamped = next.clamp(self.min_ratio, self.max_ratio);
        self.ratio.set(clamped);
    }
}

impl Widget for SplitterWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) =
            reactive::track_reads(|| self.ratio.get().clamp(self.min_ratio, self.max_ratio));
        let changed = (next - self.cached_ratio).abs() > f64::EPSILON;
        self.cached_ratio = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let w = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            400.0
        };
        let h = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            240.0
        };
        let (r1, _, r2) = self.split_rects(Rect::from_origin_size(Point::ORIGIN, Size::new(w, h)));
        if let Some(&a) = children.first() {
            let _ = cx.measure_child(a, BoxConstraints::tight(r1.size()));
        }
        if let Some(&b) = children.get(1) {
            let _ = cx.measure_child(b, BoxConstraints::tight(r2.size()));
        }
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let (r1, _, r2) = self.split_rects(bounds);
        if let Some(&a) = children.first() {
            cx.arrange_child(a, r1);
        }
        if let Some(&b) = children.get(1) {
            cx.arrange_child(b, r2);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let (_, bar, _) = self.split_rects(bounds);
        let color = if self.dragging {
            theme.accent
        } else if self.hovered_bar {
            theme.muted_text
        } else {
            theme.border
        };
        cx.fill_rect(bar, color);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let (_, bar, _) = self.split_rects(bounds);
        match *event {
            Event::PointerLeave => {
                if self.hovered_bar {
                    self.hovered_bar = false;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                if self.dragging && state.contains(NodeFlags::PRESSED) {
                    self.update_ratio_from_pos(pos, bounds);
                    cx.request_layout();
                    return Propagation::Stop;
                }
                let hov = bar.contains(pos);
                if hov != self.hovered_bar {
                    self.hovered_bar = hov;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bar.contains(pos) => {
                self.dragging = true;
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                self.dragging = false;
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
