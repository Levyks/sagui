use crate::grid::GridLength;
use crate::label::{IntoTextSource, TextSource};
use crate::stack::Orientation;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding};
use sagui_core::render::PaintCx;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// How the two panes of a splitter size themselves along the split axis.
///
/// `Ratio` is the compatibility mode: a reactive 0..1 proportion mapping to
/// equivalent star sizing. `Lengths` is the full MewUI `SplitPanel` model —
/// each pane is a reactive [`GridLength`] (pixel/auto/star).
enum SplitterSizing {
    Ratio(Binding<f64>),
    Lengths {
        first: Binding<GridLength>,
        second: Binding<GridLength>,
    },
}

pub struct Splitter {
    modifiers: sagui_core::tree::Modifiers,
    orientation: Orientation,
    sizing: SplitterSizing,
    min_ratio: f64,
    max_ratio: f64,
    min_first: f64,
    min_second: f64,
    max_first: f64,
    max_second: f64,
    bar_thickness: f64,
    label: Option<TextSource>,
    change: Option<Change>,
    first: sagui_core::tree::AnyView,
    second: sagui_core::tree::AnyView,
}

/// Creates a horizontally split container (`first` on left, `second` on right) with a draggable divider.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn hsplitter<A: View, B: View>(ratio: impl Bind<f64>, first: A, second: B) -> Splitter {
    Splitter {
        modifiers: Default::default(),
        orientation: Orientation::Horizontal,
        sizing: SplitterSizing::Ratio(ratio.bind()),
        min_ratio: 0.15,
        max_ratio: 0.85,
        min_first: 0.0,
        min_second: 0.0,
        max_first: f64::INFINITY,
        max_second: f64::INFINITY,
        bar_thickness: 1.0,
        label: None,
        change: None,
        first: first.into_child(),
        second: second.into_child(),
    }
}

/// Creates a vertically split container (`first` on top, `second` on bottom) with a draggable divider.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn vsplitter<A: View, B: View>(ratio: impl Bind<f64>, first: A, second: B) -> Splitter {
    Splitter {
        modifiers: Default::default(),
        orientation: Orientation::Vertical,
        sizing: SplitterSizing::Ratio(ratio.bind()),
        min_ratio: 0.15,
        max_ratio: 0.85,
        min_first: 0.0,
        min_second: 0.0,
        max_first: f64::INFINITY,
        max_second: f64::INFINITY,
        bar_thickness: 1.0,
        label: None,
        change: None,
        first: first.into_child(),
        second: second.into_child(),
    }
}

/// Creates a horizontally split container with full MewUI `SplitPanel` pane sizing:
/// each pane is a reactive [`GridLength`] — `Px` (fixed DIPs), `Auto` (sizes to the
/// child's desired size), or `Star(w)` (proportional share of the remaining space).
///
/// Dragging writes back into the signals: the first pane becomes `Px` at the drag
/// position and an `Auto` second pane converts to `Star(1)` so the pair always fills
/// the container (see the module-level contract notes in `SplitterWidget`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn hsplitter_lengths<A: View, B: View>(
    first_length: impl Bind<GridLength>,
    second_length: impl Bind<GridLength>,
    first: A,
    second: B,
) -> Splitter {
    Splitter {
        modifiers: Default::default(),
        orientation: Orientation::Horizontal,
        sizing: SplitterSizing::Lengths {
            first: first_length.bind(),
            second: second_length.bind(),
        },
        min_ratio: 0.15,
        max_ratio: 0.85,
        min_first: 0.0,
        min_second: 0.0,
        max_first: f64::INFINITY,
        max_second: f64::INFINITY,
        bar_thickness: 1.0,
        label: None,
        change: None,
        first: first.into_child(),
        second: second.into_child(),
    }
}

