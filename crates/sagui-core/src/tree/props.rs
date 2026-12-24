//! Universal element properties (`NodeProps`), safe `NodeRef` handles, `CursorType`,
//! `Alignment`, and fluent [`ViewExt`] modifiers available on every `sagui` view.

use super::{UiTree, View};
use crate::geometry::Insets;
use crate::id::{NodeId, SignalId};
use crate::reactive::{self, IntoReactive, ReactiveProp};
use crate::style::Alignment;
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::rc::Rc;

/// OS mouse cursor shape requested by a hovered widget or node modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorType {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    NotAllowed,
    Wait,
    Progress,
    ResizeNS,
    ResizeEW,
    ResizeNESW,
    ResizeNWSE,
    Grab,
    Grabbing,
}

/// Hint returned by [`super::Widget::reactive_invalidation`] so paint-only reactive updates
/// skip full-tree layout passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReactiveInvalidation {
    #[default]
    Layout,
    PaintOnly,
}

/// Safe, `'static`, zero-`unsafe` handle that captures a widget's [`NodeId`] when built.
#[derive(Clone, Default)]
pub struct NodeRef(Rc<RefCell<Option<RefTarget>>>);
type RefTarget = (NodeId, std::rc::Weak<()>);

impl NodeRef {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn id(&self) -> Option<NodeId> {
        let binding = self.0.borrow();
        let (id, token) = binding.as_ref()?;
        token.upgrade().map(|_| *id)
    }

    /// Resolve a live reference only if it belongs to this tree.
    pub fn resolve(&self, tree: &UiTree) -> Option<NodeId> {
        let binding = self.0.borrow();
        let (id, token) = binding.as_ref()?;
        let current = tree.nodes.get(*id)?.identity.as_ref()?;
        Rc::ptr_eq(current, &token.upgrade()?).then_some(*id)
    }

    fn bind(&self, tree: &mut UiTree, id: NodeId) {
        let token = tree.nodes[id].identity.get_or_insert_with(|| Rc::new(()));
        *self.0.borrow_mut() = Some((id, Rc::downgrade(token)));
    }
}

impl std::fmt::Debug for NodeRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("NodeRef").field(&self.id()).finish()
    }
}

/// Reactive sources for universal properties. Cached values are exposed through NodeProps.
#[derive(Default)]
pub struct NodeBindings {
    theme: Option<ReactiveProp<Option<crate::style::Theme>>>,
    flex: Option<ReactiveProp<f64>>,
    margin: Option<ReactiveProp<Insets>>,
    h_align: Option<ReactiveProp<Alignment>>,
    v_align: Option<ReactiveProp<Alignment>>,
    width: Option<ReactiveProp<Option<f64>>>,
    height: Option<ReactiveProp<Option<f64>>>,
    min_width: Option<ReactiveProp<Option<f64>>>,
    min_height: Option<ReactiveProp<Option<f64>>>,
    max_width: Option<ReactiveProp<Option<f64>>>,
    max_height: Option<ReactiveProp<Option<f64>>>,
    cursor: Option<ReactiveProp<Option<CursorType>>>,
    tooltip_text: Option<ReactiveProp<Option<String>>>,
    clip_to_bounds: Option<ReactiveProp<bool>>,
}

fn update_bound<T: Clone + PartialEq + 'static>(
    source: &Option<ReactiveProp<T>>,
    value: &mut T,
) -> bool {
    source.as_ref().is_some_and(|source| source.update(value))
}

fn dimension(value: impl IntoReactive<f64>) -> ReactiveProp<Option<f64>> {
    value.into_reactive().map(|value| Some(value.max(0.0)))
}

/// Universal layout, visibility, state, and interaction properties attached to every `UiTree` node.
pub struct NodeProps {
    /// Theme of this subtree, set by `theme_scope`. Boxed to keep nodes small.
    pub scoped_theme: Option<Box<crate::style::Theme>>,
    pub flex: f64,
    pub fill_width: Option<bool>,
    pub test_id: Option<String>,
    pub accessible_label: Option<String>,
    pub bindings: NodeBindings,
    pub visible_prop: Option<ReactiveProp<bool>>,
    pub cached_visible: bool,
    pub enabled_prop: Option<ReactiveProp<bool>>,
    pub cached_enabled: bool,
    pub margin: Insets,
    pub h_align: Alignment,
    pub v_align: Alignment,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub min_width: Option<f64>,
    pub min_height: Option<f64>,
    pub max_width: Option<f64>,
    pub max_height: Option<f64>,
    pub cursor: Option<CursorType>,
    pub tooltip_text: Option<String>,
    /// Set by `ViewExt::with_tooltip` or `UiTree::set_tooltip`; without it nothing
    /// is shown. Holds the placement, delay and view content.
    pub tooltip: Option<std::rc::Rc<super::Tooltip>>,
    pub cached_clip_to_bounds: bool,
}

