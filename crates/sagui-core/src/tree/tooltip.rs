//! Tooltips: what a node says about itself while the pointer rests on it.
//!
//! The tree shows them, so any node can have one. A node gets a text with
//! `ViewExt::with_tooltip`, or a whole [`Tooltip`] with [`UiTree::set_tooltip`].

use super::{
    NodeFlags, PopupFocus, PopupHandle, PopupOptions, Side, TreeLayoutCx, UiTree, View, Widget,
};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::{NodeId, SignalId};
use crate::reactive::{self, FxHashSet, IntoReactive, ReactiveProp, ReactiveScope, RwSignal};
use crate::render::{FLOATING_SHADOW, PaintCx};
use crate::style::{FontFamily, FontSpec};
use crate::timer::Debounced;
use smallvec::{SmallVec, smallvec};
use std::cell::Cell;
use std::rc::Rc;
use web_time::Duration;

/// After a tooltip closes, a neighbour shows its own at once for this long.
const WARM_FOR: Duration = Duration::from_millis(500);
/// Where a tooltip that follows the pointer goes, past the pointer's own shape.
const BESIDE_POINTER: (f64, f64) = (12.0, 18.0);

/// Where a tooltip goes. It flips to the other side where the window has no room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TooltipPlacement {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
    /// Beside the place where the pointer entered.
    FollowCursor,
}

type BuildView = Rc<dyn Fn(&mut UiTree) -> NodeId>;

#[derive(Clone)]
enum Content {
    Text(ReactiveProp<String>),
    View(BuildView),
}

/// The waiting, showing and hiding. The tree only reaches them through a
/// [`Tooltip`], so an application that never makes one does not carry them.
struct Driver {
    start: fn(&mut UiTree, Duration),
    hide: fn(&mut UiTree),
    check: fn(&mut UiTree),
    open_due: fn(&mut UiTree),
}

static DRIVER: Driver = Driver {
    start: UiTree::start_tooltip,
    hide: UiTree::close_tooltip,
    check: UiTree::drop_lost_tooltip,
    open_due: UiTree::open_due_card,
};

/// What a node shows while the pointer rests on it. It takes no input.
#[derive(Clone)]
pub struct Tooltip {
    content: Content,
    placement: TooltipPlacement,
    /// `None` follows the theme.
    delay: Option<Duration>,
    driver: &'static Driver,
}

impl Tooltip {
    fn new(content: Content) -> Self {
        Self {
            content,
            placement: TooltipPlacement::default(),
            delay: None,
            driver: &DRIVER,
        }
    }

    /// A few words, wrapped where they are long.
    pub fn text(text: impl IntoReactive<String>) -> Self {
        Self::new(Content::Text(text.into_reactive()))
    }

    /// A view, built each time the card appears. The card takes no input, so do not
    /// put controls in it.
    pub fn view<V: View + 'static>(content: impl Fn() -> V + 'static) -> Self {
        Self::new(Content::View(Rc::new(move |tree| content().build(tree))))
    }

    /// Which side of its owner the tooltip appears on.
    pub fn placement(mut self, placement: TooltipPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// How long the pointer rests before the card appears. The default is
    /// `theme.motion.tooltip_delay`, 500 ms.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }
}

/// The one tooltip a tree can be showing or about to show.
#[derive(Default)]
pub(super) struct TooltipDriver {
    /// Set by the first tooltip the pointer reaches.
    driver: Option<&'static Driver>,
    /// The node with a tooltip that the pointer is on.
    target: Option<NodeId>,
    pointer: Point,
    wait: Option<Debounced>,
    cool: Option<Debounced>,
    /// The wait is over; the tree opens the card after running its timers.
    due: Rc<Cell<bool>>,
    /// A card closed a moment ago.
    warm: Rc<Cell<bool>>,
    popup: Option<PopupHandle>,
    /// The target was reached with the keyboard, not the pointer.
    by_focus: bool,
    /// Written when the wait ends, which wakes a sleeping host. Lives in `scope`.
    wake: Option<(ReactiveScope, RwSignal<u32>)>,
}

