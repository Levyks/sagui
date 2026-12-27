//! Universal element properties (`NodeProps`), safe `NodeRef` handles, `CursorType`,
//! `Alignment`, and fluent [`ViewExt`] modifiers available on every `sagui` view.

use super::DragProps;
use super::{UiTree, View};
use crate::event::{DragData, DragDropEffects, DropInfo};
use crate::geometry::Insets;
use crate::held::BoxFn;
use crate::id::{NodeId, SignalId};
use crate::reactive::{self, IntoReactive, ReactiveProp};
use crate::style::Alignment;
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::rc::Rc;

/// OS mouse cursor shape requested by a hovered widget or node modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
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
#[non_exhaustive]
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
///
/// Most nodes have none, so they are one pointer until a property is bound.
#[derive(Default)]
pub struct NodeBindings(Option<Box<Sources>>);

impl NodeBindings {
    /// One copy: every setter of a property comes through here.
    #[inline(never)]
    fn set(&mut self) -> &mut Sources {
        self.0.get_or_insert_default()
    }

    /// Where the tree puts the theme around this node, for `theme_scope_with`.
    pub(super) fn outer_theme(&self) -> Option<reactive::RwSignal<crate::style::Theme>> {
        self.0.as_ref().and_then(|sources| sources.outer_theme)
    }

    pub(super) fn has_theme(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|sources| sources.theme.is_some())
    }

    pub(super) fn theme_sync(&self) -> Option<fn(&mut UiTree) -> bool> {
        Some(self.0.as_ref()?.theme.as_ref()?.sync)
    }
}

/// What a `theme_scope` of either kind binds.
struct ScopeTheme {
    source: ReactiveProp<Option<crate::style::Theme>>,
    /// Brings scopes and popups up to date. Only a scope names it, so that an
    /// application without one links none of it.
    sync: fn(&mut UiTree) -> bool,
}

impl ScopeTheme {
    fn boxed(source: ReactiveProp<Option<crate::style::Theme>>) -> Box<Self> {
        let sync = UiTree::sync_scopes;
        Box::new(Self { source, sync })
    }
}

#[derive(Default)]
struct Sources {
    /// Boxed again: a whole theme is far larger than all the rest.
    theme: Option<Box<ScopeTheme>>,
    outer_theme: Option<reactive::RwSignal<crate::style::Theme>>,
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
    accessible_label: Option<ReactiveProp<Option<String>>>,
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
    /// Set by the drag and drop modifiers.
    pub(crate) drag: Option<Box<DragProps>>,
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
            drag: None,
        }
    }
}

impl NodeProps {
    pub(super) fn bind_tooltip_text(&mut self, text: ReactiveProp<String>) {
        self.bindings.set().tooltip_text = Some(text.map(Some));
    }

    pub(super) fn tooltip_source(&self) -> Option<ReactiveProp<String>> {
        let source = self.bindings.0.as_ref()?.tooltip_text.clone()?;
        Some(source.map(Option::unwrap_or_default))
    }