impl Default for NodeProps {
    fn default() -> Self {
        Self {
            scoped_theme: None,
            bindings: NodeBindings::default(),
            flex: 0.,
            fill_width: None,
            test_id: None,
            accessible_label: None,
            visible_prop: None,
            cached_visible: true,
            enabled_prop: None,
            cached_enabled: true,
            margin: Insets::ZERO,
            h_align: Alignment::Stretch,
            v_align: Alignment::Stretch,
            width: None,
            height: None,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            cursor: None,
            tooltip_text: None,
            tooltip: None,
            cached_clip_to_bounds: false,
        }
    }
}

impl NodeProps {
    pub(super) fn bind_tooltip_text(&mut self, text: ReactiveProp<String>) {
        self.bindings.tooltip_text = Some(text.map(Some));
    }

    pub(super) fn tooltip_source(&self) -> Option<ReactiveProp<String>> {
        let source = self.bindings.tooltip_text.clone()?;
        Some(source.map(Option::unwrap_or_default))
    }

    /// Returns whether layout, paint and the scoped theme changed, along with
    /// the current read dependencies.
    pub(super) fn eval_reactive(&mut self) -> (bool, bool, bool, FxHashSet<SignalId>) {
        let ((layout_changed, paint_changed, theme_changed), deps) = reactive::track_reads(|| {
            let binding = &self.bindings;
            let theme_changed = binding.theme.as_ref().is_some_and(|source| {
                let next = source.eval();
                let changed = next.as_ref() != self.scoped_theme.as_deref();
                if changed {
                    self.scoped_theme = next.map(Box::new);
                }
                changed
            });
            let layout_changed = theme_changed
                | update_bound(&binding.flex, &mut self.flex)
                | update_bound(&self.visible_prop, &mut self.cached_visible)
                | update_bound(&binding.margin, &mut self.margin)
                | update_bound(&binding.h_align, &mut self.h_align)
                | update_bound(&binding.v_align, &mut self.v_align)
                | update_bound(&binding.width, &mut self.width)
                | update_bound(&binding.height, &mut self.height)
                | update_bound(&binding.min_width, &mut self.min_width)
                | update_bound(&binding.min_height, &mut self.min_height)
                | update_bound(&binding.max_width, &mut self.max_width)
                | update_bound(&binding.max_height, &mut self.max_height);
            let paint_changed = update_bound(&self.enabled_prop, &mut self.cached_enabled)
                | update_bound(&binding.cursor, &mut self.cursor)
                | update_bound(&binding.tooltip_text, &mut self.tooltip_text)
                | update_bound(&binding.clip_to_bounds, &mut self.cached_clip_to_bounds);
            (layout_changed, paint_changed, theme_changed)
        });
        (layout_changed, paint_changed, theme_changed, deps)
    }

    pub fn has_layout_overrides(&self) -> bool {
        self.margin != Insets::ZERO
            || self.width.is_some()
            || self.height.is_some()
            || self.min_width.is_some()
            || self.min_height.is_some()
            || self.max_width.is_some()
            || self.max_height.is_some()
            || self.h_align != Alignment::Stretch
            || self.v_align != Alignment::Stretch
    }
}

/// Builder wrapper returned by [`ViewExt`] methods to attach universal [`NodeProps`] to any [`View`].
pub struct StyledView<V> {
    inner: V,
    apply: Box<dyn FnOnce(&mut NodeProps)>,
    node_ref: Option<NodeRef>,
}

impl<V: View> View for StyledView<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = self.inner.build(tree);
        tree.modify_node_props(id, self.apply);
        if let Some(r) = self.node_ref {
            r.bind(tree, id);
        }
        id
    }
}

/// Safe, zero-`unsafe` wrapper returned by [`ViewExt::capture_id`].
pub struct CaptureIdView<'a, V> {
    inner: V,
    slot: &'a mut NodeId,
}

