//! The pages of a router: the current one shown, the others of its history kept.

use super::{BUILDING, History, Router};
use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};

type Build<R> = RcFn<dyn Fn(&mut UiTree, R) -> NodeId>;

/// The view made by [`Router::view`].
pub struct RouterView<R: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    router: Router<R>,
    build: Build<R>,
    keep: usize,
}

impl<R: Clone + PartialEq + 'static> RouterView<R> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();

    pub(super) fn new(router: Router<R>, build: Build<R>) -> Self {
        Self {
            modifiers: Default::default(),
            router,
            build,
            keep: 10,
        }
    }

    /// How many pages stay as they were left, the one on show among them: 10 unless
    /// said otherwise. The ones seen longest ago are built again when they are
    /// returned to.
    #[inline(never)]
    pub fn keep(mut self, pages: usize) -> Self {
        self.keep = pages.max(1);
        self
    }
}

impl<R: Clone + PartialEq + 'static> View for RouterView<R> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let router = self.router;
        let id = tree.insert_widget(
            Pages {
                router,
                build: self.build,
                keep: self.keep,
                wanted: router.history(),
                mounted: Vec::new(),
                focus: sagui_core::map::Map::default(),
            },
            smallvec![],
        );
        tree.on_back(
            id,
            move || router.state.is_alive() && router.reaches(false),
            move || router.back(),
        );
        tree.on_forward(
            id,
            move || router.state.is_alive() && router.reaches(true),
            move || router.forward(),
        );
        modifiers.apply(tree, id)
    }
}

struct Pages<R: 'static> {
    router: Router<R>,
    build: Build<R>,
    keep: usize,
    wanted: History<R>,
    /// Key and node of the pages kept, the one seen last at the end: the one shown.
    mounted: Vec<(u64, NodeId)>,
    /// What had the focus on each page when it was left.
    focus: sagui_core::map::Map<u64, (NodeId, bool)>,
}

impl<R> Pages<R> {
    fn is_top(&self, index: usize) -> bool {
        index + 1 == self.mounted.len()
    }

    fn in_history(&self, key: u64) -> bool {
        self.wanted.entries.iter().any(|entry| entry.key == key)
    }
}

impl<R: Clone + PartialEq + 'static> Widget for Pages<R> {
    fn debug_name(&self) -> &'static str {
        "router"
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_child_visible(&self, index: usize) -> bool {
        self.is_top(index)
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(bounds))
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (wanted, deps) = reactive::track_reads(|| self.router.state.get());
        self.wanted = wanted;
        let top = self.mounted.last().map(|&(key, _)| key);
        let changed = top != Some(self.wanted.current().key)
            || self.mounted.iter().any(|&(key, _)| !self.in_history(key));
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let key = self.wanted.current().key;
        let old = self.mounted.last().map(|&(key, _)| key);
        // The focus stays with the page it was on, and other parts of the window
        // keep it. The first page takes none.
        let moves_focus = old.is_some_and(|old| old != key) && tree.may_move_focus_in(self_id);
        let focus = tree.focus_now().filter(|_| moves_focus);
        if let (Some(old), Some(focus)) = (old, focus) {
            self.focus.insert(old, focus);
        }
        let entries = &self.wanted.entries;
        self.mounted
            .retain(|&(key, _)| entries.iter().any(|entry| entry.key == key));
        if let Some(at) = self.mounted.iter().position(|&(k, _)| k == key) {
            let page = self.mounted.remove(at);
            self.mounted.push(page);
        } else {
            let route = self.wanted.current().route.clone();
            let build = self.build.clone();
            let before = BUILDING.replace(Some(key));
            let node = tree.mount(|tree| build(tree, route));
            BUILDING.set(before);
            self.mounted.push((key, node));
        }
        let extra = self.mounted.len().saturating_sub(self.keep);
        self.mounted.drain(..extra);
        let mounted = &self.mounted;
        self.focus
            .retain(|key, _| mounted.iter().any(|(k, _)| k == key));
        let nodes: SmallVec<[NodeId; 8]> = self.mounted.iter().map(|&(_, node)| node).collect();
        tree.replace_children(self_id, nodes);
        if moves_focus && let Some(&(_, page)) = self.mounted.last() {
            if let Some(&saved) = self.focus.get(&key) {
                tree.give_focus_back(saved);
            }
            tree.focus_into(page, focus.is_some_and(|(_, visible)| visible));
        }
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let size = children.last().map_or(Size::ZERO, |&page| {
            cx.measure_child(page, BoxConstraints::loose(c.max))
        });
        // A page is as large as its place, however little is on it.
        let fill = |max: f64, own: f64| if max.is_finite() { max } else { own };
        Size::new(
            fill(c.max.width, size.width),
            fill(c.max.height, size.height),
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let Some((&page, hidden)) = children.split_last() else {
            return;
        };
        // What had the focus is out of reach.
        for &child in hidden {
            cx.take_focus_from(child);
        }
        cx.arrange_child(page, bounds);
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}
