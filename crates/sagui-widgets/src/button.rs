use crate::label::{IntoTextSource, TextSource};
use crate::metrics::{CONTROL_FONT_SIZE, CONTROL_PADDING_Y};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;

pub(crate) type ClickHandler = Box<dyn FnMut(&mut Cx<'_>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Secondary,
    Primary,
    Quiet,
    Link,
}
#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    pub background: sagui_core::color::Color,
    pub foreground: sagui_core::color::Color,
    pub border: Option<sagui_core::color::Color>,
    pub radius: f64,
}
type ButtonPainter = Box<dyn Fn(ButtonStyle, &sagui_core::style::Theme, NodeFlags) -> ButtonStyle>;

pub struct Button {
    variant: ButtonVariant,
    destructive: bool,
    style: Option<ButtonPainter>,
    content: Option<sagui_core::tree::AnyView>,
    action: Option<sagui_core::command::UiAction>,

    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    text_key: Option<Message>,
    font_size: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    corner_radius: ReactiveProp<f64>,
    theme_radius: bool,

    on_click: Option<ClickHandler>,
}

/// Creates a focusable, clickable `Button` (activates via left-click, Enter, or Space).
pub fn button(source: impl IntoButton) -> Button {
    source.into_button()
}

pub trait IntoButton {
    fn into_button(self) -> Button;
}
impl<T: IntoTextSource> IntoButton for T {
    fn into_button(self) -> Button {
        plain(self)
    }
}
impl IntoButton for sagui_core::command::UiAction {
    fn into_button(self) -> Button {
        let mut button = plain(move || self.label())
            .enabled(move || self.is_enabled())
            .on_click(move || {
                self.invoke();
            });
        button.action = Some(self);
        if let Some(icon) = self.icon_text() {
            button = button.content(
                crate::hstack((
                    crate::label(icon),
                    crate::label(move || self.label()).font_size(14),
                ))
                .gap(6),
            );
        }
        button
    }
}
fn plain(text: impl IntoTextSource) -> Button {
    Button {
        variant: ButtonVariant::Secondary,
        style: None,
        content: None,
        action: None,
        destructive: false,
        modifiers: Default::default(),
        text: text.into_text_source(),
        text_key: None,
        font_size: CONTROL_FONT_SIZE.into_reactive(),
        padding: Insets::new(16.0, CONTROL_PADDING_Y, 16.0, CONTROL_PADDING_Y).into_reactive(),
        corner_radius: 6.0.into_reactive(),
        theme_radius: true,

        on_click: None,
    }
}

/// Creates a button whose label follows a message in the tree's active locale.
pub fn localized_button(message: Message) -> Button {
    Button {
        modifiers: Default::default(),
        text_key: Some(message),
        ..button("")
    }
}