impl<V: View> View for CaptureIdView<'_, V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = self.inner.build(tree);
        *self.slot = id;
        id
    }
}

/// Universal fluent modifier methods available on every `sagui` [`View`].
pub trait ViewExt: View + Sized {
    /// Reactively or statically controls whether this node participates in layout, hit-testing,
    /// focus traversal, accessibility, and painting (equivalent to MewUI's `IsVisible`).
    fn visible(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |p| {
                p.visible_prop = Some(prop);
            }),
            node_ref: None,
        }
    }

    /// Reactively or statically controls whether this node's children are clipped to
    /// its bounds during painting and hit-testing (MewUI: `Panel.ClipToBounds` /
    /// `Border.ClipToBounds`, both default false). Widget-level semantic clips
    /// (scroll viewport, splitter panes, ...) take precedence when both apply.
    fn clip_to_bounds(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |p| {
                p.bindings.clip_to_bounds = Some(prop);
            }),
            node_ref: None,
        }
    }

    /// Reactively or statically controls whether this node is enabled (`!DISABLED`).
    fn enabled(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |p| {
                p.enabled_prop = Some(prop);
            }),
            node_ref: None,
        }
    }

    /// Reactively or statically disables this node when `value` evaluates to `true`.
    fn disabled_when(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |p| {
                let inverted = ReactiveProp::Dynamic(std::rc::Rc::new(move || !prop.eval()));
                p.enabled_prop = Some(inverted);
            }),
            node_ref: None,
        }
    }

    /// Sets outer margin around this view.
    fn margin(self, value: impl IntoReactive<Insets>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.margin = Some(source)),
            node_ref: None,
        }
    }

    /// Sets horizontal and vertical alignment within the parent slot.
    fn align_self(
        self,
        first: impl IntoReactive<Alignment>,
        second: impl IntoReactive<Alignment>,
    ) -> StyledView<Self> {
        let first = first.into_reactive();
        let second = second.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |props| {
                props.bindings.h_align = Some(first);
                props.bindings.v_align = Some(second);
            }),
            node_ref: None,
        }
    }

    /// Sets horizontal alignment.
    fn h_align(self, value: impl IntoReactive<Alignment>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.h_align = Some(source)),
            node_ref: None,
        }
    }

    /// Sets vertical alignment.
    fn v_align(self, value: impl IntoReactive<Alignment>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.v_align = Some(source)),
            node_ref: None,
        }
    }

    /// Fixes the view's outer width.
    fn frame_width(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.width = Some(source)),
            node_ref: None,
        }
    }

    /// Fixes the view's outer height.
    fn frame_height(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.height = Some(source)),
            node_ref: None,
        }
    }

    /// Sets an optional width. None uses automatic sizing.
    fn frame_width_auto(self, value: impl IntoReactive<Option<f64>>) -> StyledView<Self> {
        let source = value
            .into_reactive()
            .map(|size| size.map(|size| size.max(0.0)));
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.width = Some(source)),
            node_ref: None,
        }
    }

    /// Sets an optional height. None uses automatic sizing.
    fn frame_height_auto(self, value: impl IntoReactive<Option<f64>>) -> StyledView<Self> {
        let source = value
            .into_reactive()
            .map(|size| size.map(|size| size.max(0.0)));
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.height = Some(source)),
            node_ref: None,
        }
    }

    /// Fixes both outer dimensions.
    fn frame_size(
        self,
        first: impl IntoReactive<f64>,
        second: impl IntoReactive<f64>,
    ) -> StyledView<Self> {
        let first = dimension(first);
        let second = dimension(second);
        StyledView {
            inner: self,
            apply: Box::new(move |props| {
                props.bindings.width = Some(first);
                props.bindings.height = Some(second);
            }),
            node_ref: None,
        }
    }

    /// Sets minimum outer dimensions.
    fn min_size(
        self,
        first: impl IntoReactive<f64>,
        second: impl IntoReactive<f64>,
    ) -> StyledView<Self> {
        let first = dimension(first);
        let second = dimension(second);
        StyledView {
            inner: self,
            apply: Box::new(move |props| {
                props.bindings.min_width = Some(first);
                props.bindings.min_height = Some(second);
            }),
            node_ref: None,
        }
    }

    /// Sets maximum outer dimensions.
    fn max_size(
        self,
        first: impl IntoReactive<f64>,
        second: impl IntoReactive<f64>,
    ) -> StyledView<Self> {
        let first = dimension(first);
        let second = dimension(second);
        StyledView {
            inner: self,
            apply: Box::new(move |props| {
                props.bindings.max_width = Some(first);
                props.bindings.max_height = Some(second);
            }),
            node_ref: None,
        }
    }

    /// Requests a specific OS mouse cursor when hovered.
    fn cursor(self, value: impl IntoReactive<CursorType>) -> StyledView<Self> {
        let source = value.into_reactive().map(Some);
        StyledView {
            inner: self,
            apply: Box::new(move |props| props.bindings.cursor = Some(source)),
            node_ref: None,
        }
    }

    /// Attaches a tooltip string to this node.
    fn with_tooltip(self, value: impl IntoReactive<String>) -> StyledView<Self> {
        let source = value.into_reactive().map(Some);
        StyledView {
            inner: self,
            apply: Box::new(move |props| {
                props.bindings.tooltip_text = Some(source);
                let tooltip = super::Tooltip::text(String::new());
                props.tooltip = Some(std::rc::Rc::new(tooltip));
            }),
            node_ref: None,
        }
    }

    /// Erase the one-shot builder at a heterogeneous branch boundary.
    fn boxed(self) -> AnyView
    where
        Self: 'static,
    {
        AnyView(Box::new(move |tree| self.build(tree)))
    }

    fn accessible_label(self, label: impl Into<String>) -> StyledView<Self> {
        let label = label.into();
        StyledView {
            inner: self,
            apply: Box::new(move |p| p.accessible_label = Some(label)),
            node_ref: None,
        }
    }
    fn test_id(self, id: impl Into<String>) -> StyledView<Self> {
        let id = id.into();
        StyledView {
            inner: self,
            apply: Box::new(move |p| p.test_id = Some(id)),
            node_ref: None,
        }
    }

    fn flex(self, weight: impl IntoReactive<f64>) -> StyledView<Self> {
        let weight = weight.into_reactive();
        StyledView {
            inner: self,
            apply: Box::new(move |p| p.bindings.flex = Some(weight)),
            node_ref: None,
        }
    }

    fn fill_width(self) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: Box::new(move |p| p.fill_width = Some(true)),
            node_ref: None,
        }
    }

    fn hug_width(self) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: Box::new(move |p| p.fill_width = Some(false)),
            node_ref: None,
        }
    }

    /// Captures this node's [`NodeId`] into a `'static` [`NodeRef`] without any `unsafe`.
    fn bind_ref(self, node_ref: NodeRef) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: Box::new(|_| {}),
            node_ref: Some(node_ref),
        }
    }

    /// Captures this node's [`NodeId`] into a local `&mut NodeId` with zero `unsafe`.
    fn capture_id<'a>(self, slot: &'a mut NodeId) -> CaptureIdView<'a, Self> {
        CaptureIdView { inner: self, slot }
    }
}