    /// Returns whether layout, paint and the scoped theme changed, along with
    /// the current read dependencies.
    pub(super) fn eval_reactive(&mut self) -> (bool, bool, bool, FxHashSet<SignalId>) {
        let ((layout_changed, paint_changed, theme_changed), deps) = reactive::track_reads(|| {
            let (mut layout_changed, mut theme_changed) = (false, false);
            let mut paint_changed = update_bound(&self.enabled_prop, &mut self.cached_enabled);
            layout_changed |= update_bound(&self.visible_prop, &mut self.cached_visible);
            // Most nodes have nothing bound, and nothing is made up for them.
            if let Some(binding) = self.bindings.0.as_deref() {
                theme_changed = binding.theme.as_ref().is_some_and(|scope| {
                    let next = scope.source.eval();
                    let changed = next.as_ref() != self.scoped_theme.as_deref();
                    if changed {
                        self.scoped_theme = next.map(Box::new);
                    }
                    changed
                });
                layout_changed |= theme_changed
                    | update_bound(&binding.flex, &mut self.flex)
                    | update_bound(&binding.margin, &mut self.margin)
                    | update_bound(&binding.h_align, &mut self.h_align)
                    | update_bound(&binding.v_align, &mut self.v_align)
                    | update_bound(&binding.width, &mut self.width)
                    | update_bound(&binding.height, &mut self.height)
                    | update_bound(&binding.min_width, &mut self.min_width)
                    | update_bound(&binding.min_height, &mut self.min_height)
                    | update_bound(&binding.max_width, &mut self.max_width)
                    | update_bound(&binding.max_height, &mut self.max_height);
                paint_changed |= update_bound(&binding.cursor, &mut self.cursor)
                    | update_bound(&binding.tooltip_text, &mut self.tooltip_text)
                    | update_bound(&binding.accessible_label, &mut self.accessible_label)
                    | update_bound(&binding.clip_to_bounds, &mut self.cached_clip_to_bounds);
            }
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
    apply: BoxFn<dyn FnOnce(&mut NodeProps)>,
    node_ref: Option<NodeRef>,
}

impl<V: View> View for StyledView<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = self.inner.build(tree);
        tree.modify_node_props(id, self.apply.into_inner());
        if let Some(r) = self.node_ref {
            r.bind(tree, id);
        }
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
            apply: BoxFn::new(Box::new(move |p| {
                p.visible_prop = Some(prop);
            })),
            node_ref: None,
        }
    }

    /// While this view is shown and `active` is true, the user's Back gesture runs `run`
    /// instead of leaving the application. The innermost view comes first. Open popups
    /// and dialogs, and the pages of a `page_stack`, handle it by themselves.
    fn on_back(
        self,
        active: impl IntoReactive<bool>,
        run: impl Fn() + 'static,
    ) -> super::OnBack<Self> {
        super::OnBack {
            view: self,
            active: active.into_reactive(),
            run: std::rc::Rc::new(run),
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
            apply: BoxFn::new(Box::new(move |p| {
                p.bindings.set().clip_to_bounds = Some(prop);
            })),
            node_ref: None,
        }
    }

