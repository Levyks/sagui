//! Declarative standalone [`Popup`] widget bound to `is_open: RwSignal<bool>` with placement
//! relative to an anchor view (equivalent to MewUI's `Controls/Popup`).

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopupPlacement {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

pub struct Popup<A, C> {
    modifiers: sagui_core::tree::Modifiers,
    is_open: RwSignal<bool>,
    placement: PopupPlacement,
    offset: Point,
    anchor: A,
    content_builder: Box<dyn Fn() -> C>,
}

/// Creates a declarative `Popup` anchored to `anchor` that opens/closes reactively via `is_open`.
///
/// Dismissing it any other way (Escape, an outside click, another popup replacing it)
/// sets `is_open` to false. Opening it closes other popups, except those containing it.
pub fn popup<A: View, C: View + 'static>(
    is_open: RwSignal<bool>,
    anchor: A,
    content_builder: impl Fn() -> C + 'static,
) -> Popup<A, C> {
    Popup {
        modifiers: Default::default(),
        is_open,
        placement: PopupPlacement::Bottom,
        offset: Point::new(0.0, 4.0),
        anchor,
        content_builder: Box::new(content_builder),
    }
}

impl<A, C> Popup<A, C> {
    pub fn placement(mut self, placement: PopupPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn offset(mut self, dx: f64, dy: f64) -> Self {
        self.offset = Point::new(dx, dy);
        self
    }
}

/// Popup content that sets `is_open` back to false when its overlay is removed,
/// whatever removed it.
struct Dismissible<C>(C, RwSignal<bool>);

impl<C: View> View for Dismissible<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Self(content, is_open) = self;
        tree.mount(|tree| {
            reactive::on_cleanup(move || {
                if is_open.is_alive() {
                    is_open.set_if_changed(false);
                }
            });
            content.build(tree)
        })
    }
}

struct PopupWidget<C> {
    is_open: RwSignal<bool>,
    cached_open: bool,
    placement: PopupPlacement,
    offset: Point,
    content_builder: Box<dyn Fn() -> C>,
    last_bounds: Rect,
}

impl<A: View, C: View + 'static> Popup<A, C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<A: View, C: View + 'static> View for Popup<A, C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let anchor_id = self.anchor.build(tree);
            tree.insert_widget(
                PopupWidget {
                    is_open: self.is_open,
                    cached_open: false,
                    placement: self.placement,
                    offset: self.offset,
                    content_builder: self.content_builder,
                    last_bounds: Rect::ZERO,
                },
                smallvec![anchor_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl<C: View + 'static> Widget for PopupWidget<C> {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.is_open.get());
        let changed = next != self.cached_open;
        self.cached_open = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if self.cached_open {
            let origin = match self.placement {
                PopupPlacement::Bottom => Point::new(
                    self.last_bounds.x0 + self.offset.x,
                    self.last_bounds.y1 + self.offset.y,
                ),
                PopupPlacement::Top => Point::new(
                    self.last_bounds.x0 + self.offset.x,
                    (self.last_bounds.y0 - self.offset.y).max(0.0),
                ),
                PopupPlacement::Left => Point::new(
                    (self.last_bounds.x0 - self.offset.x).max(0.0),
                    self.last_bounds.y0 + self.offset.y,
                ),
                PopupPlacement::Right => Point::new(
                    self.last_bounds.x1 + self.offset.x,
                    self.last_bounds.y0 + self.offset.y,
                ),
            };
            let view = Dismissible((self.content_builder)(), self.is_open);
            tree.open_popup_for(Some(self_id), origin, view);
            true
        } else {
            tree.close_popup_for(self_id);
            false
        }
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.last_bounds = bounds;
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