/// Creates a vertically split container with full [`GridLength`] pane sizing;
/// see [`hsplitter_lengths`].
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn vsplitter_lengths<A: View, B: View>(
    first_length: impl Bind<GridLength>,
    second_length: impl Bind<GridLength>,
    first: A,
    second: B,
) -> Splitter {
    Splitter {
        modifiers: Default::default(),
        orientation: Orientation::Vertical,
        sizing: SplitterSizing::Lengths {
            first: first_length.bind(),
            second: second_length.bind(),
        },
        min_ratio: 0.15,
        max_ratio: 0.85,
        min_first: 0.0,
        min_second: 0.0,
        max_first: f64::INFINITY,
        max_second: f64::INFINITY,
        bar_thickness: 1.0,
        label: None,
        change: None,
        first: first.into_child(),
        second: second.into_child(),
    }
}

impl Splitter {
    #[inline(never)]
    pub fn clamp(mut self, min_ratio: f64, max_ratio: f64) -> Self {
        self.min_ratio = min_ratio.clamp(0.05, 0.95);
        self.max_ratio = max_ratio.clamp(self.min_ratio, 0.95);
        self
    }

    /// Width the divider takes between the panes, default 1 DIP. The pointer can
    /// grab it from a few DIPs further on each side.
    #[inline(never)]
    pub fn bar_thickness(mut self, px: f64) -> Self {
        self.bar_thickness = px.max(1.0);
        self
    }

    /// Minimum size of the first pane in DIPs (MewUI `MinFirst`). When the container
    /// is too small to satisfy both minimums, the first pane's minimum wins and the
    /// second pane is honestly over-constrained — same clamping policy as MewUI.
    #[inline(never)]
    pub fn min_first(mut self, dips: f64) -> Self {
        self.min_first = dips.max(0.0);
        self
    }

    /// Minimum size of the second pane in DIPs (MewUI `MinSecond`).
    #[inline(never)]
    pub fn min_second(mut self, dips: f64) -> Self {
        self.min_second = dips.max(0.0);
        self
    }

    /// Maximum size of the first pane in DIPs (MewUI `MaxFirst`).
    #[inline(never)]
    pub fn max_first(mut self, dips: f64) -> Self {
        self.max_first = dips.max(0.0);
        self
    }

    /// Maximum size of the second pane in DIPs (MewUI `MaxSecond`).
    #[inline(never)]
    pub fn max_second(mut self, dips: f64) -> Self {
        self.max_second = dips.max(0.0);
        self
    }
}