    /// Reactively or statically controls whether this node is enabled (`!DISABLED`).
    fn enabled(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| {
                p.enabled_prop = Some(prop);
            })),
            node_ref: None,
        }
    }

    /// Reactively or statically disables this node when `value` evaluates to `true`.
    fn disabled_when(self, value: impl IntoReactive<bool>) -> StyledView<Self> {
        let prop = value.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| {
                let inverted =
                    ReactiveProp::Dynamic(crate::held::RcFn::new(std::rc::Rc::new(move || {
                        !prop.eval()
                    })));
                p.enabled_prop = Some(inverted);
            })),
            node_ref: None,
        }
    }

    /// Sets outer margin around this view.
    fn margin(self, value: impl IntoReactive<Insets>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().margin = Some(source)
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().h_align = Some(first);
                props.bindings.set().v_align = Some(second);
            })),
            node_ref: None,
        }
    }

    /// Sets horizontal alignment.
    fn h_align(self, value: impl IntoReactive<Alignment>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().h_align = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Sets vertical alignment.
    fn v_align(self, value: impl IntoReactive<Alignment>) -> StyledView<Self> {
        let source = value.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().v_align = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Fixes the view's outer width in DIP, on any view, also one returned as
    /// `impl View`. The same as [`frame_width`](Self::frame_width); widgets have
    /// their own of the same name.
    fn width(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        self.frame_width(value)
    }

    /// Fixes the view's outer height in DIP. See [`width`](Self::width).
    fn height(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        self.frame_height(value)
    }

    /// Fixes the view's outer width.
    fn frame_width(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().width = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Fixes the view's outer height.
    fn frame_height(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().height = Some(source)
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().width = Some(source)
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().height = Some(source)
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().width = Some(first);
                props.bindings.set().height = Some(second);
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().min_width = Some(first);
                props.bindings.set().min_height = Some(second);
            })),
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
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().max_width = Some(first);
                props.bindings.set().max_height = Some(second);
            })),
            node_ref: None,
        }
    }

    /// Sets the minimum outer width.
    fn min_width(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().min_width = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Sets the maximum outer width.
    fn max_width(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().max_width = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Sets the minimum outer height.
    fn min_height(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().min_height = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Sets the maximum outer height.
    fn max_height(self, value: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(value);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().max_height = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Requests a specific OS mouse cursor when hovered.
    fn cursor(self, value: impl IntoReactive<CursorType>) -> StyledView<Self> {
        let source = value.into_reactive().map(Some);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().cursor = Some(source)
            })),
            node_ref: None,
        }
    }

    /// Attaches a tooltip string to this node.
    fn with_tooltip(self, value: impl IntoReactive<String>) -> StyledView<Self> {
        let source = value.into_reactive().map(Some);
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |props| {
                props.bindings.set().tooltip_text = Some(source);
                let tooltip = super::Tooltip::text(String::new());
                props.tooltip = Some(std::rc::Rc::new(tooltip));
            })),
            node_ref: None,
        }
    }

    /// Erase the one-shot builder at a heterogeneous branch boundary.
    fn boxed(self) -> AnyView {
        self.into_child()
    }

    /// The name a screen reader says, instead of the text the view shows. A
    /// signal or a closure is followed, so that it can change with the language.
    fn accessible_label(self, label: impl IntoReactive<String>) -> StyledView<Self> {
        let label = label.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| match label {
                ReactiveProp::Static(label) => {
                    p.accessible_label = Some(label);
                    if let Some(bound) = p.bindings.0.as_deref_mut() {
                        bound.accessible_label = None;
                    }
                }
                label => p.bindings.set().accessible_label = Some(label.map(Some)),
            })),
            node_ref: None,
        }
    }
    fn test_id(self, id: impl Into<String>) -> StyledView<Self> {
        let id = id.into();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| p.test_id = Some(id))),
            node_ref: None,
        }
    }

    fn flex(self, weight: impl IntoReactive<f64>) -> StyledView<Self> {
        let weight = weight.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| p.bindings.set().flex = Some(weight))),
            node_ref: None,
        }
    }

    fn fill_width(self) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| p.fill_width = Some(true))),
            node_ref: None,
        }
    }

    /// The width of the parent up to `max_width`, in the middle of it. The same as
    /// `.fill_width().max_width(max_width).h_align(Alignment::Center)`.
    fn centered(self, max_width: impl IntoReactive<f64>) -> StyledView<Self> {
        let source = dimension(max_width);
        let align = Alignment::Center.into_reactive();
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| {
                p.fill_width = Some(true);
                p.bindings.set().max_width = Some(source);
                p.bindings.set().h_align = Some(align);
            })),
            node_ref: None,
        }
    }

    fn hug_width(self) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(move |p| p.fill_width = Some(false))),
            node_ref: None,
        }
    }

    /// Lets the user drag this view. `payload` is called when a drag begins, and the
    /// value it returns is handed to the [`on_drop`](Self::on_drop) of the same type.
    ///
    /// A drag begins once the pointer moves a few DIPs with the left button down, or
    /// after a long press with a finger, so a click stays a click. Sliders, splitters,
    /// scroll bars and text boxes inside the view keep their own presses. Escape
    /// cancels. Only moving is allowed unless [`drag_effects`](Self::drag_effects)
    /// says more.
    ///
    /// Dragging has no keyboard form of its own: give the same action a button, a menu
    /// item or a shortcut.
    fn draggable<T: 'static>(self, payload: impl Fn() -> T + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            d.payload = Some(std::rc::Rc::new(move || DragData::new(payload())));
            d.arm = Some(super::drag::arm_draggable);
        })
    }

    /// What targets may do with what is dragged from here. Ctrl asks for a copy,
    /// Shift for a move and both for a link; without keys the first of move, copy
    /// and link that both sides allow is used.
    fn drag_effects(self, effects: DragDropEffects) -> StyledView<Self> {
        drag_modifier(self, move |d| d.effects = Some(effects))
    }

    /// Shows `view` under the pointer while this view is dragged, instead of a chip
    /// with its accessible name or text. It is built for each drag and takes no input.
    fn drag_preview<V: View + 'static>(self, view: impl Fn() -> V + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            d.preview = Some(std::rc::Rc::new(move |tree| view().build(tree)));
        })
    }

    /// Runs when a drag from this view is over, after the target's `on_drop`: with the
    /// effect of the drop, or `None` if it was cancelled or nothing took it. A source
    /// that moves things removes them here.
    fn on_drag_end(self, f: impl FnMut(Option<DragDropEffects>) + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            d.on_end = Some(std::rc::Rc::new(std::cell::RefCell::new(f)));
        })
    }

    /// Makes this view a target for dragged values of type `T`, matched exactly.
    /// Call it once for each type it takes. It is outlined while a drag it would take
    /// is over it, and the innermost such view wins. A view is never dropped into
    /// itself. Disabled views take nothing.
    fn on_drop<T: 'static>(self, mut f: impl FnMut(T, DropInfo) + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            let handler = move |data: &DragData, info| {
                if let Some(value) = data.take::<T>() {
                    f(value, info);
                }
            };
            d.drops.push((
                std::any::TypeId::of::<T>(),
                std::rc::Rc::new(std::cell::RefCell::new(handler)),
            ));
        })
    }

    /// Narrows [`on_drop`](Self::on_drop) for `T`: a value `f` refuses is not taken,
    /// and a view further out may take it instead.
    fn accept_drop<T: 'static>(self, f: impl Fn(&T) -> bool + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            let accepts = move |data: &DragData| data.get::<T>().is_some_and(|v| f(&v));
            d.accepts
                .push((std::any::TypeId::of::<T>(), std::rc::Rc::new(accepts)));
        })
    }

    /// The effects this target does. All of them by default.
    fn drop_effects(self, effects: DragDropEffects) -> StyledView<Self> {
        drag_modifier(self, move |d| d.drop_effects = Some(effects))
    }

    /// Called with `true` when a drag or files this target would take come over it,
    /// and with `false` when they leave or are dropped. For a look of your own.
    fn on_drag_over(self, f: impl FnMut(bool) + 'static) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            d.on_drag_over = Some(std::rc::Rc::new(std::cell::RefCell::new(f)));
        })
    }

    /// Whether the target is outlined in the accent colour while something it would
    /// take is over it. On by default.
    fn drop_highlight(self, highlight: bool) -> StyledView<Self> {
        drag_modifier(self, move |d| {
            d.highlight = Some(highlight);
            d.outline = highlight.then_some(super::drag::paint_outline as _);
        })
    }

    /// Captures this node's [`NodeId`] into a [`NodeRef`].
    fn bind_ref(self, node_ref: NodeRef) -> StyledView<Self> {
        StyledView {
            inner: self,
            apply: BoxFn::new(Box::new(|_| {})),
            node_ref: Some(node_ref),
        }
    }
}

