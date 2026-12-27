use crate::chrome::Restyle;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::rc::Rc;
use std::time::Duration;

/// Width of a bar that was given none.
const DEFAULT_WIDTH: f64 = 200.0;

/// What a progress bar paints, for [`ProgressBar::style`].
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `ProgressStyle { radius: 0.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct ProgressStyle {
    pub track: Color,
    pub fill: Color,
    pub radius: f64,
}

type Custom = dyn Fn(&mut ProgressStyle, &Theme, NodeFlags);

pub struct ProgressBar {
    modifiers: sagui_core::tree::Modifiers,
    value: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    width: ReactiveProp<f64>,
    /// `None` follows the theme.
    height: Option<ReactiveProp<f64>>,
    indeterminate: ReactiveProp<bool>,
    style: Restyle<Custom>,
}

/// Creates a ProgressBar visualizing value out of max (defaults to 100).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn progress_bar(value: impl IntoReactive<f64>) -> ProgressBar {
    ProgressBar {
        modifiers: Default::default(),
        value: value.into_reactive(),
        max: ReactiveProp::Static(100.0),
        width: ReactiveProp::Static(DEFAULT_WIDTH),
        height: None,
        indeterminate: ReactiveProp::Static(false),
        style: None,
    }
}

impl ProgressBar {
    #[inline(never)]
    pub fn max(mut self, max: impl IntoReactive<f64>) -> Self {
        self.max = max.into_reactive().map(|max| max.max(0.0001));
        self
    }

    #[inline(never)]
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(0.0));
        self.hug_width()
    }

    #[inline(never)]
    pub fn height(mut self, height: impl IntoReactive<f64>) -> Self {
        self.height = Some(height.into_reactive().map(|height| height.max(0.0)));
        self
    }

    /// Enables or disables the animated indeterminate marquee state.
    #[inline(never)]
    pub fn indeterminate(mut self, indeterminate: impl IntoReactive<bool>) -> Self {
        self.indeterminate = indeterminate.into_reactive();
        self
    }

    /// Binds indeterminate mode to a reactive signal.
    #[deprecated(since = "0.5.0", note = "use `indeterminate`")]
    #[inline(never)]
    pub fn indeterminate_signal(self, signal: RwSignal<bool>) -> Self {
        self.indeterminate(signal)
    }
}

struct ProgressBarWidget {
    source: ProgressBar,
    cached_value: f64,
    max: f64,
    width: f64,
    height: Option<f64>,
    cached_indeterminate: bool,
    layout_changed: bool,
    phase: f64,
}

impl ProgressBar {
    /// Adjusts the look. `f` receives the style of the theme and the state of
    /// the widget and returns the style to paint.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(ProgressStyle, &Theme, NodeFlags) -> ProgressStyle + 'static,
    ) -> Self {
        self.style = Some(Rc::new(Box::new(
            move |style: &mut ProgressStyle, theme: &Theme, state: NodeFlags| {
                *style = f(*style, theme, state);
                style.radius = style.radius.max(0.0);
            },
        )));
        self
    }
    common_modifiers!();
    common_size!();
}
impl View for ProgressBar {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                ProgressBarWidget {
                    source: self,
                    cached_value: 0.0,
                    max: 100.0,
                    width: DEFAULT_WIDTH,
                    height: None,
                    cached_indeterminate: false,
                    layout_changed: false,
                    phase: 0.0,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ProgressBarWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        if self.layout_changed {
            sagui_core::tree::ReactiveInvalidation::Layout
        } else {
            sagui_core::tree::ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let source = &self.source;
            let height = source.height.as_ref().map(ReactiveProp::eval);
            self.layout_changed = source.width.update(&mut self.width) | (height != self.height);
            self.height = height;
            let max_changed = source.max.update(&mut self.max);
            let value = source.value.eval().clamp(0.0, self.max);
            let value = if value.is_nan() { 0.0 } else { value };
            let value_changed = value != self.cached_value;
            self.cached_value = value;
            let mode_changed = source.indeterminate.update(&mut self.cached_indeterminate);
            self.layout_changed || max_changed || value_changed || mode_changed
        })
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
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let height = self
            .height
            .unwrap_or_else(|| f64::from(cx.theme().progress.height));
        Size::new(self.width.min(constraints.max.width), height)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let mut style = ProgressStyle {
            track: theme.colors.track,
            fill: theme.colors.accent,
            radius: bounds.height() * 0.5,
        };
        if let Some(custom) = &self.source.style {
            custom(&mut style, &theme, state);
        }
        let radius = style.radius;
        cx.fill_rounded_rect(RoundedRect::from_rect(bounds, radius), style.track);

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
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, seg_r), style.fill);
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
            cx.fill_rounded_rect(RoundedRect::from_rect(fill, radius), style.fill);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