type Change = BoxFn<dyn FnMut(f64, &mut Cx<'_>)>;

struct SplitterWidget {
    orientation: Orientation,
    sizing: SplitterSizing,
    /// Effective lengths resolved from the sizing mode each reactive pass. Ratio mode
    /// maps to `Star(t)`/`Star(1 - t)` so all downstream logic is uniform.
    cached_first: GridLength,
    cached_second: GridLength,
    /// Desired sizes of the two children from the last measure pass (loose measure).
    desired_first: Size,
    desired_second: Size,
    min_ratio: f64,
    max_ratio: f64,
    min_first: f64,
    min_second: f64,
    max_first: f64,
    max_second: f64,
    bar_thickness: f64,
    /// How wide the grabbable strip is, from the theme.
    grab: f64,
    dragging: bool,
    /// The first pane's size when the drag started and where it has got to.
    drag: (f64, f64),
    change: Option<Change>,
    hovered_bar: bool,
    /// Where it was last arranged, for requests from assistive technology.
    arranged: Rect,
    /// What the divider is called, else a word from the locale.
    label: Option<TextSource>,
    name: String,
    default_name: String,
}

impl Splitter {
    /// Called with the size of the first pane, in DIPs, when the user has resized
    /// it: once when a drag ends, and at each key or screen reader step.
    /// Application writes are excluded.
    #[inline(never)]
    pub fn on_change(self, mut handler: impl FnMut(f64) + 'static) -> Self {
        self.on_change_with(move |size, _| handler(size))
    }

    /// Like [`on_change`](Self::on_change), with the event context.
    #[inline(never)]
    pub fn on_change_with(mut self, handler: impl FnMut(f64, &mut Cx<'_>) + 'static) -> Self {
        self.change = Some(BoxFn::new(Box::new(handler)));
        self
    }

    /// Names the divider for assistive technology, such as "Sidebar width".
    #[inline(never)]
    pub fn label(mut self, label: impl IntoTextSource) -> Self {
        self.label = Some(label.into_text_source());
        self
    }
}

impl Splitter {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Splitter {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let a = self.first.build(tree);
            let b = self.second.build(tree);
            tree.insert_widget(
                SplitterWidget {
                    orientation: self.orientation,
                    sizing: self.sizing,
                    cached_first: GridLength::Star(0.5),
                    cached_second: GridLength::Star(0.5),
                    desired_first: Size::ZERO,
                    desired_second: Size::ZERO,
                    min_ratio: self.min_ratio,
                    max_ratio: self.max_ratio,
                    min_first: self.min_first,
                    min_second: self.min_second,
                    max_first: self.max_first,
                    max_second: self.max_second,
                    bar_thickness: self.bar_thickness,
                    grab: 0.0,
                    dragging: false,
                    drag: (0.0, 0.0),
                    change: self.change,
                    hovered_bar: false,
                    arranged: Rect::ZERO,
                    label: self.label,
                    name: String::new(),
                    default_name: String::new(),
                },
                smallvec![a, b],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl SplitterWidget {
    /// Desired size of a fixed/`Auto` pane along the split axis. `Auto` uses the
    /// child's measured desired size (MewUI `SplitPanel` auto behavior).
    fn fixed_size(&self, len: GridLength, desired: Size, horizontal: bool) -> Option<f64> {
        match len {
            GridLength::Px(px) => Some(px.max(0.0)),
            GridLength::Auto => Some(if horizontal {
                desired.width.max(0.0)
            } else {
                desired.height.max(0.0)
            }),
            GridLength::Star(_) => None,
        }
    }

    /// Raw (pre-clamp) pane sizes along the split axis, port of the distribution half
    /// of MewUI `SplitPanel.ResolvePaneSizes`: fixed (`Px`/`Auto`) panes take their
    /// sizes first, star panes share what remains. With no star panes the layout is
    /// honestly under- or over-constrained — leftover space stays empty, overflow is
    /// clipped per pane.
    fn resolve_raw(&self, avail: f64, horizontal: bool) -> (f64, f64) {
        let f1 = self.fixed_size(self.cached_first, self.desired_first, horizontal);
        let f2 = self.fixed_size(self.cached_second, self.desired_second, horizontal);
        match (f1, f2) {
            (None, None) => {
                let w1 = match self.cached_first {
                    GridLength::Star(w) => w.max(0.0),
                    _ => 1.0,
                };
                let w2 = match self.cached_second {
                    GridLength::Star(w) => w.max(0.0),
                    _ => 1.0,
                };
                let total = (w1 + w2).max(f64::EPSILON);
                let s1 = avail.max(0.0) * (w1 / total);
                (s1, (avail - s1).max(0.0))
            }
            (None, Some(d2)) => ((avail - d2).max(0.0), d2),
            (Some(d1), None) => (d1, (avail - d1).max(0.0)),
            (Some(d1), Some(d2)) => (d1, d2),
        }
    }

    /// Feasible size range for the first pane along the split axis, given the DIP
    /// min/max constraints of both panes.
    fn size_range(&self, avail: f64) -> (f64, f64) {
        let lo = self.min_first.min(avail);
        let hi = self
            .max_first
            .min(avail)
            .min((avail - self.min_second).max(lo))
            .max(lo);
        (lo, hi)
    }

    /// Resolves final pane sizes along the split axis: raw distribution, then the
    /// clamping half of MewUI `ResolvePaneSizes`. Over-constrained containers resolve
    /// in the first pane's favor (priority: min_first > min_second > max_first >
    /// max_second); single-pass redistribution, documented approximation of MewUI's
    /// iterative clamping.
    fn resolve_sizes(&self, avail: f64, horizontal: bool) -> (f64, f64) {
        let (raw1, raw2) = self.resolve_raw(avail, horizontal);
        let flexible = matches!(self.cached_first, GridLength::Star(_))
            || matches!(self.cached_second, GridLength::Star(_));
        if !flexible {
            // Fixed/fixed (or auto/auto) pair: clamp each pane independently, never
            // stretch either — leftover space stays empty, excess honestly overflows.
            let s1 = raw1.clamp(
                self.min_first.min(avail),
                self.max_first
                    .max(0.0)
                    .min(avail)
                    .max(self.min_first.min(avail)),
            );
            let s2 = raw2.clamp(
                self.min_second.min(avail),
                self.max_second
                    .max(0.0)
                    .min(avail)
                    .max(self.min_second.min(avail)),
            );
            return (s1, s2);
        }
        let (lo, hi) = self.size_range(avail);
        let mut s1 = raw1.clamp(lo, hi);
        let mut s2 = (avail - s1).max(0.0);
        // The second pane's maximum translates into a lower bound on the first pane;
        // honored only within the feasible range.
        if self.max_second.is_finite() && s2 > self.max_second {
            s1 = (avail - self.max_second).clamp(lo, hi);
            s2 = (avail - s1).max(0.0);
        }
        (s1, s2)
    }

    /// The divider plus its invisible grab margin.
    fn grab_rect(&self, bounds: Rect) -> Rect {
        let (_, bar, _) = self.split_rects(bounds);
        let extra = ((self.grab - self.bar_thickness) * 0.5).max(0.0);
        match self.orientation {
            Orientation::Horizontal => bar.inset((extra, 0.0)),
            Orientation::Vertical => bar.inset((0.0, extra)),
        }
    }

    fn split_rects(&self, bounds: Rect) -> (Rect, Rect, Rect) {
        match self.orientation {
            Orientation::Horizontal => {
                let avail = (bounds.width() - self.bar_thickness).max(0.0);
                let (first_w, _) = self.resolve_sizes(avail, true);
                let bar = Rect::from_origin_size(
                    Point::new(bounds.x0 + first_w, bounds.y0),
                    Size::new(self.bar_thickness, bounds.height()),
                );
                let r1 =
                    Rect::from_origin_size(bounds.origin(), Size::new(first_w, bounds.height()));
                let r2 = Rect::from_origin_size(
                    Point::new(bar.x1, bounds.y0),
                    Size::new((bounds.x1 - bar.x1).max(0.0), bounds.height()),
                );
                (r1, bar, r2)
            }
            Orientation::Vertical => {
                let avail = (bounds.height() - self.bar_thickness).max(0.0);
                let (first_h, _) = self.resolve_sizes(avail, false);
                let bar = Rect::from_origin_size(
                    Point::new(bounds.x0, bounds.y0 + first_h),
                    Size::new(bounds.width(), self.bar_thickness),
                );
                let r1 =
                    Rect::from_origin_size(bounds.origin(), Size::new(bounds.width(), first_h));
                let r2 = Rect::from_origin_size(
                    Point::new(bounds.x0, bar.y1),
                    Size::new(bounds.width(), (bounds.y1 - bar.y1).max(0.0)),
                );
                (r1, bar, r2)
            }
        }
    }

    /// Writes a user-driven resize (drag or keyboard step) back into the sizing
    /// signals. Ratio mode updates the ratio clamped into the DIP-feasible range.
    /// Lengths mode follows MewUI's drag conversion: the first pane becomes `Px` at
    /// the target position, and an `Auto` second pane converts to `Star(1)` because a
    /// content-sized pane cannot absorb container resizes. Star/px second panes are
    /// preserved as configured — a documented deviation from MewUI, which always
    /// rewrites both lengths, so user configuration is not silently destroyed.
    fn write_resize(&mut self, first_px: f64, avail: f64) -> f64 {
        let (lo, hi) = self.size_range(avail);
        let clamped_px = first_px.clamp(lo, hi);
        match &self.sizing {
            SplitterSizing::Ratio(ratio) => {
                let ratio_lo = (lo / avail).min(self.max_ratio);
                let ratio_hi = (hi / avail).max(ratio_lo);
                let next = (clamped_px / avail)
                    .clamp(self.min_ratio, self.max_ratio)
                    .clamp(ratio_lo, ratio_hi);
                ratio.set(next);
                next * avail
            }
            SplitterSizing::Lengths { first, second } => {
                first.set(GridLength::Px(clamped_px));
                let second_len = second.get();
                if matches!(second_len, GridLength::Auto) {
                    second.set(GridLength::Star(1.0));
                }
                clamped_px
            }
        }
    }

    /// The divider as painted: `width` wide, centred on it, on whole device pixels.
    fn line(&self, cx: &PaintCx<'_>, bounds: Rect, width: f64) -> Rect {
        let (_, mut bar, _) = self.split_rects(bounds);
        let scale = cx.dpi_scale();
        let start = |center: f64| ((center - width * 0.5) * scale).floor() / scale;
        match self.orientation {
            Orientation::Horizontal => {
                bar.x0 = start(bar.center().x);
                bar.x1 = bar.x0 + width;
            }
            Orientation::Vertical => {
                bar.y0 = start(bar.center().y);
                bar.y1 = bar.y0 + width;
            }
        }
        bar
    }

    /// The room the two panes share, and the size of the first one.
    fn extent(&self, bounds: Rect) -> (f64, f64) {
        let (first, _, _) = self.split_rects(bounds);
        let (total, size) = match self.orientation {
            Orientation::Horizontal => (bounds.width(), first.width()),
            Orientation::Vertical => (bounds.height(), first.height()),
        };
        ((total - self.bar_thickness).max(1.0), size)
    }

    /// Moves the divider by `steps` of the keyboard.
    fn nudge(&mut self, cx: &mut Cx<'_>, bounds: Rect, steps: f64) {
        let (avail, size) = self.extent(bounds);
        let next = self.write_resize(size + steps * 16.0, avail);
        self.report(cx, size, next);
    }

    fn report(&mut self, cx: &mut Cx<'_>, from: f64, to: f64) {
        if (to - from).abs() > 0.5
            && let Some(change) = &mut self.change
        {
            change(to, cx);
        }
    }

    fn end_drag(&mut self, cx: &mut Cx<'_>) {
        self.dragging = false;
        cx.request_paint();
        self.report(cx, self.drag.0, self.drag.1);
    }

    fn update_ratio_from_pos(&mut self, pos: Point, bounds: Rect) {
        let (px, avail) = match self.orientation {
            Orientation::Horizontal => {
                let avail = (bounds.width() - self.bar_thickness).max(1.0);
                (pos.x - bounds.x0 - self.bar_thickness * 0.5, avail)
            }
            Orientation::Vertical => {
                let avail = (bounds.height() - self.bar_thickness).max(1.0);
                (pos.y - bounds.y0 - self.bar_thickness * 0.5, avail)
            }
        };
        self.drag.1 = self.write_resize(px, avail);
    }
}

impl Widget for SplitterWidget {
    fn keeps_focus_on_press(&self, pos: Point, bounds: Rect) -> bool {
        self.grab_rect(bounds).contains(pos)
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((first, second, name), deps) = reactive::track_reads(|| {
            let name = self.label.as_ref().map(TextSource::eval);
            match &self.sizing {
                SplitterSizing::Ratio(ratio) => {
                    // A ratio worked out as 0/0 halves the room.
                    let t = Some(ratio.get()).filter(|t| !t.is_nan()).unwrap_or(0.5);
                    let t = t.clamp(self.min_ratio, self.max_ratio);
                    let rest = (1.0 - t).max(0.0);
                    (GridLength::Star(t), GridLength::Star(rest), name)
                }
                SplitterSizing::Lengths { first, second } => (first.get(), second.get(), name),
            }
        });
        let changed = first != self.cached_first || second != self.cached_second;
        self.cached_first = first;
        self.cached_second = second;
        self.name = name.unwrap_or_default();
        (changed, deps)
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.default_name = localization.message(Message::SplitterName).to_owned();
    }

    /// Each pane is clipped to its own rectangle: pane content must never paint or
    /// hit-test across the divider, no matter how small the pane becomes.
    fn child_clip(&self, bounds: Rect, child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        let (r1, _bar, r2) = self.split_rects(bounds);
        let rect = match child_index {
            0 => r1,
            1 => r2,
            _ => return None,
        };
        Some(sagui_core::tree::ChildClip::rect(rect))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.grab = f64::from(cx.theme().metrics.control_height) * 0.3;
        let horizontal = self.orientation == Orientation::Horizontal;
        let (main_max, cross_max) = if horizontal {
            (constraints.max.width, constraints.max.height)
        } else {
            (constraints.max.height, constraints.max.width)
        };

        // Pass 1 — loose measure both children to capture their desired sizes. `Auto`
        // panes need these; star panes size to content when the axis is unbounded
        // (MewUI unconstrained-measure star behavior).
        let loose = BoxConstraints::loose(if horizontal {
            Size::new(f64::INFINITY, cross_max)
        } else {
            Size::new(cross_max, f64::INFINITY)
        });
        if let Some(&a) = children.first() {
            self.desired_first = cx.measure_child(a, loose);
        }
        if let Some(&b) = children.get(1) {
            self.desired_second = cx.measure_child(b, loose);
        }

        // Resolve pane sizes along the axis when bounded, then pass 2 — measure the
        // non-auto panes tightly to their resolved size so constraint-respecting
        // children (text trimming, wrapping) see their real width.
        if main_max.is_finite() {
            let avail = (main_max - self.bar_thickness).max(0.0);
            let (s1, s2) = self.resolve_sizes(avail, horizontal);
            // An unbounded cross axis stays loose: tight would make it infinite.
            let least = if cross_max.is_finite() {
                cross_max
            } else {
                0.0
            };
            let tight = |main: f64| {
                let (min, max) = if horizontal {
                    (Size::new(main, least), Size::new(main, cross_max))
                } else {
                    (Size::new(least, main), Size::new(cross_max, main))
                };
                BoxConstraints { min, max }
            };
            if let Some(&a) = children.first()
                && !matches!(self.cached_first, GridLength::Auto)
            {
                self.desired_first = cx.measure_child(a, tight(s1));
            }
            if let Some(&b) = children.get(1)
                && !matches!(self.cached_second, GridLength::Auto)
            {
                self.desired_second = cx.measure_child(b, tight(s2));
            }
        }

        // Own desired size: fill bounded axes; when the split axis is unbounded the
        // splitter is content-sized — sum of pane desires plus the bar (star panes
        // size to content here, per MewUI).
        let main = if main_max.is_finite() {
            main_max
        } else {
            let d1 = if horizontal {
                self.desired_first.width
            } else {
                self.desired_first.height
            };
            let d2 = if horizontal {
                self.desired_second.width
            } else {
                self.desired_second.height
            };
            d1 + d2 + self.bar_thickness
        };
        let cross_desired = if horizontal {
            self.desired_first.height.max(self.desired_second.height)
        } else {
            self.desired_first.width.max(self.desired_second.width)
        };
        let cross = if cross_max.is_finite() {
            cross_max
        } else {
            cross_desired
        };
        let size = if horizontal {
            Size::new(main, cross)
        } else {
            Size::new(cross, main)
        };
        constraints.constrain(size)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.arranged = bounds;
        let (r1, _, r2) = self.split_rects(bounds);
        if let Some(&a) = children.first() {
            cx.arrange_child(a, r1);
        }
        if let Some(&b) = children.get(1) {
            cx.arrange_child(b, r2);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = cx.theme().colors.hairline;
        cx.fill_rect(self.line(cx, bounds, self.bar_thickness), color);
    }

    // Above the panes, so that the accent line is not half covered.
    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if self.dragging || self.hovered_bar || state.contains(NodeFlags::FOCUS_VISIBLE) {
            let theme = cx.theme();
            let width = self.bar_thickness.max(theme.button.focus_width.into());
            cx.fill_rect(self.line(cx, bounds, width), theme.colors.accent);
        }
    }

    fn hit_test_overlay(&self, bounds: Rect, position: Point) -> bool {
        self.grab_rect(bounds).contains(position)
    }

    fn cursor(&self) -> Option<CursorType> {
        (self.dragging || self.hovered_bar).then_some(match self.orientation {
            Orientation::Horizontal => CursorType::ResizeEW,
            Orientation::Vertical => CursorType::ResizeNS,
        })
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Orientation as Axis, Role};
        let (avail, size) = self.extent(bounds);
        let (mut min, mut max) = self.size_range(avail);
        if let SplitterSizing::Ratio(_) = self.sizing {
            min = min.max(self.min_ratio * avail);
            max = max.min(self.max_ratio * avail).max(min);
        }
        let mut node = Node::new(Role::Splitter);
        node.set_label(if self.name.is_empty() {
            self.default_name.clone()
        } else {
            self.name.clone()
        });
        // The divider of side by side panes is itself upright.
        node.set_orientation(match self.orientation {
            Orientation::Horizontal => Axis::Vertical,
            Orientation::Vertical => Axis::Horizontal,
        });
        node.set_numeric_value(size.round());
        node.set_min_numeric_value(min.round());
        node.set_max_numeric_value(max.round());
        node.add_action(Action::Focus);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        let rect = self.grab_rect(bounds);
        let mut divider = sagui_core::tree::SemanticChild::new("divider", rect, node);
        // It is what the keyboard focus on the splitter is on.
        divider.current = true;
        vec![divider]
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        _key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        use sagui_core::accesskit::Action;
        let steps = match action {
            Action::Increment => 1.0,
            Action::Decrement => -1.0,
            _ => return,
        };
        self.nudge(cx, self.arranged, steps);
        cx.request_layout();
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.grab_rect(bounds).contains(pos)
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let grab = self.grab_rect(bounds);
        match *event {
            // Capture-loss must end the drag (MewUI: losing IsMouseCaptured ends the
            // thumb drag) — otherwise the divider would keep following the pointer.
            Event::PointerCancel if self.dragging => {
                self.end_drag(cx);
                Propagation::Stop
            }
            // Keyboard resize on the focused splitter (MewUI thumb arrow keys):
            // 16 DIPs per press, clamped into the same DIP-feasible range as drags.
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                use sagui_core::event::Key;
                let dir = match (self.orientation, key) {
                    (Orientation::Horizontal, Key::Left) => Some(-1.0),
                    (Orientation::Horizontal, Key::Right) => Some(1.0),
                    (Orientation::Vertical, Key::Up) => Some(-1.0),
                    (Orientation::Vertical, Key::Down) => Some(1.0),
                    _ => None,
                };
                if let Some(dir) = dir {
                    self.nudge(cx, bounds, dir);
                    cx.request_layout();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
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
                let hov = grab.contains(pos);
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
            } if grab.contains(pos) => {
                self.dragging = true;
                let size = self.extent(bounds).1;
                self.drag = (size, size);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                self.end_drag(cx);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
