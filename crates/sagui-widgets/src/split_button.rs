//! `DropDownButton` and `SplitButton` controls with attached `PopupMenu` overlays.

use crate::button::{ButtonVariant, RING_ROOM};
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{MenuItem, popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

// ---------------------------------------------------------------------------
// DropDownButton
// ---------------------------------------------------------------------------

pub struct DropDownButton {
    modifiers: sagui_core::tree::Modifiers,
    label: TextSource,
    items: Vec<MenuItem>,
}

/// Button with a trailing chevron that opens a `PopupMenu` below it on click.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn drop_down_button(label: impl IntoTextSource, items: Vec<MenuItem>) -> DropDownButton {
    DropDownButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        items,
    }
}

impl DropDownButton {}

struct DropDownButtonWidget {
    fade: crate::button::Fade,
    label_source: TextSource,
    label: String,
    items: Vec<MenuItem>,
    text_size: Size,
}

impl DropDownButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for DropDownButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                DropDownButtonWidget {
                    fade: Default::default(),
                    label_source: self.label,
                    label: String::new(),
                    items: self.items,
                    text_size: Size::ZERO,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for DropDownButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.label_source.eval();
            let changed = next != self.label;
            self.label = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.text_size = measure_label(cx, &self.label);
        let width =
            self.text_size.width + f64::from(theme.button.padding_x) * 2.0 + arrow_width(&theme);
        Size::new(width, height(&theme, self.text_size))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(RING_ROOM, RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let style = self.fade.style(cx, state, &|s| neutral(&theme, s));
        crate::button::paint_surface(cx, bounds, &style);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, theme.button.radius);
        }
        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + f64::from(theme.button.padding_x), ty),
            f64::from(theme.typography.body.size),
            style.foreground,
        );
        crate::icons::draw_chevron_down(
            cx,
            Point::new(bounds.x1 - arrow_width(&theme) * 0.5, bounds.center().y),
            chevron_ink(&theme, state),
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match event {
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                open_menu(cx, &self.items, bounds);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                open_menu(cx, &self.items, bounds);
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
        node.set_has_popup(sagui_core::accesskit::HasPopup::Menu);
        node.set_label(self.label.clone());
        node.add_action(sagui_core::accesskit::Action::Click);
        node.add_action(sagui_core::accesskit::Action::Expand);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        state: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        if !state.contains(NodeFlags::DISABLED)
            && matches!(req.action, Action::Click | Action::Expand)
        {
            open_menu(cx, &self.items, bounds);
        }
    }
}

// ---------------------------------------------------------------------------
// SplitButton
// ---------------------------------------------------------------------------

pub struct SplitButton {
    modifiers: sagui_core::tree::Modifiers,
    label: TextSource,
    on_click: Option<crate::button::ClickHandler>,
    items: Vec<MenuItem>,
}

/// Primary action button paired with a separate dropdown chevron segment.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn split_button(
    label: impl IntoTextSource,
    on_click: impl FnMut(&mut Cx<'_>) + 'static,
    items: Vec<MenuItem>,
) -> SplitButton {
    SplitButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        on_click: Some(BoxFn::new(Box::new(on_click))),
        items,
    }
}

impl SplitButton {}

struct SplitButtonWidget {
    label_source: TextSource,
    label: String,
    on_click: Option<crate::button::ClickHandler>,
    items: Vec<MenuItem>,
    text_size: Size,
    /// Width of the chevron segment in the last layout.
    arrow: f64,
    hover_arrow: bool,
    /// Of the main segment and of the arrow.
    fade: [crate::button::Fade; 2],
}