impl Button {
    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }
    pub fn secondary(mut self) -> Self {
        self.variant = ButtonVariant::Secondary;
        self
    }
    pub fn quiet(mut self) -> Self {
        self.variant = ButtonVariant::Quiet;
        self
    }
    pub fn link(mut self) -> Self {
        self.variant = ButtonVariant::Link;
        self
    }
    pub fn danger(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Adjusts the look. `f` receives the style the theme and variant give in
    /// the current state and returns the one to paint, so
    /// `.style(|s, _, _| ButtonStyle { radius: 0.0, ..s })` changes one value.
    /// Disabled buttons still get the disabled colours on top.
    pub fn style(
        mut self,
        f: impl Fn(ButtonStyle, &sagui_core::style::Theme, NodeFlags) -> ButtonStyle + 'static,
    ) -> Self {
        self.style = Some(Box::new(f));
        self
    }
    /// The button label remains its accessible name. Content is decorative.
    pub fn content(mut self, view: impl View + 'static) -> Self {
        self.content = Some(view.boxed());
        self
    }
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive();
        self
    }

    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    pub fn corner_radius(mut self, radius: impl IntoReactive<f64>) -> Self {
        self.theme_radius = false;
        self.corner_radius = radius.into_reactive();
        self
    }

    pub fn on_click(self, mut handler: impl FnMut() + 'static) -> Self {
        self.on_click_with(move |_| handler())
    }

    pub fn on_click_with(mut self, handler: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

struct ButtonWidget {
    source: Button,
    custom_content: bool,
    text: String,
    font_size: f64,
    padding: Insets,
    corner_radius: f64,
    layout_changed: bool,
    text_size: Size,
}

impl Button {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Button {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let text = match self.text_key {
                Some(key) => tree.localization().message(key).to_owned(),
                None => String::new(),
            };
            let action = self.action;
            let mut children = SmallVec::new();
            if let Some(content) = self.content.take() {
                children.push(content.build(tree));
            }
            let view = ButtonWidget {
                source: self,
                custom_content: !children.is_empty(),
                text,
                font_size: CONTROL_FONT_SIZE,
                padding: Insets::ZERO,
                corner_radius: 6.0,
                layout_changed: false,
                text_size: Size::ZERO,
            };
            let id = tree.insert_widget(view, children);
            if let Some(action) = action {
                tree.bind_action(id, action);
            }
            id
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ButtonWidget {
    fn semantic_leaf(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(key) = self.source.text_key {
            localization.message(key).clone_into(&mut self.text);
        }
    }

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
            let mut text_changed = false;
            if self.source.text_key.is_none() {
                let text = self.source.text.eval();
                text_changed = self.text != text;
                self.text = text;
            }
            self.layout_changed = text_changed
                | self.source.font_size.update(&mut self.font_size)
                | self.source.padding.update(&mut self.padding);
            self.layout_changed | self.source.corner_radius.update(&mut self.corner_radius)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.text, self.font_size);
        // Height from the font's line box (not the label's glyphs) so every button with
        // the same font has the same height as `text_box` / `combo_box`.
        self.text_size.height = cx.measure_text("Ag", self.font_size).height;
        if let Some(&child) = children.first() {
            self.text_size = cx.measure_child(
                child,
                BoxConstraints::loose(Size::new(
                    (constraints.max.width - self.padding.x_value()).max(0.),
                    (constraints.max.height - self.padding.y_value()).max(0.),
                )),
            );
        }
        // MewUI contract: a leaf control never reports a desired size larger than the
        // constraints it was offered; painting clips the text to the arranged bounds
        // so the control can never ink outside them.
        constraints.constrain(Size::new(
            self.text_size.width + self.padding.x_value(),
            (self.text_size.height + self.padding.y_value())
                .max(f64::from(cx.theme().button.height)),
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], b: Rect) {
        if let Some(&child) = children.first() {
            let size = self.text_size;
            cx.arrange_child(child, Rect::from_center_size(b.center(), size));
        }
    }
    fn child_clip(&self, b: Rect, _: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(b))
    }
    fn hit_test_overlay(&self, b: Rect, p: Point) -> bool {
        b.contains(p)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        use sagui_core::{color::Color, style::Theme};
        let theme = cx.theme();
        let down = state.contains(NodeFlags::PRESSED);
        let hover = state.contains(NodeFlags::HOVERED);
        let mut style = ButtonStyle {
            background: Color::TRANSPARENT,
            foreground: theme.colors.text,
            border: None,
            radius: if self.source.theme_radius {
                f64::from(theme.button.radius)
            } else {
                self.corner_radius
            },
        };
        let accent = if self.source.destructive {
            theme.colors.danger
        } else {
            theme.colors.accent_ink
        };
        match self.source.variant {
            ButtonVariant::Primary => {
                style.background = if self.source.destructive {
                    theme.colors.danger
                } else if down {
                    theme.colors.primary_pressed
                } else if hover {
                    theme.colors.primary_hover
                } else {
                    theme.colors.primary
                };
                style.foreground = if self.source.destructive {
                    Theme::foreground_on(theme.colors.danger)
                } else {
                    theme.colors.on_primary
                };
            }
            ButtonVariant::Secondary | ButtonVariant::Quiet => {
                if self.source.variant == ButtonVariant::Secondary {
                    style.border = Some(theme.colors.field);
                    style.background = theme.colors.surface;
                }
                if down {
                    style.background = theme.colors.field;
                } else if hover {
                    style.background = theme.colors.hover;
                }
                if self.source.destructive {
                    style.foreground = accent;
                }
            }
            ButtonVariant::Link => style.foreground = accent,
        }
        if let Some(custom) = &self.source.style {
            style = custom(style, theme, state);
        }
        if state.contains(NodeFlags::DISABLED) {
            style.foreground = theme.colors.muted;
            style.border = None;
            if style.background.a != 0 {
                style.background = theme.colors.disabled_fill;
            }
        }
        let rounded = RoundedRect::from_rect(bounds, style.radius);
        if style.background.a > 0 {
            cx.fill_rounded_rect(rounded, style.background);
        }
        if let Some(stroke) = style.border {
            cx.stroke_rounded_rect(rounded, stroke, 1.);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let focus_rect =
                RoundedRect::from_rect(bounds.inflate(2.0, 2.0), self.corner_radius + 2.0);
            cx.stroke_rounded_rect(focus_rect, theme.colors.focus_ring, 2.0);
        }

        if self.custom_content {
            return;
        }
        // When arranged narrower than the text desires, clip so the control never
        // inks outside its own rect (paint/hit-test agreement — only what is visible
        // is clickable). The clip is conditional to avoid command bloat when text fits.
        let paint_text = |cx: &mut PaintCx<'_>| {
            let text_x = bounds.x0 + (bounds.width() - self.text_size.width).max(0.0) * 0.5;
            let text_y = bounds.y0 + (bounds.height() - self.text_size.height).max(0.0) * 0.5;
            cx.draw_text(
                self.text.clone(),
                Point::new(text_x, text_y),
                self.font_size,
                style.foreground,
            );
        };
        if self.text_size.width > bounds.width() || self.text_size.height > bounds.height() {
            cx.with_clip(bounds, paint_text);
        } else {
            paint_text(cx);
        }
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
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                if let Some(handler) = &mut self.source.on_click {
                    handler(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(handler) = &mut self.source.on_click {
                    handler(cx);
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
        node.set_label(self.text.clone());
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
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::Click {
            if let Some(handler) = &mut self.source.on_click {
                handler(cx);
            }
            cx.request_paint();
        }
    }
}