impl UiTree {
    /// Gives a node a tooltip, replacing what it had.
    pub fn set_tooltip(&mut self, id: NodeId, tooltip: Tooltip) {
        self.modify_node_props(id, |props| {
            if let Content::Text(text) = &tooltip.content {
                props.bind_tooltip_text(text.clone());
            }
            props.tooltip = Some(Rc::new(tooltip));
        });
    }

    fn has_tooltip(&self, id: NodeId) -> bool {
        let props = &self.nodes[id].props;
        props.tooltip.as_ref().is_some_and(|tooltip| {
            matches!(tooltip.content, Content::View(_))
                || props.tooltip_text.as_ref().is_some_and(|t| !t.is_empty())
        })
    }

    /// Follows the pointer: `None` once it has left the window.
    pub(super) fn tooltip_pointer(&mut self, pos: Option<Point>) {
        let mut target = pos.and_then(|pos| self.visual_hit(pos));
        while let Some(id) = target {
            if self.has_tooltip(id) {
                break;
            }
            target = self.nodes[id].parent;
        }
        // A pointer that is over nothing with a tooltip leaves the focus's alone.
        if target == self.tooltips.target || (target.is_none() && self.tooltips.by_focus) {
            return;
        }
        self.tooltips.by_focus = false;
        self.hide_tooltip();
        self.tooltips.target = target;
        self.tooltips.pointer = pos.unwrap_or_default();
        let Some(id) = target.filter(|_| self.pressed.is_none()) else {
            return;
        };
        if let Some(tooltip) = &self.nodes[id].props.tooltip {
            let driver = tooltip.driver;
            let delay = tooltip.delay.unwrap_or(self.theme.motion.tooltip_delay);
            self.tooltips.driver = Some(driver);
            (driver.start)(self, delay);
        }
    }

    /// The keyboard focus moved to `focused`, or away: its tooltip, or that of
    /// what holds it, shows after the same wait as under the pointer.
    pub(super) fn tooltip_focus(&mut self, focused: Option<NodeId>) {
        let mut target = focused;
        while let Some(id) = target.filter(|&id| !self.has_tooltip(id)) {
            target = self.nodes.get(id).and_then(|n| n.parent);
        }
        if target.is_none() && !self.tooltips.by_focus {
            return;
        }
        if self.tooltips.by_focus && target == self.tooltips.target {
            return;
        }
        self.hide_tooltip();
        self.tooltips.target = target;
        self.tooltips.by_focus = target.is_some();
        let Some(id) = target else {
            return;
        };
        let bounds = self.nodes[id].bounds;
        self.tooltips.pointer = Point::new(bounds.x0, bounds.y1);
        if let Some(tooltip) = &self.nodes[id].props.tooltip {
            let driver = tooltip.driver;
            let delay = tooltip.delay.unwrap_or(self.theme.motion.tooltip_delay);
            self.tooltips.driver = Some(driver);
            (driver.start)(self, delay);
        }
    }

    /// Takes the card down and stops waiting for one.
    pub(super) fn hide_tooltip(&mut self) {
        if let Some(driver) = self.tooltips.driver {
            (driver.hide)(self);
        }
    }

    /// A node that went away or was hidden takes its card with it.
    pub(super) fn check_tooltip(&mut self) {
        if let Some(driver) = self.tooltips.driver {
            (driver.check)(self);
        }
    }

    pub(super) fn open_due_tooltip(&mut self) {
        if let Some(driver) = self.tooltips.driver {
            (driver.open_due)(self);
        }
    }

    fn start_tooltip(&mut self, delay: Duration) {
        if delay.is_zero() || self.tooltips.warm.get() {
            self.open_tooltip();
            return;
        }
        let wake = self
            .tooltips
            .wake
            .get_or_insert_with(|| {
                let mut scope = ReactiveScope::new();
                let signal = scope.run(|| reactive::signal(0));
                (scope, signal)
            })
            .1;
        let due = self.tooltips.due.clone();
        let wait = Debounced::detached(self.timers.clone(), delay, move || {
            due.set(true);
            wake.update(|n| *n += 1);
        });
        wait.call();
        self.tooltips.wait = Some(wait);
    }

