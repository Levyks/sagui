use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Dock;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// A child paired with a `Dock` edge for `DockPanel`.
pub struct DockItem<V> {
    pub dock: Dock,
    pub view: V,
}

/// Extension methods allowing `.dock_top()`, `.dock_bottom()`, `.dock_left()`, `.dock_right()` on any `View`.
pub trait DockExt: View + Sized {
    fn dock(self, dock: Dock) -> DockItem<Self> {
        DockItem { dock, view: self }
    }
    fn dock_left(self) -> DockItem<Self> {
        self.dock(Dock::Left)
    }
    fn dock_top(self) -> DockItem<Self> {
        self.dock(Dock::Top)
    }
    fn dock_right(self) -> DockItem<Self> {
        self.dock(Dock::Right)
    }
    fn dock_bottom(self) -> DockItem<Self> {
        self.dock(Dock::Bottom)
    }
}

impl<V: View> DockExt for V {}

pub trait DockTuple {
    fn build_docked(self, tree: &mut UiTree) -> (SmallVec<[NodeId; 8]>, SmallVec<[Dock; 8]>);
}

impl<V: View> DockTuple for Vec<DockItem<V>> {
    fn build_docked(self, tree: &mut UiTree) -> (SmallVec<[NodeId; 8]>, SmallVec<[Dock; 8]>) {
        let mut ids = SmallVec::new();
        let mut docks = SmallVec::new();
        for item in self {
            ids.push(item.view.build(tree));
            docks.push(item.dock);
        }
        (ids, docks)
    }
}

/// Anything that can be placed directly into a `dock_panel((...))` tuple:
/// either a `DockItem<V>` (`.dock_top()`, etc.) or a bare `View` (defaults to `Dock::Left` / fill if last).
pub trait IntoDockEntry {
    fn build_entry(self, tree: &mut UiTree) -> (NodeId, Dock);
}

impl<V: View> IntoDockEntry for DockItem<V> {
    fn build_entry(self, tree: &mut UiTree) -> (NodeId, Dock) {
        (self.view.build(tree), self.dock)
    }
}

impl<V: View> IntoDockEntry for V {
    fn build_entry(self, tree: &mut UiTree) -> (NodeId, Dock) {
        (self.build(tree), Dock::Left)
    }
}

macro_rules! impl_dock_tuple {
    ($($idx:tt : $T:ident),+) => {
        impl<$($T: IntoDockEntry),+> DockTuple for ($($T,)+) {
            fn build_docked(self, tree: &mut UiTree) -> (SmallVec<[NodeId; 8]>, SmallVec<[Dock; 8]>) {
                let mut ids = SmallVec::new();
                let mut docks = SmallVec::new();
                $(
                    let (id, dock) = self.$idx.build_entry(tree);
                    ids.push(id);
                    docks.push(dock);
                )+
                (ids, docks)
            }
        }
    };
}

impl_dock_tuple!(0: D0);
impl_dock_tuple!(0: D0, 1: D1);
impl_dock_tuple!(0: D0, 1: D1, 2: D2);
impl_dock_tuple!(0: D0, 1: D1, 2: D2, 3: D3);
impl_dock_tuple!(0: D0, 1: D1, 2: D2, 3: D3, 4: D4);
impl_dock_tuple!(0: D0, 1: D1, 2: D2, 3: D3, 4: D4, 5: D5);
impl_dock_tuple!(0: D0, 1: D1, 2: D2, 3: D3, 4: D4, 5: D5, 6: D6);
impl_dock_tuple!(0: D0, 1: D1, 2: D2, 3: D3, 4: D4, 5: D5, 6: D6, 7: D7);

pub struct DockPanel<C> {
    modifiers: sagui_core::tree::Modifiers,
    children: C,
    last_child_fill: ReactiveProp<bool>,
    spacing: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    background: ReactiveProp<Option<Color>>,
}

/// Creates a WPF/MewUI-style `DockPanel` (`last_child_fill` defaults to `true`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn dock_panel<C: DockTuple>(children: C) -> DockPanel<C> {
    DockPanel {
        modifiers: Default::default(),
        children,
        last_child_fill: ReactiveProp::Static(true),
        spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        background: ReactiveProp::Static(None),
    }
}

impl<C> DockPanel<C> {
    pub fn last_child_fill(mut self, fill: impl IntoReactive<bool>) -> Self {
        self.last_child_fill = fill.into_reactive();
        self
    }

    pub fn spacing(mut self, spacing: impl IntoReactive<f64>) -> Self {
        self.spacing = spacing.into_reactive();
        self
    }

    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    pub fn background(mut self, color: impl IntoReactive<Color>) -> Self {
        self.background = color.into_reactive().map(Some);
        self
    }
}

struct DockPanelWidget {
    docks: SmallVec<[Dock; 8]>,
    source_last_child_fill: ReactiveProp<bool>,
    source_spacing: ReactiveProp<f64>,
    source_padding: ReactiveProp<Insets>,
    source_background: ReactiveProp<Option<Color>>,
    last_child_fill: bool,
    spacing: f64,
    padding: Insets,
    background: Option<Color>,
    child_sizes: Vec<Size>,
}