impl<V: View + Sized> ViewExt for V {}

/// Type-erased builder. Consumed once, with no effect on subsequent layout passes.
pub struct AnyView(Box<dyn FnOnce(&mut UiTree) -> NodeId>);
impl View for AnyView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        (self.0)(tree)
    }
}

/// Changes accumulated by concrete builders. Empty builders do not allocate.
#[derive(Default)]
pub struct Modifiers(Vec<StyledView<()>>);
impl Modifiers {
    pub fn push(&mut self, modifier: StyledView<()>) {
        self.0.push(modifier);
    }
    pub fn apply(self, tree: &mut UiTree, id: NodeId) -> NodeId {
        if !self.0.is_empty() {
            for m in &self.0 {
                if let Some(reference) = &m.node_ref {
                    reference.bind(tree, id);
                }
            }
            tree.modify_node_props(id, |props| {
                for m in self.0 {
                    (m.apply)(props)
                }
            });
        }
        id
    }
}

/// Override the palette and metrics for this subtree, including reactive themes.
pub fn theme_scope<V: View>(
    theme: impl IntoReactive<crate::style::Theme>,
    view: V,
) -> StyledView<V> {
    let value = theme.into_reactive().map(Some);
    StyledView {
        inner: view,
        apply: Box::new(move |p| p.bindings.theme = Some(value)),
        node_ref: None,
    }
}
