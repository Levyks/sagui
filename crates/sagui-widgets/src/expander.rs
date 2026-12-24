use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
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
    padding: Option<ReactiveProp<Insets>>,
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
        padding: None,
    }
}

impl<C> Expander<C> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }
}

struct ExpanderWidget {
    header_source: TextSource,
    header: String,
    expanded: RwSignal<bool>,
    cached_expanded: bool,
    header_height: f64,
    turn: sagui_core::animation::Transition,
    padding_prop: Option<ReactiveProp<Insets>>,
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
                    header_height: 0.0,
                    turn: Default::default(),
                    padding_prop: self.padding,
                    padding: Insets::ZERO,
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

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn is_child_visible(&self, _index: usize) -> bool {
        self.cached_expanded
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_header = self.header_source.eval();
            let header_changed = next_header != self.header;
            self.header = next_header;
            let padding = &mut self.padding;
            let pad_changed = self
                .padding_prop
                .as_ref()
                .is_some_and(|prop| prop.update(padding));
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
        let theme = cx.theme();
        if self.padding_prop.is_none() {
            self.padding = Insets::uniform(theme.container.padding.into());
        }
        self.header_height = f64::from(theme.metrics.control_height + theme.metrics.gap_label);
        let chrome_width = f64::from(theme.row.padding_x) * 2.0
            + f64::from(theme.metrics.icon_size + theme.check.gap);
        let style = theme.typography.body;
        let header_w = chrome::measure(cx, &self.header, style).width + chrome_width;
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
        let theme = cx.theme();
        let radius = theme.container.radius;
        let shape = chrome::rounded(bounds, radius);
        cx.fill_rounded_rect(shape, theme.colors.surface);

        let header_rect = Rect::new(
            bounds.x0 + 1.0,
            bounds.y0 + 1.0,
            (bounds.x1 - 1.0).max(bounds.x0 + 1.0),
            (bounds.y0 + self.header_height - 1.0).min(bounds.y1),
        );
        if self.hovered_header && !state.contains(NodeFlags::DISABLED) {
            cx.fill_rounded_rect(
                chrome::rounded(header_rect, (radius - 1.0).max(0.0)),
                theme.colors.hover,
            );
        }
        cx.stroke_rounded_rect(shape, theme.colors.hairline, 1.0);
        if self.cached_expanded {
            let y = bounds.y0 + self.header_height;
            cx.fill_rect(
                Rect::new(bounds.x0 + 1.0, y - 1.0, bounds.x1 - 1.0, y),
                theme.colors.hairline,
            );
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, bounds, radius);
        }

        let (ink, quiet) = if state.contains(NodeFlags::DISABLED) {
            (theme.colors.disabled_text, theme.colors.disabled_text)
        } else {
            (theme.colors.text, theme.colors.muted)
        };
        let mid = bounds.y0 + self.header_height * 0.5;
        let icon = f64::from(theme.metrics.icon_size);
        let x = bounds.x0 + f64::from(theme.row.padding_x);
        let open = self.turn.toward(
            cx,
            u32::from(self.cached_expanded),
            f64::from(u8::from(self.cached_expanded)),
            theme.motion.slide,
        );
        crate::icons::disclosure_turning(cx, Point::new(x + icon * 0.5, mid), open, quiet);
        chrome::text(
            cx,
            self.header.clone(),
            x + icon + f64::from(theme.check.gap),
            mid,
            theme.typography.body,
            ink,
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
