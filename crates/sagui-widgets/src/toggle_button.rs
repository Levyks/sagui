//! Latched [`ToggleButton`] control.

use crate::button::{ButtonStyle, ButtonVariant, RING_ROOM};
use crate::form::InputOptions;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};

pub struct ToggleButton {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    checked: Binding<bool>,
    options: InputOptions<bool>,
    icon: Option<Icon>,
}

/// Push button that latches between pressed (checked) and unpressed states.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn toggle_button(text: impl IntoTextSource, checked: impl Bind<bool>) -> ToggleButton {
    ToggleButton {
        modifiers: Default::default(),
        text: text.into_text_source(),
        checked: checked.bind(),
        options: Default::default(),
        icon: None,
    }
}

struct ToggleButtonWidget {
    fade: crate::button::Fade,
    text_source: TextSource,
    text: String,
    checked: Binding<bool>,
    cached_checked: bool,
    layout_changed: bool,
    text_size: Size,
    icon: Option<Icon>,
}

impl ToggleButton {
    /// A picture before the text, as on a [`button`](crate::button()). The name
    /// stays the text.
    ///
    /// ```
    /// use sagui_core::{reactive::signal, render::Icon};
    /// use sagui_widgets::toggle_button;
    /// fn live(pause: Icon) {
    ///     let view = toggle_button("Live", signal(true)).icon(pause);
    /// }
    /// ```
    #[inline(never)]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
    crate::form::input_methods!(bool);
}
impl View for ToggleButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let checked = self.checked.clone();
        let view = ToggleButtonWidget {
            fade: Default::default(),
            text_source: self.text,
            text: String::new(),
            checked: self.checked,
            cached_checked: false,
            layout_changed: false,
            text_size: Size::ZERO,
            icon: self.icon,
        };
        let id = self.options.insert(tree, checked, view);
        modifiers.apply(tree, id)
    }
}

/// A neutral button that takes the selection look while checked: a tinted fill,
/// accent ink and an accent outline.
fn colors(theme: &Theme, checked: bool, state: NodeFlags) -> ButtonStyle {
    let mut style = crate::button::colors(theme, ButtonVariant::Secondary, false, state);
    if state.contains(NodeFlags::DISABLED) {
        crate::button::disable(theme, &mut style);
        if checked {
            style.background = theme.colors.disabled_fill;
            style.border = Some(theme.colors.field);
        }
    } else if checked {
        style.background = theme.colors.selection;
        style.foreground = theme.colors.accent_ink;
        style.border = Some(theme.colors.accent);
    }
    style
}

impl ToggleButtonWidget {
    /// What the icon and the space after it take.
    fn icon_room(&self, theme: &Theme) -> f64 {
        self.icon.map_or(0., |_| {
            f64::from(theme.metrics.icon_size + theme.metrics.gap_label)
        })
    }

    fn flip(&mut self, cx: &mut Cx<'_>) {
        self.checked.update(|v| *v = !*v);
        cx.request_paint();
    }
}

impl Widget for ToggleButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_text = self.text_source.eval();
            self.layout_changed = next_text != self.text;
            self.text = next_text;
            let next = self.checked.get();
            let state_changed = next != self.cached_checked;
            self.cached_checked = next;
            self.layout_changed || state_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.text_size = cx.measure_text(&self.text, f64::from(theme.typography.body.size));
        constraints.constrain(Size::new(
            self.text_size.width + self.icon_room(&theme) + f64::from(theme.button.padding_x) * 2.0,
            (self.text_size.height + f64::from(theme.button.padding_y) * 2.0)
                .max(theme.button.height.into()),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(RING_ROOM, RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let style = self
            .fade
            .style(cx, state, &|s| colors(&theme, self.cached_checked, s));
        crate::button::paint_surface(cx, bounds, &style);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, theme.button.radius);
        }
        let room = self.icon_room(&theme);
        let left = bounds.x0 + (bounds.width() - self.text_size.width - room) * 0.5;
        if let Some(icon) = self.icon {
            let side = f64::from(theme.metrics.icon_size);
            let top = bounds.center().y - side * 0.5;
            cx.draw_icon(
                icon,
                Rect::new(left, top, left + side, top + side),
                style.foreground,
            );
        }
        cx.draw_text(
            self.text.clone(),
            Point::new(
                left + room,
                bounds.y0 + (bounds.height() - self.text_size.height) * 0.5,
            ),
            f64::from(theme.typography.body.size),
            style.foreground,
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
        match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.flip(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.flip(cx);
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
        node.set_label(self.text.clone());
        node.set_toggled(self.cached_checked.into());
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
        if !state.contains(NodeFlags::DISABLED)
            && req.action == sagui_core::accesskit::Action::Click
        {
            self.flip(cx);
        }
    }
}
