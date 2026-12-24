use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct Expander<C> {
    modifiers: sagui_core::tree::Modifiers,
    header: TextSource,
    expanded: RwSignal<bool>,
    content: C,
    padding: ReactiveProp<Insets>,
}

/// Creates a collapsible `Expander` panel bound to a reactive `expanded` signal.
pub fn expander<C: View>(
    header: impl IntoTextSource,
    expanded: RwSignal<bool>,
    content: C,
) -> Expander<C> {
    Expander {
        modifiers: Default::default(),
        header: header.into_text_source(),
        expanded,
        content,
        padding: Insets::uniform(12.0).into_reactive(),
    }
}

impl<C> Expander<C> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
}

struct ExpanderWidget {
    header_source: TextSource,
    header: String,
    expanded: RwSignal<bool>,
    cached_expanded: bool,
    header_height: f64,
    padding_prop: ReactiveProp<Insets>,
    padding: Insets,
    hovered_header: bool,
}

impl<C: View> Expander<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for Expander<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.content.build(tree);
            tree.insert_widget(
                ExpanderWidget {
                    header_source: self.header,
                    header: String::new(),
                    expanded: self.expanded,
                    cached_expanded: false,
                    header_height: 34.0,
                    padding_prop: self.padding,
                    padding: Insets::uniform(12.0),
                    hovered_header: false,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ExpanderWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn is_child_visible(&self, _index: usize) -> bool {
        self.cached_expanded
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_header = self.header_source.eval();
            let header_changed = next_header != self.header;
            self.header = next_header;
            let pad_changed = self.padding_prop.update(&mut self.padding);
            let next = self.expanded.get();
            let exp_changed = next != self.cached_expanded;
            self.cached_expanded = next;
            header_changed || pad_changed || exp_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let header_w = cx.measure_text(&self.header, 14.0).width + 36.0;
        if !self.cached_expanded {
            let w = if constraints.max.width.is_finite() {
                constraints.max.width.max(header_w)
            } else {
                header_w
            };
            return Size::new(w, self.header_height);
        }

        let inner_constraints = BoxConstraints::loose(Size::new(
            (constraints.max.width - self.padding.x_value()).max(0.0),
            (constraints.max.height - self.header_height - self.padding.y_value()).max(0.0),
        ));
        let child_size = children
            .first()
            .map(|&c| cx.measure_child(c, inner_constraints))
            .unwrap_or(Size::ZERO);
        let w = (child_size.width + self.padding.x_value()).max(header_w);
        Size::new(
            w,
            self.header_height + child_size.height + self.padding.y_value(),
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if !self.cached_expanded {
            return;
        }
        if let Some(&child) = children.first() {
            let inner = Rect::from_origin_size(
                Point::new(
                    bounds.x0 + self.padding.x0,
                    bounds.y0 + self.header_height + self.padding.y0,
                ),
                Size::new(
                    (bounds.width() - self.padding.x_value()).max(0.0),
                    (bounds.height() - self.header_height - self.padding.y_value()).max(0.0),
                ),
            );
            cx.arrange_child(child, inner);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let border_color = if state.contains(NodeFlags::FOCUS_VISIBLE) {
            theme.focus_ring
        } else {
            theme.border
        };
        cx.stroke_rounded_rect(rr, border_color, 1.0);

        let header_rect = Rect::new(
            bounds.x0 + 1.0,
            bounds.y0 + 1.0,
            (bounds.x1 - 1.0).max(bounds.x0 + 1.0),
            (bounds.y0 + self.header_height).min(bounds.y1),
        );
        if self.hovered_header {
            cx.fill_rounded_rect(
                RoundedRect::from_rect(header_rect, 5.0),
                theme.surface_alt_bg,
            );
        }
        if self.cached_expanded {
            cx.fill_rect(
                Rect::new(
                    bounds.x0 + 1.0,
                    bounds.y0 + self.header_height - 1.0,
                    bounds.x1 - 1.0,
                    bounds.y0 + self.header_height,
                ),
                theme.border,
            );
        }

        let chevron = if self.cached_expanded { "v" } else { ">" };
        cx.draw_text(
            chevron.to_owned(),
            Point::new(bounds.x0 + 12.0, bounds.y0 + 8.0),
            13.0,
            theme.muted_text,
        );
        cx.draw_text(
            self.header.clone(),
            Point::new(bounds.x0 + 28.0, bounds.y0 + 8.0),
            14.0,
            theme.text,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let header_rect = Rect::new(
            bounds.x0,
            bounds.y0,
            bounds.x1,
            bounds.y0 + self.header_height,
        );
        match *event {
            Event::PointerLeave => {
                if self.hovered_header {
                    self.hovered_header = false;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let hov = header_rect.contains(pos);
                if hov != self.hovered_header {
                    self.hovered_header = hov;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if header_rect.contains(pos) => {
                self.expanded.update(|v| *v = !*v);
                cx.request_layout();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.expanded.update(|v| *v = !*v);
                cx.request_layout();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.header.clone());
        node.set_expanded(self.cached_expanded);
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            self.expanded.update(|v| *v = !*v);
            cx.request_layout();
        }
    }
}
