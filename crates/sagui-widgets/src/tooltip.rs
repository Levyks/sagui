use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolTipPlacement {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
    FollowCursor,
}

pub struct ToolTip<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    text: TextSource,
    placement: ToolTipPlacement,
    delay: Duration,
}

/// Wraps a child view so hovering over it displays a floating tooltip overlay.
pub fn tooltip<C: View>(child: C, text: impl IntoTextSource) -> ToolTip<C> {
    ToolTip {
        modifiers: Default::default(),
        child,
        text: text.into_text_source(),
        placement: ToolTipPlacement::Bottom,
        delay: Duration::ZERO,
    }
}

impl<C> ToolTip<C> {
    pub fn placement(mut self, placement: ToolTipPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

struct ToolTipWidget {
    text: TextSource,
    placement: ToolTipPlacement,
    delay: Duration,
    showing: bool,
    hover_since: Option<Duration>,
    last_now: Duration,
    last_pos: Point,
    last_bounds: Rect,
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
            tree.insert_widget(
                ToolTipWidget {
                    text: self.text,
                    placement: self.placement,
                    delay: self.delay,
                    showing: false,
                    hover_since: None,
                    last_now: Duration::ZERO,
                    last_pos: Point::ORIGIN,
                    last_bounds: Rect::ZERO,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ToolTipWidget {
    fn anchor_point(&self, bounds: Rect, cursor: Point) -> Point {
        match self.placement {
            ToolTipPlacement::Bottom => Point::new(bounds.x0, bounds.y1 + 6.0),
            ToolTipPlacement::Top => Point::new(bounds.x0, (bounds.y0 - 34.0).max(0.0)),
            ToolTipPlacement::Left => Point::new((bounds.x0 - 120.0).max(0.0), bounds.y0),
            ToolTipPlacement::Right => Point::new(bounds.x1 + 6.0, bounds.y0),
            ToolTipPlacement::FollowCursor => Point::new(cursor.x + 12.0, cursor.y + 18.0),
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
        self.last_bounds = bounds;
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.last_now = now;
        if let Some(since) = self.hover_since {
            if !self.showing && now.saturating_sub(since) >= self.delay {
                return (true, false);
            }
            return (false, !self.showing);
        }
        (false, false)
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                self.last_pos = pos;
                if bounds.contains(pos) && !self.showing {
                    let since = *self.hover_since.get_or_insert(self.last_now);
                    if self.delay.is_zero() || self.last_now.saturating_sub(since) >= self.delay {
                        self.showing = true;
                        let text = self.text.clone();
                        let origin = self.anchor_point(bounds, pos);
                        cx.open_popup(origin, ToolTipBubble { text });
                    }
                }
            }
            Event::PointerLeave => {
                self.hover_since = None;
                if self.showing {
                    self.showing = false;
                    cx.close_popups();
                }
            }
            _ => {}
        }
        Propagation::Continue
    }
}

struct ToolTipBubble {
    text: TextSource,
}

impl View for ToolTipBubble {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            ToolTipBubbleWidget {
                source_text: self.text,
                text: String::new(),
            },
            SmallVec::new(),
        )
    }
}

struct ToolTipBubbleWidget {
    source_text: TextSource,
    text: String,
}

impl Widget for ToolTipBubbleWidget {
    fn blocks_outside_press(&self) -> bool {
        false
    }
    fn hit_test_visible(&self) -> bool {
        false
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.source_text.eval();
            if next == self.text {
                false
            } else {
                self.text = next;
                true
            }
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let ts = cx.measure_text(&self.text, 12.5);
        Size::new(ts.width + 16.0, ts.height + 10.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let rr = RoundedRect::from_rect(bounds, 5.0);
        cx.fill_rounded_rect(rr, Color::from_hex(0x0F172A));
        cx.stroke_rounded_rect(rr, Color::from_hex(0x334155), 1.0);
        cx.draw_text(
            self.text.clone(),
            Point::new(bounds.x0 + 8.0, bounds.y0 + 5.0),
            12.5,
            Color::WHITE,
        );
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tooltip);
        node.set_label(self.text.clone());
        Some(node)
    }
}
