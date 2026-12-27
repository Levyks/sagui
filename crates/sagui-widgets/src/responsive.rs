//! Layout chosen from the space the parent offers: [`responsive`] and [`breakpoints`].

use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::reactive::{Memo, RwSignal, signal, track_reads};
use sagui_core::render::PaintCx;
use sagui_core::tree::{AnyView, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget};
use smallvec::SmallVec;

type Builder = Box<dyn FnOnce(Memo<Size>) -> AnyView>;

/// A view that knows how much room it has. Created by [`responsive`].
pub struct Responsive {
    modifiers: sagui_core::tree::Modifiers,
    build: Builder,
}

/// Builds a view that can react to the size its parent offers.
///
/// `build` runs **once**, when the view is first laid out. Read `size` inside closures
/// (`text(move || ..)`, `either(move || ..)`, `switch(move || ..)`) so the content follows
/// it; a value read directly in `build` never changes, and debug builds warn about it.
///
/// `size` is the largest size the parent allows, not the size of the content, so the
/// content cannot drive it in a loop. An axis without a limit is `f64::INFINITY`: the
/// scrolling axis of a scroll view, the height in a column, the width in a row unless the
/// view has `.flex(..)`, and `Auto` tracks of a grid or splitter. Check `is_finite()`
/// before doing arithmetic with it.
///
/// A new size reaches the content in the same frame: the tree lays out a second time
/// before painting (see [`TreeLayoutCx::request_second_pass`]).
///
/// For switching between whole views, [`breakpoints`] is simpler.
///
/// Use `show` or `either` inside to keep both layouts and their state, or `switch` and
/// `when` to rebuild (and reset) them.
///
/// ```
/// use sagui_widgets::{responsive, either, label};
/// let view = responsive(|size| {
///     either(move || size.get().width >= 600., label("two columns"), label("one column"))
/// });
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn responsive<V: View + 'static>(build: impl FnOnce(Memo<Size>) -> V + 'static) -> Responsive {
    Responsive {
        modifiers: Default::default(),
        build: Box::new(move |size| build(size).boxed()),
    }
}

impl Responsive {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Responsive {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            ResponsiveWidget {
                build: Some(self.build),
                size: None,
                offer: Offer::default(),
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

/// The size a parent offers, as told apart from the sizes it probes with.
#[derive(Default)]
struct Offer {
    size: Size,
    constraints: Option<BoxConstraints>,
    /// Content extent measured on each unlimited axis during this pass.
    probe: (Option<f64>, Option<f64>),
}

impl Offer {
    /// Takes the parent's limit. A parent that measures with no limit and then offers
    /// exactly what the content asked for (an `Auto` grid track) has no limit of its
    /// own: following that second number would let the content drive the size.
    fn take(&mut self, c: BoxConstraints) {
        let axis = |min: f64, max: f64, probe: Option<f64>| {
            if (min < max || max == 0.) && probe.is_some_and(|p| (p - max).abs() < 0.01) {
                f64::INFINITY
            } else {
                max
            }
        };
        self.size = Size::new(
            axis(c.min.width, c.max.width, self.probe.0),
            axis(c.min.height, c.max.height, self.probe.1),
        );
        self.constraints = Some(c);
    }