impl<C: DockTuple> DockPanel<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: DockTuple> View for DockPanel<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let (ids, docks) = self.children.build_docked(tree);
        place(
            tree,
            DockPanelWidget {
                docks,
                source_last_child_fill: self.last_child_fill,
                source_spacing: self.spacing,
                source_padding: self.padding,
                source_background: self.background,
                last_child_fill: true,
                spacing: 0.0,
                padding: Insets::ZERO,
                background: None,
                child_sizes: Vec::new(),
            },
            ids,
            modifiers,
        )
    }
}

/// Once, not for every combination of children.
#[inline(never)]
fn place(
    tree: &mut UiTree,
    widget: DockPanelWidget,
    children: SmallVec<[NodeId; 8]>,
    modifiers: sagui_core::tree::Modifiers,
) -> NodeId {
    let id = tree.insert_widget(widget, children);
    modifiers.apply(tree, id)
}

impl Widget for DockPanelWidget {
    fn hit_test_visible(&self) -> bool {
        self.background.is_some_and(|color| color.a > 0)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_last_child_fill
                .update(&mut self.last_child_fill)
                | self.source_spacing.update(&mut self.spacing)
                | self.source_padding.update(&mut self.padding)
                | self.source_background.update(&mut self.background)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let pad_w = self.padding.x_value();
        let pad_h = self.padding.y_value();

        let mut avail_w = (constraints.max.width - pad_w).max(0.0);
        let mut avail_h = (constraints.max.height - pad_h).max(0.0);
        let mut used_w = 0.0_f64;
        let mut used_h = 0.0_f64;
        let mut max_w = 0.0_f64;
        let mut max_h = 0.0_f64;

        let count = children.len();
        for (i, &child) in children.iter().enumerate() {
            let is_fill = self.last_child_fill && i + 1 == count;
            let child_constraints = BoxConstraints::loose(Size::new(avail_w, avail_h));
            let desired = cx.measure_child(child, child_constraints);
            self.child_sizes.push(desired);

            if is_fill {
                max_w = max_w.max(used_w + desired.width);
                max_h = max_h.max(used_h + desired.height);
            } else {
                let dock = self.docks.get(i).copied().unwrap_or(Dock::Left);
                let gap = if i + 1 < count { self.spacing } else { 0.0 };
                match dock {
                    Dock::Left | Dock::Right => {
                        max_h = max_h.max(used_h + desired.height);
                        used_w += desired.width + gap;
                        avail_w = (avail_w - desired.width - gap).max(0.0);
                    }
                    Dock::Top | Dock::Bottom => {
                        max_w = max_w.max(used_w + desired.width);
                        used_h += desired.height + gap;
                        avail_h = (avail_h - desired.height - gap).max(0.0);
                    }
                }
            }
        }

        max_w = max_w.max(used_w);
        max_h = max_h.max(used_h);
        Size::new(max_w + pad_w, max_h + pad_h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let mut left = bounds.x0 + self.padding.x0;
        let mut top = bounds.y0 + self.padding.y0;
        let mut right = (bounds.x1 - self.padding.x1).max(left);
        let mut bottom = (bounds.y1 - self.padding.y1).max(top);

        let count = children.len();
        for (i, &child) in children.iter().enumerate() {
            let is_fill = self.last_child_fill && i + 1 == count;
            let desired = self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
            let rem_w = (right - left).max(0.0);
            let rem_h = (bottom - top).max(0.0);

            let rect = if is_fill {
                Rect::new(left, top, right, bottom)
            } else {
                let dock = self.docks.get(i).copied().unwrap_or(Dock::Left);
                let gap = if i + 1 < count { self.spacing } else { 0.0 };
                match dock {
                    Dock::Left => {
                        let w = desired.width.min(rem_w);
                        let r = Rect::from_origin_size(Point::new(left, top), Size::new(w, rem_h));
                        left = (left + w + gap).min(right);
                        r
                    }
                    Dock::Right => {
                        let w = desired.width.min(rem_w);
                        let r =
                            Rect::from_origin_size(Point::new(right - w, top), Size::new(w, rem_h));
                        right = (right - w - gap).max(left);
                        r
                    }
                    Dock::Top => {
                        let h = desired.height.min(rem_h);
                        let r = Rect::from_origin_size(Point::new(left, top), Size::new(rem_w, h));
                        top = (top + h + gap).min(bottom);
                        r
                    }
                    Dock::Bottom => {
                        let h = desired.height.min(rem_h);
                        let r = Rect::from_origin_size(
                            Point::new(left, bottom - h),
                            Size::new(rem_w, h),
                        );
                        bottom = (bottom - h - gap).max(top);
                        r
                    }
                }
            };

            cx.arrange_child(child, rect);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }
}

impl DockTuple for sagui_core::tree::Children {
    fn build_docked(self, _: &mut UiTree) -> (SmallVec<[NodeId; 8]>, SmallVec<[Dock; 8]>) {
        (SmallVec::new(), SmallVec::new())
    }
}
impl<C: DockTuple, V: IntoDockEntry> DockTuple for sagui_core::tree::Append<C, V> {
    fn build_docked(self, tree: &mut UiTree) -> (SmallVec<[NodeId; 8]>, SmallVec<[Dock; 8]>) {
        let (mut ids, mut meta) = self.0.build_docked(tree);
        let (id, entry) = self.1.build_entry(tree);
        ids.push(id);
        meta.push(entry);
        (ids, meta)
    }
}
