//! Layout chosen from the space the parent offers: [`responsive`] and [`breakpoints`].

use crate::dynamic::switch;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{Memo, ReactiveScope, RwSignal, track_reads};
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
/// A change of size reaches the content one frame later. In a splitter pane or a grid
/// track the very first frame may also be laid out for an unlimited size.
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
        let mut scope = ReactiveScope::new();
        let size = scope.signal(Size::ZERO);
        let id = tree.insert_widget(
            ResponsiveWidget {
                build: Some(self.build),
                size,
                offer: Size::ZERO,
                probe: (None, None),
            },
            SmallVec::new(),
        );
        tree.attach_reactive_scope(id, scope);
        modifiers.apply(tree, id)
    }
}

struct ResponsiveWidget {
    build: Option<Builder>,
    size: RwSignal<Size>,
    offer: Size,
    /// Content extent measured on each unlimited axis during this layout.
    probe: (Option<f64>, Option<f64>),
}

impl ResponsiveWidget {
    /// The parent's limit. A parent that measures with no limit and then offers exactly
    /// what the content asked for (an `Auto` grid track) has no limit of its own:
    /// following that second number would let the content drive the size.
    fn offer(&self, c: BoxConstraints) -> Size {
        let axis = |min: f64, max: f64, probe: Option<f64>| {
            if min < max && probe.is_some_and(|p| (p - max).abs() < 0.01) {
                f64::INFINITY
            } else {
                max
            }
        };
        Size::new(
            axis(c.min.width, c.max.width, self.probe.0),
            axis(c.min.height, c.max.height, self.probe.1),
        )
    }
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
        self.offer = self.offer(constraints);
        let child = match self.build.take() {
            Some(build) => {
                self.size.set(self.offer);
                let size = self.size;
                let child = cx.mount_child(move || {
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
        if constraints.max.width.is_infinite() {
            self.probe.0 = Some(size.width);
        }
        if constraints.max.height.is_infinite() {
            self.probe.1 = Some(size.height);
        }
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        // Published only here: a parent may measure several times, and the last one is
        // the real offer. The content picks it up on the next frame.
        self.size.set_if_changed(self.offer);
        self.probe = (None, None);
        if let Some(&child) = children.first() {
            cx.arrange_child(child, bounds);
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

/// Views chosen by width. Created by [`breakpoints`].
pub struct Breakpoints {
    modifiers: sagui_core::tree::Modifiers,
    bands: Vec<(f64, Box<dyn Fn() -> AnyView>)>,
}

/// Picks a view by the width the parent offers (see [`responsive`]).
///
/// `base` is shown below the first breakpoint; [`at`](Breakpoints::at) adds a view from a
/// width up. Without a width limit the widest one is shown.
///
/// Crossing a breakpoint removes the old view and builds the new one, so state created
/// inside a view is lost (like `switch`). Keep state that must survive in signals and
/// [`scroll_handle`](crate::scroll_handle)s created outside, or use [`responsive`] with
/// `either` to keep both views alive.
///
/// ```
/// use sagui_widgets::{breakpoints, label};
/// let view = breakpoints(|| label("phone"))
///     .at(600., || label("tablet"))
///     .at(900., || label("desktop"));
/// ```
pub fn breakpoints<V: View + 'static>(base: impl Fn() -> V + 'static) -> Breakpoints {
    Breakpoints {
        modifiers: Default::default(),
        bands: vec![(f64::NEG_INFINITY, Box::new(move || base().boxed()))],
    }
}

impl Breakpoints {
    /// Shows `view` when the offered width is `min_width` or more, up to the next
    /// breakpoint. The order of the calls does not matter.
    pub fn at<V: View + 'static>(mut self, min_width: f64, view: impl Fn() -> V + 'static) -> Self {
        let index = self.bands.partition_point(|band| band.0 <= min_width);
        self.bands
            .insert(index, (min_width, Box::new(move || view().boxed())));
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Breakpoints {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let bands = self.bands;
        let widths: Vec<f64> = bands.iter().map(|band| band.0).collect();
        let mut view = responsive(move |size| {
            switch(
                move || {
                    let width = size.get().width;
                    widths.partition_point(|&min| min <= width) - 1
                },
                move |&band| (bands[band].1)(),
            )
        });
        view.modifiers = self.modifiers;
        view.build(tree)
    }
}