    /// Records what the content, or nothing yet, asked for under those limits.
    fn measured(&mut self, c: BoxConstraints, size: Size) {
        if c.max.width.is_infinite() {
            self.probe.0 = Some(size.width);
        }
        if c.max.height.is_infinite() {
            self.probe.1 = Some(size.height);
        }
    }
}

struct ResponsiveWidget {
    build: Option<Builder>,
    /// Created with the content, which owns it.
    size: Option<RwSignal<Size>>,
    offer: Offer,
}

impl Widget for ResponsiveWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.offer.take(constraints);
        let child = match self.build.take() {
            Some(build) => {
                let offer = self.offer.size;
                let child = cx.mount_child(|| {
                    let size = signal(offer);
                    self.size = Some(size);
                    let memo = Memo::new(move || size.get());
                    let (view, _read) = track_reads(|| build(memo));
                    #[cfg(debug_assertions)]
                    if _read.contains(&memo.id()) {
                        eprintln!(
                            "sagui: `responsive` read the size while building. The builder runs \
                             once; read the size inside a closure so the content follows it."
                        );
                    }
                    view
                });
                cx.realize([child]);
                child
            }
            None => match children.first() {
                Some(&child) => child,
                None => return Size::ZERO,
            },
        };
        let size = cx.measure_child(child, constraints);
        self.offer.measured(constraints, size);
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        // Published only here: a parent may measure several times, and the last one is
        // the real offer.
        if self
            .size
            .is_some_and(|size| size.set_if_changed(self.offer.size))
        {
            cx.request_second_pass();
        }
        self.offer.probe = (None, None);
        if let Some(&child) = children.first() {
            cx.arrange_child(child, bounds);
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

/// Views chosen by width. Created by [`breakpoints`].
pub struct Breakpoints {
    modifiers: sagui_core::tree::Modifiers,
    bands: Vec<(f64, BoxFn<dyn Fn() -> AnyView>)>,
}

/// Picks a view by the width the parent offers. This is the easy way to adapt a layout.
///
/// `base` is shown below the first breakpoint; [`at`](Breakpoints::at) adds a view from a
/// width up. The width is the parent's limit, not the content's size, and without a limit
/// the widest view is shown (see [`responsive`] for when that happens). The right view is
/// there on the first frame and on the frame the width crosses a breakpoint.
///
/// Crossing a breakpoint removes the old view and builds the new one, so state created
/// inside a view is lost (like `switch`). Keep state that must survive in signals and
/// [`scroll_handle`](crate::scroll_handle)s created outside, or use [`responsive`] with
/// `either` to keep both views alive:
/// `responsive(|size| either(move || size.get().width >= 600., wide(), narrow()))`.
///
/// ```
/// use sagui_widgets::{breakpoints, label};
/// let view = breakpoints(|| label("phone"))
///     .at(600., || label("tablet"))
///     .at(900., || label("desktop"));
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn breakpoints<V: View + 'static>(base: impl Fn() -> V + 'static) -> Breakpoints {
    Breakpoints {
        modifiers: Default::default(),
        bands: vec![(
            f64::NEG_INFINITY,
            BoxFn::new(Box::new(move || base().boxed())),
        )],
    }
}

impl Breakpoints {
    /// Shows `view` when the offered width is `min_width` or more, up to the next
    /// breakpoint. The order of the calls does not matter.
    #[inline(never)]
    pub fn at<V: View + 'static>(mut self, min_width: f64, view: impl Fn() -> V + 'static) -> Self {
        let index = self.bands.partition_point(|band| band.0 <= min_width);
        self.bands.insert(
            index,
            (min_width, BoxFn::new(Box::new(move || view().boxed()))),
        );
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Breakpoints {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            BreakpointsWidget {
                bands: self.bands,
                shown: None,
                offer: Offer::default(),
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

struct BreakpointsWidget {
    bands: Vec<(f64, BoxFn<dyn Fn() -> AnyView>)>,
    shown: Option<usize>,
    offer: Offer,
}

impl BreakpointsWidget {
    fn band(&self) -> usize {
        let width = self.offer.size.width;
        self.bands.partition_point(|band| band.0 <= width) - 1
    }

    fn mount(&mut self, cx: &mut TreeLayoutCx<'_>, band: usize) -> NodeId {
        let child = cx.mount_child(|| (self.bands[band].1)());
        cx.realize([child]);
        self.shown = Some(band);
        child
    }
}

impl Widget for BreakpointsWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.offer.take(constraints);
        // An unlimited width may only be a parent asking how big we would like to be, so
        // nothing is built for it yet: `arrange` knows whether it was the real offer.
        let child = match children.first() {
            Some(&child) => Some(child),
            None if self.offer.size.width.is_finite() => Some(self.mount(cx, self.band())),
            None => None,
        };
        let size = child.map_or(Size::ZERO, |child| cx.measure_child(child, constraints));
        self.offer.measured(constraints, size);
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let band = self.band();
        let child = if self.shown == Some(band) {
            children.first().copied()
        } else {
            let child = self.mount(cx, band);
            if let Some(constraints) = self.offer.constraints {
                cx.measure_child(child, constraints);
            }
            // The parents were sized for something else.
            cx.request_second_pass();
            Some(child)
        };
        self.offer.probe = (None, None);
        if let Some(child) = child {
            cx.arrange_child(child, bounds);
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}
