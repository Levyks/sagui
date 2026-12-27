use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct Expander {
    modifiers: sagui_core::tree::Modifiers,
    header: TextSource,
    expanded: Binding<bool>,
    content: sagui_core::tree::AnyView,
    padding: Option<ReactiveProp<Insets>>,
    on_change: Option<OnChange>,
}

type OnChange = BoxFn<dyn FnMut(bool, &mut Cx<'_>)>;

/// Creates a collapsible `Expander` panel. `expanded` is a signal or anything
/// else that binds a `bool`.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn expander<C: View>(
    header: impl IntoTextSource,
    expanded: impl Bind<bool>,
    content: C,
) -> Expander {
    Expander {
        modifiers: Default::default(),
        header: header.into_text_source(),
        expanded: expanded.bind(),
        content: content.into_child(),
        padding: None,
        on_change: None,
    }
}

impl Expander {
    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }

    /// Called when the user opens or closes it, with whether it is open now. Writing
    /// the bound value from the application does not call it.
    #[inline(never)]
    pub fn on_change(self, mut f: impl FnMut(bool) + 'static) -> Self {
        self.on_change_with(move |open, _| f(open))
    }

    /// [`on_change`](Self::on_change), with the context to move focus or command
    /// the window.
    #[inline(never)]
    pub fn on_change_with(mut self, f: impl FnMut(bool, &mut Cx<'_>) + 'static) -> Self {
        self.on_change = Some(BoxFn::new(Box::new(f)));
        self
    }
}

struct ExpanderWidget {
    header_source: TextSource,
    header: String,
    expanded: Binding<bool>,
    on_change: Option<OnChange>,
    cached_expanded: bool,
    header_height: f64,
    /// How far open, from 0 to 1.
    reveal: sagui_core::animation::Transition,
    shown: f64,
    /// Height of the content and the space around it.
    body: f64,
    /// Toggled from the keys again before the last move ended.
    jump: std::cell::Cell<bool>,
    padding_prop: Option<ReactiveProp<Insets>>,
    padding: Insets,
    hovered_header: bool,
}

impl Expander {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Expander {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child_id = self.content.build(tree);
            tree.insert_widget(
                ExpanderWidget {
                    header_source: self.header,
                    header: String::new(),
                    expanded: self.expanded,
                    on_change: self.on_change,
                    cached_expanded: false,
                    header_height: 0.0,
                    reveal: Default::default(),
                    shown: 0.0,
                    body: 0.0,
                    jump: Default::default(),
                    padding_prop: self.padding,
                    padding: Insets::ZERO,
                    hovered_header: false,
                },
                smallvec![child_id],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl ExpanderWidget {
    /// The user opens or closes it.
    fn set_open(&mut self, open: bool, cx: &mut Cx<'_>) {
        self.expanded.set(open);
        cx.request_layout();
        if let Some(f) = &mut self.on_change {
            f(open, cx);
        }
    }

    fn toggle(&mut self, cx: &mut Cx<'_>) {
        let open = !self.expanded.get_untracked();
        self.set_open(open, cx);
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

    // What is closing is drawn, but can no longer be reached.
    fn paints_hidden_child(&self, _index: usize) -> bool {
        self.shown > 0.0
    }

    fn child_clip(&self, bounds: Rect, _index: usize) -> Option<ChildClip> {
        (self.shown < 1.0).then(|| {
            let top = (bounds.y0 + self.header_height).min(bounds.y1);
            ChildClip::rect(Rect::new(bounds.x0, top, bounds.x1, bounds.y1))
        })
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
        let slide = theme.motion.slide;
        let key = u32::from(self.cached_expanded);
        let target = f64::from(u8::from(self.cached_expanded));
        if self.jump.take() {
            self.reveal.jump(key, target);
        }
        let shown = self.reveal.toward(cx, key, target, slide);
        if shown != self.shown {
            self.shown = shown;
            cx.request_paint();
        }
        let header_w = chrome::measure(cx, &self.header, style).width + chrome_width;
        if !self.cached_expanded && self.shown <= 0.0 {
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
        self.body = child_size.height + self.padding.y_value();
        Size::new(w, self.header_height + self.body * self.shown)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if !self.cached_expanded && self.shown <= 0.0 {
            return;
        }
        // While it moves the content keeps its full size and is cut off.
        let body = if self.shown < 1.0 {
            self.body
        } else {
            bounds.height() - self.header_height
        };
        if let Some(&child) = children.first() {
            let inner = Rect::from_origin_size(
                Point::new(
                    bounds.x0 + self.padding.x0,
                    bounds.y0 + self.header_height + self.padding.y0,
                ),
                Size::new(
                    (bounds.width() - self.padding.x_value()).max(0.0),
                    (body - self.padding.y_value()).max(0.0),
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
        if self.shown > 0.0 {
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
        crate::icons::disclosure_turning(cx, Point::new(x + icon * 0.5, mid), self.shown, quiet);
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
                self.toggle(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                // Keys repeating faster than it moves would only make it stutter.
                self.jump.set(self.reveal.is_moving());
                self.toggle(cx);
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
        node.add_action(if self.cached_expanded {
            sagui_core::accesskit::Action::Collapse
        } else {
            sagui_core::accesskit::Action::Expand
        });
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
        use sagui_core::accesskit::Action;
        let open = match req.action {
            Action::Click => !self.cached_expanded,
            Action::Expand => true,
            Action::Collapse => false,
            _ => return,
        };
        if open != self.cached_expanded {
            self.set_open(open, cx);
        }
    }
}