    fn close_tooltip(&mut self) {
        if let Some(wait) = self.tooltips.wait.take() {
            wait.cancel();
        }
        self.tooltips.due.set(false);
        let Some(popup) = self.tooltips.popup.take() else {
            return;
        };
        self.close_popup(popup);
        let warm = self.tooltips.warm.clone();
        warm.set(true);
        let timers = self.timers.clone();
        self.tooltips
            .cool
            .get_or_insert_with(|| Debounced::detached(timers, WARM_FOR, move || warm.set(false)))
            .call();
    }

    fn drop_lost_tooltip(&mut self) {
        if self
            .tooltips
            .target
            .is_some_and(|id| !self.nodes.contains_key(id) || !self.is_shown(id))
        {
            self.hide_tooltip();
            self.tooltips.target = None;
        }
    }

    fn open_due_card(&mut self) {
        if self.tooltips.due.replace(false) {
            self.open_tooltip();
        }
    }

    fn open_tooltip(&mut self) {
        let Some(target) = self
            .tooltips
            .target
            .filter(|&id| self.nodes.contains_key(id) && self.is_shown(id) && self.has_tooltip(id))
        else {
            return;
        };
        let props = &self.nodes[target].props;
        let Some(tooltip) = props.tooltip.clone() else {
            return;
        };
        // The text set last wins over the one a `Tooltip` was made with.
        let content = match (tooltip.content.clone(), props.tooltip_source()) {
            (Content::Text(_), Some(text)) => Content::Text(text),
            (content, _) => content,
        };
        // A disabled node cannot own a popup; what holds it can.
        let mut owner = Some(target);
        while let Some(id) = owner.filter(|&id| !self.can_interact(id)) {
            owner = self.nodes[id].parent;
        }
        let pointer = self.tooltips.pointer;
        let popup = open_card(self, owner, target, content, tooltip.placement, pointer);
        self.tooltips.popup = Some(popup);
    }

    /// Whether the node and everything holding it is visible, so not on a hidden tab
    /// or in a closed expander.
    #[inline(never)]
    pub(super) fn is_shown(&self, mut id: NodeId) -> bool {
        loop {
            let Some(node) = self.nodes.get(id) else {
                return false;
            };
            if !node.props.cached_visible {
                return false;
            }
            let Some(parent) = node.parent else {
                return true;
            };
            let holder = &self.nodes[parent];
            let index = holder.children.iter().position(|&child| child == id);
            if let (Some(widget), Some(index)) = (&holder.widget, index)
                && !widget.is_child_visible(index)
            {
                return false;
            }
            id = parent;
        }
    }
}

fn open_card(
    tree: &mut UiTree,
    owner: Option<NodeId>,
    target: NodeId,
    content: Content,
    placement: TooltipPlacement,
    pointer: Point,
) -> PopupHandle {
    let gap = f64::from(tree.theme.metrics.gap_label) * 1.5;
    let options = PopupOptions::new().focus(PopupFocus::None).gap(gap);
    let bubble = Bubble(content);
    let side = match placement {
        TooltipPlacement::FollowCursor => None,
        TooltipPlacement::Top => Some(Side::Top),
        TooltipPlacement::Left => Some(Side::Left),
        TooltipPlacement::Right => Some(Side::Right),
        TooltipPlacement::Bottom => Some(Side::Bottom),
    };
    let popup = match side {
        Some(side) => tree.show_popup(owner, target, options.side(side), bubble),
        None => {
            let at = Point::new(pointer.x + BESIDE_POINTER.0, pointer.y + BESIDE_POINTER.1);
            tree.show_popup(owner, at, options.gap(0.0), bubble)
        }
    };
    // Of the widget it is about, also where a holder owns it.
    tree.theme_popup_by(popup, target);
    popup
}

struct Bubble(Content);

