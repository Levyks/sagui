//! Additional button controls: [`RepeatButton`] and [`ButtonGroup`].

use crate::button::{ButtonVariant, RING_ROOM};
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};
use smallvec::SmallVec;
use std::time::Duration;

// ---------------------------------------------------------------------------
// RepeatButton — fires repeatedly while held down
// ---------------------------------------------------------------------------

pub struct RepeatButton {
    modifiers: sagui_core::tree::Modifiers,
    text_source: TextSource,
    on_click: Option<crate::button::ClickHandler>,
    delay: Duration,
    interval: Duration,
    variant: ButtonVariant,
}

/// Creates a `RepeatButton` that fires once on press, then repeatedly every `interval` after `delay`.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn repeat_button(text: impl IntoTextSource) -> RepeatButton {
    RepeatButton {
        modifiers: Default::default(),
        text_source: text.into_text_source(),
        on_click: None,
        delay: Duration::from_millis(350),
        interval: Duration::from_millis(75),
        variant: ButtonVariant::Secondary,
    }
}

impl RepeatButton {
    pub fn on_click(self, mut handler: impl FnMut() + 'static) -> Self {
        self.on_click_with(move |_| handler())
    }

    pub fn on_click_with(mut self, f: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    /// The main button look. A repeat button is neutral without it.
    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn interval(mut self, interval: Duration) -> Self {
        self.interval = interval.max(Duration::from_millis(16));
        self
    }
}

/// The main button is semibold, as `button` is.
fn label_font(variant: ButtonVariant) -> FontSpec {
    let weight = if variant == ButtonVariant::Primary {
        FontWeight::Semibold
    } else {
        FontWeight::Normal
    };
    FontSpec::new(FontFamily::System, weight)
}

struct RepeatButtonWidget {
    fade: crate::button::Fade,
    text_source: TextSource,
    cached_text: String,
    on_click: Option<crate::button::ClickHandler>,
    delay: Duration,
    interval: Duration,
    variant: ButtonVariant,
    text_size: Size,
    held: bool,
    hold_started: Option<Duration>,
    last_fire: Option<Duration>,
    last_now: Duration,
}

impl RepeatButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for RepeatButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                RepeatButtonWidget {
                    fade: Default::default(),
                    text_source: self.text_source,
                    cached_text: String::new(),
                    on_click: self.on_click,
                    delay: self.delay,
                    interval: self.interval,
                    variant: self.variant,
                    text_size: Size::ZERO,
                    held: false,
                    hold_started: None,
                    last_fire: None,
                    last_now: Duration::ZERO,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for RepeatButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.text_source.eval());
        let changed = next != self.cached_text;
        self.cached_text = next;
        (changed, deps)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.last_now = now;
        if !self.held {
            return (false, false);
        }
        let start = *self.hold_started.get_or_insert(now);
        if now.saturating_sub(start) >= self.delay {
            let should_fire = self
                .last_fire
                .is_none_or(|prev| now.saturating_sub(prev) >= self.interval);
            if should_fire {
                self.last_fire = Some(now);
                // Fire repeat callback with a lightweight no-op Cx when triggered from timer tick.
                if let Some(cb) = self.on_click.as_mut() {
                    let mut nl = false;
                    let mut np = false;
                    let mut cr = false;
                    let mut pa = Vec::new();
                    let mut clip = sagui_core::platform::MemoryClipboard::new();
                    let meas = sagui_core::render::ApproximateTextMeasurer;
                    let mut cx =
                        Cx::synthetic(&mut nl, &mut np, &mut cr, &mut pa, &mut clip, &meas);
                    cb(&mut cx);
                    return (true, true);
                }
            }
        }
        (false, true)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let size = f64::from(theme.typography.body.size);
        let font = label_font(self.variant);
        self.text_size = cx.measure_text_styled(&self.cached_text, size, &font);
        constraints.constrain(Size::new(
            self.text_size.width + f64::from(theme.button.padding_x) * 2.0,
            (self.text_size.height + f64::from(theme.button.padding_y) * 2.0)
                .max(f64::from(theme.button.height)),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(RING_ROOM, RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let held = if self.held {
            state | NodeFlags::PRESSED
        } else {
            state
        };
        let style = self.fade.style(cx, held, &|s| {
            let mut style = crate::button::colors(&theme, self.variant, false, s);
            if s.contains(NodeFlags::DISABLED) {
                crate::button::disable(&theme, &mut style);
            }
            style
        });
        crate::button::paint_surface(cx, bounds, &style);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, theme.button.radius);
        }
        cx.draw_text_styled(
            self.cached_text.clone(),
            Point::new(
                bounds.x0 + (bounds.width() - self.text_size.width).max(0.0) * 0.5,
                bounds.y0 + (bounds.height() - self.text_size.height) * 0.5,
            ),
            f64::from(theme.typography.body.size),
            label_font(self.variant),
            style.foreground,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                self.held = true;
                self.hold_started = Some(self.last_now);
                self.last_fire = Some(self.last_now);
                if let Some(cb) = self.on_click.as_mut() {
                    cb(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            }
            | Event::PointerLeave
            | Event::PointerCancel => {
                if self.held {
                    self.held = false;
                    self.hold_started = None;
                    self.last_fire = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(cb) = self.on_click.as_mut() {
                    cb(cx);
                }
                cx.request_paint();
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
        node.set_label(self.cached_text.clone());
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        // One press, as from a key: there is no holding through this.
        if req.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
            && let Some(cb) = self.on_click.as_mut()
        {
            cb(cx);
            cx.request_paint();
        }
    }
}

// ---------------------------------------------------------------------------
// ButtonGroup — visually joined strip of buttons/controls
// ---------------------------------------------------------------------------

pub struct ButtonGroup<C> {
    modifiers: sagui_core::tree::Modifiers,
    children: C,
    vertical: bool,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn button_group<C: ViewTuple>(children: C) -> ButtonGroup<C> {
    ButtonGroup {
        modifiers: Default::default(),
        children,
        vertical: false,
    }
}

impl<C> ButtonGroup<C> {
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
}

struct ButtonGroupWidget {
    /// Whether buttons left their outlines to the group, which then puts one
    /// line between neighbours.
    outlined: bool,
    vertical: bool,
    child_sizes: SmallVec<[Size; 8]>,
}

impl<C: ViewTuple> ButtonGroup<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: ViewTuple> View for ButtonGroup<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let (children, outlined) = crate::button::joined(|| self.children.build_all(tree));
            tree.insert_widget(
                ButtonGroupWidget {
                    outlined,
                    vertical: self.vertical,
                    child_sizes: SmallVec::new(),
                },
                children,
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ButtonGroupWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let loose = BoxConstraints::loose(constraints.max);
        let mut total_w = 0.0_f64;
        let mut total_h = 0.0_f64;
        for &c in children {
            let sz = cx.measure_child(c, loose);
            self.child_sizes.push(sz);
            if self.vertical {
                total_w = total_w.max(sz.width);
                total_h += sz.height;
            } else {
                total_w += sz.width;
                total_h = total_h.max(sz.height);
            }
        }
        let pad = self.padding(cx.theme()) * 2.0;
        constraints.constrain(Size::new(total_w + pad, total_h + pad))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pad = self.padding(cx.theme());
        let mut cursor = if self.vertical {
            bounds.y0 + pad
        } else {
            bounds.x0 + pad
        };
        for (i, &c) in children.iter().enumerate() {
            let sz = self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
            if self.vertical {
                cx.arrange_child(
                    c,
                    Rect::from_origin_size(
                        Point::new(bounds.x0 + pad, cursor),
                        Size::new((bounds.width() - pad * 2.0).max(0.0), sz.height),
                    ),
                );
                cursor += sz.height;
            } else {
                cx.arrange_child(
                    c,
                    Rect::from_origin_size(
                        Point::new(cursor, bounds.y0 + pad),
                        Size::new(sz.width, (bounds.height() - pad * 2.0).max(0.0)),
                    ),
                );
                cursor += sz.width;
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let style = crate::button::ButtonStyle {
            background: if self.outlined {
                theme.colors.surface
            } else {
                theme.colors.hover
            },
            foreground: theme.colors.text,
            border: Some(theme.colors.field),
            radius: f64::from(theme.button.radius) + self.padding(&theme),
        };
        crate::button::paint_surface(cx, bounds, &style);
        if !self.outlined {
            return;
        }
        // Dividers run between the two sides of the outline, not over them.
        let inner = bounds.inset(-1.0);
        let mut at = 0.0;
        for size in self
            .child_sizes
            .iter()
            .take(self.child_sizes.len().saturating_sub(1))
        {
            let (from, to) = if self.vertical {
                at += size.height;
                (
                    Point::new(inner.x0, bounds.y0 + at),
                    Point::new(inner.x1, bounds.y0 + at),
                )
            } else {
                at += size.width;
                (
                    Point::new(bounds.x0 + at, inner.y0),
                    Point::new(bounds.x0 + at, inner.y1),
                )
            };
            cx.draw_line(from, to, theme.colors.field, 1.0);
        }
    }
}

impl ButtonGroupWidget {
    /// Space between the group's outline and its buttons. Outlined buttons get
    /// none, so that the group is as tall as a button beside it.
    fn padding(&self, theme: &sagui_core::style::Theme) -> f64 {
        if self.outlined {
            0.0
        } else {
            f64::from(theme.metrics.gap_label) * 0.5
        }
    }
}
