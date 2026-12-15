//! Zero-overhead `ViewSwitcher` widget that hosts multiple showcase views and displays only `active.get()`.

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type ViewBuilder = Box<dyn FnOnce(&mut UiTree) -> NodeId>;

pub struct ViewSwitcher {
    active: RwSignal<usize>,
    builders: Vec<ViewBuilder>,
}

impl ViewSwitcher {
    pub fn new(active: RwSignal<usize>) -> Self {
        Self {
            active,
            builders: Vec::new(),
        }
    }

    pub fn push<V: View + 'static>(&mut self, view: V) -> usize {
        let idx = self.builders.len();
        self.builders.push(Box::new(move |tree| view.build(tree)));
        idx
    }
}

struct ViewSwitcherWidget {
    active: RwSignal<usize>,
    cached_active: usize,
    count: usize,
}

impl View for ViewSwitcher {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let count = self.builders.len();
        let mut children = SmallVec::with_capacity(count);
        for b in self.builders {
            children.push(b(tree));
        }
        tree.insert_widget(
            ViewSwitcherWidget {
                active: self.active,
                cached_active: self.active.get().min(count.saturating_sub(1)),
                count,
            },
            children,
        )
    }
}

impl Widget for ViewSwitcherWidget {
    fn is_child_visible(&self, index: usize) -> bool {
        index == self.cached_active
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.active.get());
        let clamped = next.min(self.count.saturating_sub(1));
        let changed = clamped != self.cached_active;
        self.cached_active = clamped;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(&child) = children.get(self.cached_active) {
            cx.measure_child(child, constraints);
        }
        Size::new(
            if constraints.max.width.is_finite() {
                constraints.max.width
            } else {
                680.0
            },
            if constraints.max.height.is_finite() {
                constraints.max.height
            } else {
                340.0
            },
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&child) = children.get(self.cached_active) {
            cx.arrange_child(child, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