impl View for Bubble {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let (source, children) = match self.0 {
                Content::Text(text) => (Some(text), SmallVec::new()),
                Content::View(build) => (None, smallvec![build(tree)]),
            };
            tree.insert_widget(
                BubbleWidget {
                    source,
                    text: String::new(),
                    lines: Vec::new(),
                },
                children,
            )
        })
    }
}

/// The floating card of a tooltip, around a text or a view.
struct BubbleWidget {
    source: Option<ReactiveProp<String>>,
    text: String,
    /// `text` broken to the width of the last measure.
    lines: Vec<String>,
}

/// Breaks `text` into lines no wider than `width`, where [`crate::line_break`] allows.
fn wrap(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let ranges = crate::line_break::wrap(paragraph, true, &|s| measure(s) <= width);
        lines.extend(ranges.into_iter().map(|r| paragraph[r].to_string()));
    }
    lines
}

impl Widget for BubbleWidget {
    fn blocks_outside_press(&self) -> bool {
        false
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.source.as_ref().map(ReactiveProp::eval);
            let next = next.unwrap_or_default();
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
        let caption = theme.typography.caption;
        let widest = f64::from(caption.size) * 26.0;
        let inner = Size::new(
            widest.min((constraints.max.width - pad * 4.0).max(0.0)),
            (constraints.max.height - pad * 2.0).max(0.0),
        );
        let content = match children.first() {
            Some(&child) => cx.measure_child(child, BoxConstraints::loose(inner)),
            None => {
                let size = f64::from(caption.size);
                let font = FontSpec::new(FontFamily::default(), caption.weight);
                let width = |line: &str| cx.measure_text_styled(line, size, &font).width;
                self.lines = wrap(&self.text, inner.width, width);
                Size::new(
                    self.lines
                        .iter()
                        .map(|l| width(l))
                        .fold(0.0, f64::max)
                        .ceil(),
                    f64::from(caption.line_height) * self.lines.len() as f64,
                )
            }
        };
        constraints.constrain(Size::new(
            content.width + pad * 4.0,
            content.height + pad * 2.0,
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pad = f64::from(cx.theme().floating.padding);
        if let Some(&child) = children.first() {
            cx.arrange_child(child, bounds.inset((-pad * 2.0, -pad)));
        }
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(FLOATING_SHADOW, FLOATING_SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        cx.draw_floating(bounds);
        let theme = *cx.theme();
        let pad = f64::from(theme.floating.padding);
        let caption = theme.typography.caption;
        let size = f64::from(caption.size);
        let line = f64::from(caption.line_height);
        for (i, text) in self.lines.iter().enumerate() {
            // Desktop faces put a line at about 4/3 of the font size.
            let middle = bounds.y0 + pad + line * (i as f64 + 0.5);
            cx.draw_text_styled(
                text.clone(),
                Point::new(bounds.x0 + pad * 2.0, middle - size * 0.665),
                size,
                FontSpec::new(FontFamily::default(), caption.weight),
                theme.colors.text,
            );
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<crate::accesskit::Node> {
        let mut node = crate::accesskit::Node::new(crate::accesskit::Role::Tooltip);
        if self.source.is_some() {
            node.set_label(self.text.clone());
        }
        Some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn paths_and_chinese_break_in_a_tooltip_as_elsewhere() {
        let by_chars = |s: &str| s.chars().count() as f64;
        assert_eq!(
            wrap("see C:/Users/maria", 10.0, by_chars),
            ["see", "C:/Users/", "maria"]
        );
        assert_eq!(
            wrap("Name 漢字漢字漢字", 8.0, by_chars),
            ["Name 漢字漢", "字漢字"]
        );
    }

    #[test]
    fn text_wraps_between_words_and_inside_words_that_do_not_fit() {
        let by_chars = |s: &str| s.chars().count() as f64;
        assert_eq!(wrap("one two three", 7.0, by_chars), ["one two", "three"]);
        assert_eq!(
            wrap("abcdefgh ij", 3.0, by_chars),
            ["abc", "def", "gh", "ij"]
        );
        assert_eq!(wrap("a\nb", 9.0, by_chars), ["a", "b"]);
    }
}