impl<V: View + Sized> ViewExt for V {}

fn drag_modifier<V: View>(inner: V, apply: impl FnOnce(&mut DragProps) + 'static) -> StyledView<V> {
    StyledView {
        inner,
        apply: BoxFn::new(Box::new(move |p| {
            let drag = p.drag.get_or_insert_default();
            drag.driver = Some(&super::drag::DRIVER);
            apply(drag);
        })),
        node_ref: None,
    }
}

/// A view of any type, made by [`ViewExt::boxed`]. Containers hold their children
/// like this. Consumed once, with no effect on subsequent layout passes.
pub struct AnyView(BoxFn<dyn FnOnce(&mut UiTree) -> NodeId>);

impl AnyView {
    pub(super) fn new(view: impl View) -> Self {
        Self(BoxFn::new(Box::new(move |tree| view.build(tree))))
    }
}

impl View for AnyView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        (self.0.into_inner())(tree)
    }

    fn into_child(self) -> AnyView {
        self
    }
}

/// Changes accumulated by concrete builders. Empty builders do not allocate.
#[cfg_attr(not(all(feature = "inspect", debug_assertions)), derive(Default))]
pub struct Modifiers {
    list: Vec<StyledView<()>>,
    /// Where the builder was made, for the inspector.
    #[cfg(all(feature = "inspect", debug_assertions))]
    source: &'static std::panic::Location<'static>,
}
#[cfg(all(feature = "inspect", debug_assertions))]
impl Default for Modifiers {
    /// Constructors of views are `track_caller` too, so this is the line of the
    /// application that called them.
    #[track_caller]
    fn default() -> Self {
        Self {
            list: Vec::new(),
            source: std::panic::Location::caller(),
        }
    }
}
impl Modifiers {
    /// `accessible_label` of every widget, once.
    #[inline(never)]
    pub fn label(&mut self, label: ReactiveProp<String>) {
        self.push(().accessible_label(label));
    }
    #[inline(never)]
    pub fn push(&mut self, modifier: StyledView<()>) {
        self.list.push(modifier);
    }
    pub fn apply(self, tree: &mut UiTree, id: NodeId) -> NodeId {
        #[cfg(all(feature = "inspect", debug_assertions))]
        tree.note_source(id, self.source);
        if !self.list.is_empty() {
            for m in &self.list {
                if let Some(reference) = &m.node_ref {
                    reference.bind(tree, id);
                }
            }
            tree.modify_node_props(id, |props| {
                for m in self.list {
                    (m.apply.into_inner())(props)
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
        apply: BoxFn::new(Box::new(move |p| {
            match p.bindings.set().outer_theme.take() {
                // A `theme_scope_with` on the same view starts from this theme.
                Some(inner) => {
                    reactive::Effect::new(move || {
                        if let Some(theme) = value.eval() {
                            inner.set_if_changed(theme);
                        }
                    });
                }
                // Of two whole themes on one view the inner one counts.
                None => {
                    p.bindings
                        .set()
                        .theme
                        .get_or_insert_with(|| ScopeTheme::boxed(value));
                }
            }
        })),
        node_ref: None,
    }
}

/// Makes the theme of this subtree from the theme around it, so that it follows
/// the window's light or dark mode, accent, density and text size.
///
/// `derive` runs again when the outer theme changes, or a signal that it reads.
/// The outer theme has the user's text size already.
///
/// ```
/// use sagui_core::style::Theme;
/// use sagui_core::tree::{View, props::theme_scope_with};
///
/// fn wide_buttons(view: impl View) -> impl View {
///     theme_scope_with(
///         |theme: Theme| theme.configure(|t| t.button.padding_x = 24.0),
///         view,
///     )
/// }
/// ```
pub fn theme_scope_with<V: View>(
    derive: impl Fn(crate::style::Theme) -> crate::style::Theme + 'static,
    view: V,
) -> impl View {
    DerivedScope { view, derive }
}

struct DerivedScope<V, F> {
    view: V,
    derive: F,
}

impl<V: View, F: Fn(crate::style::Theme) -> crate::style::Theme + 'static> View
    for DerivedScope<V, F>
{
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Self { view, derive } = self;
        let id = view.build(tree);
        let around = tree.theme();
        tree.modify_node_props(id, |p| {
            // A whole theme on the same view is inside this scope and counts.
            let bindings = p.bindings.set();
            if bindings.theme.is_some() && bindings.outer_theme.is_none() {
                return;
            }
            let outer = reactive::signal(around);
            match bindings.outer_theme.replace(outer) {
                // Another of these is inside: it starts from what this one makes.
                Some(inner) => {
                    reactive::Effect::new(move || {
                        inner.set_if_changed(derive(outer.get()));
                    });
                }
                None => {
                    let value = move || Some(derive(outer.get()));
                    bindings.theme = Some(ScopeTheme::boxed(ReactiveProp::Dynamic(
                        crate::held::RcFn::new(Rc::new(value)),
                    )));
                }
            }
        });
        tree.follow_outer_theme(id);
        id
    }
}
