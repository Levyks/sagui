use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ProgressBar {
    value: RwSignal<f64>,
    max: f64,
    width: f64,
    height: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a reactive `ProgressBar` visualizing `value` out of `max` (defaults to `100.0`).
pub fn progress_bar(value: RwSignal<f64>) -> ProgressBar {
    ProgressBar {
        value,
        max: 100.0,
        width: 200.0,
        height: 10.0,
        out_id: None,
    }
}

impl ProgressBar {
    pub fn max(mut self, max: f64) -> Self {
        self.max = max.max(0.0001);
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ProgressBarWidget {
    value: RwSignal<f64>,
    cached_value: f64,
    max: f64,
    width: f64,
    height: f64,
}

impl View for ProgressBar {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ProgressBarWidget {
                value: self.value,
                cached_value: 0.0,
                max: self.max,
                width: self.width,
                height: self.height,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ProgressBarWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.value.get());
        let changed = (next - self.cached_value).abs() > f64::EPSILON;
        self.cached_value = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(self.width.min(constraints.max.width), self.height)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let radius = bounds.height() * 0.5;
        cx.fill_rounded_rect(
            RoundedRect::from_rect(bounds, radius),
            theme.scrollbar_track,
        );
        let ratio = (self.cached_value / self.max).clamp(0.0, 1.0);
        let fill_w = bounds.width() * ratio;
        if fill_w > 0.5 {
            let fill = Rect::from_origin_size(
                Point::new(bounds.x0, bounds.y0),
                Size::new(fill_w, bounds.height()),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(fill, radius), theme.accent);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node =
            sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ProgressIndicator);
        node.set_numeric_value(self.cached_value);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(self.max);
        Some(node)
    }
}
