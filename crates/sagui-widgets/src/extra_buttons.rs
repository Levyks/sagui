//! Additional button controls: [`RepeatButton`] and [`ButtonGroup`].

use crate::button::{ButtonVariant, RING_ROOM};
use crate::label::{IntoTextSource, TextSource};
use crate::table::tip::Tip;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{
    ChildClip, CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget,
};
use smallvec::SmallVec;
use std::rc::Rc;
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
    #[inline(never)]
    pub fn on_click(self, mut handler: impl FnMut() + 'static) -> Self {
        self.on_click_with(move |_| handler())
    }

    #[inline(never)]
    pub fn on_click_with(mut self, f: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.on_click = Some(BoxFn::new(Box::new(f)));
        self
    }

    /// The main button look. A repeat button is neutral without it.
    #[inline(never)]
    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }

    #[inline(never)]
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    #[inline(never)]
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

pub struct ButtonGroup {
    modifiers: sagui_core::tree::Modifiers,
    children: Vec<sagui_core::tree::AnyView>,
    vertical: bool,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn button_group<C: ViewTuple>(children: C) -> ButtonGroup {
    ButtonGroup {
        modifiers: Default::default(),
        children: children.into_children(),
        vertical: false,
    }
}

impl ButtonGroup {
    #[inline(never)]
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
    /// Where the children are.
    children: SmallVec<[NodeId; 8]>,
    arranged: SmallVec<[Rect; 8]>,
    buttons: Vec<Rc<crate::button::Slot>>,
    /// How much narrower the group is than it can be.
    unfit: f64,
    /// The whole text of a cut button.
    tip: Tip,
    /// Written by the tip when its wait is over.
    waker: RwSignal<u64>,
}

impl ButtonGroup {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ButtonGroup {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let (children, outlined, buttons) =
                crate::button::joined(|| sagui_core::tree::build_children(self.children, tree));
            for slot in &buttons {
                crate::button::cuts_its_name(slot);
            }
            let waker = signal(0_u64);
            tree.insert_widget(
                ButtonGroupWidget {
                    outlined,
                    vertical: self.vertical,
                    child_sizes: SmallVec::new(),
                    children: children.clone(),
                    arranged: SmallVec::new(),
                    buttons,
                    unfit: 0.0,
                    tip: Tip::new(move || waker.update(|n| *n += 1)),
                    waker,
                },
                children,
            )
        };
        self.modifiers.apply(tree, id)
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
            // A button says what it would like; the group decides what it gets.
            let room = if !self.vertical && self.slot(c).is_some() {
                BoxConstraints::loose(Size::new(f64::INFINITY, constraints.max.height))
            } else {
                loose
            };
            let sz = cx.measure_child(c, room);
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
        let (width, height) = (
            (bounds.width() - pad * 2.0).max(0.0),
            (bounds.height() - pad * 2.0).max(0.0),
        );
        let sizes: SmallVec<[Size; 8]> = (0..children.len())
            .map(|i| self.child_sizes.get(i).copied().unwrap_or(Size::ZERO))
            .collect();
        // What a child is spared of, and the least it can be. Only a button
        // gives way.
        let limits: SmallVec<[(f64, f64); 8]> = children
            .iter()
            .zip(&sizes)
            .map(|(&c, size)| match self.slot(c) {
                // One that is hidden still has the limits it had before.
                Some(slot) if slot.floor.get() > 0.0 && cx.participates(c) => {
                    (slot.spare.get(), slot.floor.get())
                }
                _ => (0.0, size.width),
            })
            .collect();
        let widths = if self.vertical {
            let least = limits.iter().map(|l| l.1).fold(0.0, f64::max);
            self.unfit = (least - width).max(0.0);
            vec![width.max(least); children.len()]
        } else {
            let natural: Vec<f64> = sizes.iter().map(|s| s.width).collect();
            let tight: Vec<f64> = natural.iter().zip(&limits).map(|(n, l)| n - l.0).collect();
            let floor: Vec<f64> = limits.iter().map(|l| l.1).collect();
            let (widths, unfit) = crate::fit::squeeze(&natural, &tight, &floor, width);
            self.unfit = unfit;
            widths
        };
        let mut cursor = Point::new(bounds.x0 + pad, bounds.y0 + pad);
        self.arranged.clear();
        for ((&c, size), width) in children.iter().zip(sizes).zip(widths) {
            let size = if self.vertical {
                Size::new(width, size.height)
            } else {
                Size::new(width, height)
            };
            let rect = Rect::from_origin_size(cursor, size);
            cx.arrange_child(c, rect);
            self.arranged.push(rect);
            if self.vertical {
                cursor.y += size.height;
            } else {
                cursor.x += size.width;
            }
        }
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
        (self.unfit > 0.5).then(|| ChildClip::rect(bounds))
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((), read) = reactive::track_reads(|| {
            self.waker.get();
        });
        (false, read)
    }

    fn has_pending_change(&self) -> bool {
        self.tip.is_due()
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PendingChange => {
                self.tip.open(cx);
                return Propagation::Stop;
            }
            Event::PointerMove { pos, .. } => {
                let found = self
                    .arranged
                    .iter()
                    .position(|r| r.contains(pos))
                    .and_then(|i| {
                        let cut = self.slot(*self.children.get(i)?)?.cut.borrow().clone()?;
                        Some(((None, i), cut, self.arranged[i]))
                    });
                self.tip.over(cx, found);
            }
            Event::PointerLeave | Event::PointerDown { .. } | Event::KeyDown { .. } => {
                self.tip.hide(cx);
            }
            _ => {}
        }
        Propagation::Continue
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
        // None after the last button, nor for a hidden one.
        let shown = |rect: &&Rect| rect.area() > 0.0;
        let between = self.arranged.iter().filter(shown).count().saturating_sub(1);
        for rect in self.arranged.iter().filter(shown).take(between) {
            let (from, to) = if self.vertical {
                (Point::new(inner.x0, rect.y1), Point::new(inner.x1, rect.y1))
            } else if rect.x1 < bounds.x1 {
                (Point::new(rect.x1, inner.y0), Point::new(rect.x1, inner.y1))
            } else {
                continue;
            };
            cx.draw_line(from, to, theme.colors.field, 1.0);
        }
    }
}

impl ButtonGroupWidget {
    fn slot(&self, node: NodeId) -> Option<&crate::button::Slot> {
        let slot = self.buttons.iter().find(|s| s.node.get() == Some(node));
        slot.map(|slot| &**slot)
    }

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