impl SplitButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for SplitButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SplitButtonWidget {
                    label_source: self.label,
                    label: String::new(),
                    on_click: self.on_click,
                    items: self.items,
                    text_size: Size::ZERO,
                    arrow: 0.0,
                    hover_arrow: false,
                    fade: Default::default(),
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl SplitButtonWidget {
    fn divider_x(&self, bounds: Rect) -> f64 {
        (bounds.x1 - self.arrow).max(bounds.x0)
    }
}

impl Widget for SplitButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.label_source.eval();
            let changed = next != self.label;
            self.label = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.text_size = measure_label(cx, &self.label);
        self.arrow = arrow_width(&theme);
        Size::new(
            self.text_size.width + f64::from(theme.button.padding_x) * 2.0 + self.arrow,
            height(&theme, self.text_size),
        )
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(RING_ROOM, RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let div_x = self.divider_x(bounds);
        // Only the segment under the pointer reacts to it.
        let held = NodeFlags::HOVERED | NodeFlags::PRESSED;
        let idle = state - held;
        let style = neutral(&theme, idle);
        crate::button::paint_surface(cx, bounds, &style);
        let segments = [
            Rect::new(bounds.x0, bounds.y0, div_x, bounds.y1),
            Rect::new(div_x, bounds.y0, bounds.x1, bounds.y1),
        ];
        for (side, segment) in segments.into_iter().enumerate() {
            let under = (side == 1) == self.hover_arrow;
            let flags = if under { state } else { idle };
            let lit = self.fade[side].style(cx, flags, &|s| neutral(&theme, s));
            if lit.background != style.background {
                cx.with_clip(segment, |cx| crate::button::paint_surface(cx, bounds, &lit));
            }
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, theme.button.radius);
        }
        let inset = f64::from(theme.metrics.gap_label);
        cx.draw_line(
            Point::new(div_x, bounds.y0 + inset),
            Point::new(div_x, bounds.y1 - inset),
            style.border.unwrap_or(theme.colors.field),
            1.0,
        );
        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + f64::from(theme.button.padding_x), ty),
            f64::from(theme.typography.body.size),
            style.foreground,
        );
        crate::icons::draw_chevron_down(
            cx,
            Point::new(div_x + self.arrow * 0.5, bounds.center().y),
            chevron_ink(&theme, state),
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match event {
            Event::PointerMove { pos, .. } => {
                let over_arrow = pos.x >= self.divider_x(bounds);
                if over_arrow != self.hover_arrow {
                    self.hover_arrow = over_arrow;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hover_arrow {
                    self.hover_arrow = false;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                if pos.x >= self.divider_x(bounds) {
                    open_menu(cx, &self.items, bounds);
                } else if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            Event::KeyDown { key: Key::Down, .. } if state.contains(NodeFlags::FOCUSED) => {
                open_menu(cx, &self.items, bounds);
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
        node.set_has_popup(sagui_core::accesskit::HasPopup::Menu);
        node.set_label(self.label.clone());
        node.add_action(sagui_core::accesskit::Action::Click);
        node.add_action(sagui_core::accesskit::Action::Expand);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        state: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        match (req.action, &mut self.on_click) {
            (Action::Click, Some(cb)) => cb(cx),
            (Action::Expand, _) => open_menu(cx, &self.items, bounds),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Shared look
// ---------------------------------------------------------------------------

fn open_menu(cx: &mut Cx<'_>, items: &[MenuItem], bounds: Rect) {
    cx.popup(popup_menu(items.to_vec()).min_width(bounds.width().max(150.0)))
        .gap(2.0)
        .open();
}

fn measure_label(cx: &mut TreeLayoutCx<'_>, label: &str) -> Size {
    let size = f64::from(cx.theme().typography.body.size);
    cx.measure_text(label, size)
}

fn height(theme: &Theme, text: Size) -> f64 {
    (text.height + f64::from(theme.button.padding_y) * 2.0).max(theme.button.height.into())
}

/// Width of the space holding the chevron.
fn arrow_width(theme: &Theme) -> f64 {
    f64::from(theme.metrics.icon_size) + f64::from(theme.metrics.gap_label) * 3.0
}

fn neutral(theme: &Theme, state: NodeFlags) -> crate::button::ButtonStyle {
    let mut style = crate::button::colors(theme, ButtonVariant::Secondary, false, state);
    if state.contains(NodeFlags::DISABLED) {
        crate::button::disable(theme, &mut style);
    }
    style
}

fn chevron_ink(theme: &Theme, state: NodeFlags) -> Color {
    if state.contains(NodeFlags::DISABLED) {
        theme.colors.disabled_text
    } else {
        theme.colors.muted
    }
}
