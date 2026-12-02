use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::time::Duration;

pub struct ProgressBar {
    value: RwSignal<f64>,
    max: f64,
    width: f64,
    height: f64,
    indeterminate: bool,
    indeterminate_signal: Option<RwSignal<bool>>,
    out_id: Option<*mut NodeId>,
}

/// Creates a reactive `ProgressBar` visualizing `value` out of `max` (defaults to `100.0`).
pub fn progress_bar(value: RwSignal<f64>) -> ProgressBar {
    ProgressBar {
        value,
        max: 100.0,
        width: 200.0,
        height: 10.0,
        indeterminate: false,
        indeterminate_signal: None,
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

    /// Enables or disables the animated indeterminate marquee state.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    /// Binds indeterminate mode to a reactive `RwSignal<bool>`.
    pub fn indeterminate_signal(mut self, signal: RwSignal<bool>) -> Self {
        self.indeterminate_signal = Some(signal);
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
    indeterminate_signal: Option<RwSignal<bool>>,
    cached_indeterminate: bool,
    phase: f64,
}

impl View for ProgressBar {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let cached_indeterminate = self
            .indeterminate_signal
            .map(|s| s.get())
            .unwrap_or(self.indeterminate);
        let id = tree.insert_widget(
            ProgressBarWidget {
                value: self.value,
                cached_value: 0.0,
                max: self.max,
                width: self.width,
                height: self.height,
                indeterminate_signal: self.indeterminate_signal,
                cached_indeterminate,
                phase: 0.0,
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
        let ((next_val, next_ind), deps) = reactive::track_reads(|| {
            let v = self.value.get();
            let ind = self
                .indeterminate_signal
                .map(|s| s.get())
                .unwrap_or(self.cached_indeterminate);
            (v, ind)
        });
        let changed = (next_val - self.cached_value).abs() > f64::EPSILON
            || next_ind != self.cached_indeterminate;
        self.cached_value = next_val;
        self.cached_indeterminate = next_ind;
        (changed, deps)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if !self.cached_indeterminate {
            return (false, false);
        }
        // Smooth 1.4-second sweep across the track.
        let next = (now.as_secs_f64() / 1.4).fract();
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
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

        if self.cached_indeterminate {
            let bar_w = (bounds.width() * 0.34).max(24.0);
            let travel = bounds.width() + bar_w;
            let t = self.phase;
            let eased = if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
            };
            let raw_x0 = bounds.x0 - bar_w + eased * travel;
            let vis_x0 = raw_x0.max(bounds.x0);
            let vis_x1 = (raw_x0 + bar_w).min(bounds.x1);
            if vis_x1 - vis_x0 > 1.0 {
                let seg = Rect::new(vis_x0, bounds.y0, vis_x1, bounds.y1);
                let seg_r = radius.min((vis_x1 - vis_x0) * 0.5);
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, seg_r), theme.accent);
            }
            return;
        }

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
        if !self.cached_indeterminate {
            node.set_numeric_value(self.cached_value);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(self.max);
        }
        Some(node)
    }
}
