//! A small floating card that explains the view under the pointer.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{TextWrapping, text_block};
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, FxHashSet, RwSignal, on_cleanup, signal};
use sagui_core::render::PaintCx;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{
    Cx, NodeFlags, PopupFocus, PopupHandle, PopupOptions, Side, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::{SmallVec, smallvec};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How long the pointer rests before a tooltip appears, unless [`ToolTip::delay`] says
/// otherwise.
const DELAY: Duration = Duration::from_millis(500);
/// After a tooltip closes, a neighbour shows its own at once for this long.
const WARM_FOR: Duration = Duration::from_millis(500);

thread_local! {
    /// Which closing warmed the neighbours (to ignore older cool-downs), and whether
    /// they still are.
    static WARM: Cell<(u64, bool)> = const { Cell::new((0, false)) };
}

fn cool_down(generation: u64) {
    if WARM.get().0 == generation {
        WARM.set((generation, false));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolTipPlacement {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
    FollowCursor,
}

#[derive(Clone)]
enum Content {
    Text(TextSource),
    View(Rc<dyn Fn(&mut UiTree) -> NodeId>),
}

pub struct ToolTip<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    content: Content,
    placement: ToolTipPlacement,
    delay: Duration,
}

fn with_content<C: View>(child: C, content: Content) -> ToolTip<C> {
    ToolTip {
        modifiers: Default::default(),
        child,
        content,
        placement: ToolTipPlacement::Bottom,
        delay: DELAY,
    }
}

/// Wraps a child view so that resting the pointer on it shows `text` in a floating card.
///
/// The card appears after 500 ms (see [`ToolTip::delay`]); moving to a neighbour right
/// after shows the neighbour's at once. It takes no input and wraps long text.
pub fn tooltip<C: View>(child: C, text: impl IntoTextSource) -> ToolTip<C> {
    with_content(child, Content::Text(text.into_text_source()))
}

/// [`tooltip`] showing a view, built each time the card appears. The card takes no
/// input, so do not put controls in it.
pub fn tooltip_view<C: View, V: View + 'static>(
    child: C,
    content: impl Fn() -> V + 'static,
) -> ToolTip<C> {
    with_content(
        child,
        Content::View(Rc::new(move |tree| content().build(tree))),
    )
}

impl<C> ToolTip<C> {
    pub fn placement(mut self, placement: ToolTipPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// How long the pointer rests before the card appears. Default 500 ms.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

struct ToolTipWidget {
    content: Content,
    placement: ToolTipPlacement,
    delay: Duration,
    /// Whether the card should be open.
    open: RwSignal<bool>,
    cached_open: bool,
    /// The pointer is over the child, so a showing is pending or done.
    hovering: bool,
    cursor: Point,
    handle: Option<PopupHandle>,
    wait: Debounced,
    cool: Debounced,
    generation: Rc<Cell<u64>>,
}

impl<C: View> ToolTip<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for ToolTip<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);
            tree.mount(|tree| {
                let open = signal(false);
                let wait = debounce(self.delay, move || open.set(true));
                let generation = Rc::new(Cell::new(0));
                let cool = debounce(WARM_FOR, {
                    let generation = generation.clone();
                    move || cool_down(generation.get())
                });
                // A removed tooltip can no longer cool its neighbours down.
                on_cleanup({
                    let generation = generation.clone();
                    move || cool_down(generation.get())
                });
                tree.insert_widget(
                    ToolTipWidget {
                        content: self.content,
                        placement: self.placement,
                        delay: self.delay,
                        open,
                        cached_open: false,
                        hovering: false,
                        cursor: Point::ZERO,
                        handle: None,
                        wait,
                        cool,
                        generation,
                    },
                    smallvec![child_id],
                )
            })
        };
        modifiers.apply(tree, id)
    }
}

impl ToolTipWidget {
    fn hide(&mut self) {
        self.wait.cancel();
        if self.open.get_untracked() {
            self.open.set(false);
            let generation = WARM.get().0 + 1;
            WARM.set((generation, true));
            self.generation.set(generation);
            self.cool.call();
        }
    }
}

impl Widget for ToolTipWidget {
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
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.open.get());
        let changed = next != self.cached_open;
        self.cached_open = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !self.cached_open {
            if let Some(handle) = self.handle.take() {
                tree.close_popup(handle);
            }
            return false;
        }
        if self.handle.is_some_and(|h| tree.is_popup_open(h)) {
            return false;
        }
        let gap = f64::from(tree.theme().metrics.gap_label) * 1.5;
        let options = PopupOptions::new().focus(PopupFocus::None).gap(gap);
        let (anchor, options) = match self.placement {
            ToolTipPlacement::Bottom => (None, options.side(Side::Bottom)),
            ToolTipPlacement::Top => (None, options.side(Side::Top)),
            ToolTipPlacement::Left => (None, options.side(Side::Left)),
            ToolTipPlacement::Right => (None, options.side(Side::Right)),
            ToolTipPlacement::FollowCursor => (
                Some(Point::new(self.cursor.x + 12.0, self.cursor.y + 18.0)),
                options.gap(0.0),
            ),
        };
        let bubble = Bubble(self.content.clone());
        self.handle = Some(match anchor {
            Some(point) => tree.show_popup(Some(self_id), point, options, bubble),
            None => tree.show_popup(Some(self_id), self_id, options, bubble),
        });
        true
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn event(
        &mut self,
        _cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } if bounds.contains(pos) && !self.hovering => {
                self.hovering = true;
                self.cursor = pos;
                if self.delay.is_zero() || WARM.get().1 {
                    self.open.set(true);
                } else {
                    self.wait.call();
                }
            }
            // A press means the user knows what this is.
            Event::PointerDown { .. } => self.hide(),
            Event::PointerLeave => {
                self.hovering = false;
                self.hide();
            }
            _ => {}
        }
        Propagation::Continue
    }
}

struct Bubble(Content);

impl View for Bubble {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let (child, text) = match self.0 {
                Content::Text(text) => {
                    let source = text.clone();
                    let block = text_block(move || source.eval())
                        .caption()
                        .wrapping(TextWrapping::Wrap);
                    (block.build(tree), Some(text))
                }
                Content::View(build) => (build(tree), None),
            };
            tree.insert_widget(
                BubbleWidget {
                    source: text,
                    text: String::new(),
                },
                SmallVec::from_slice(&[child]),
            )
        })
    }
}

struct BubbleWidget {
    source: Option<TextSource>,
    text: String,
}

impl Widget for BubbleWidget {
    fn blocks_outside_press(&self) -> bool {
        false
    }
    fn hit_test_visible(&self) -> bool {
        false
    }
    fn semantic_leaf(&self) -> bool {
        self.source.is_some()
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self
                .source
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            let changed = next != self.text;
            self.text = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let pad = f64::from(theme.floating.padding);
        let widest = f64::from(theme.typography.caption.size) * 26.0;
        let inner = Size::new(
            widest.min((constraints.max.width - pad * 4.0).max(0.0)),
            (constraints.max.height - pad * 2.0).max(0.0),
        );
        let child = cx.measure_child(children[0], BoxConstraints::loose(inner));
        constraints.constrain(Size::new(child.width + pad * 4.0, child.height + pad * 2.0))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pad = f64::from(cx.theme().floating.padding);
        cx.arrange_child(children[0], bounds.inset((-pad * 2.0, -pad)));
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(chrome::SHADOW, chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        chrome::floating(cx, bounds);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tooltip);
        if self.source.is_some() {
            node.set_label(self.text.clone());
        }
        Some(node)
    }
}
