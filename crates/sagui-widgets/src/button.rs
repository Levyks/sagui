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

pub struct Button {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    text_key: Option<Message>,
    font_size: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    corner_radius: ReactiveProp<f64>,
    disabled: Option<ReactiveProp<bool>>,
    on_click: Option<ClickHandler>,
}

/// Creates a focusable, clickable `Button` (activates via left-click, Enter, or Space).
pub fn button(text: impl IntoTextSource) -> Button {
    Button {
        modifiers: Default::default(),
        text: text.into_text_source(),
        text_key: None,
        font_size: CONTROL_FONT_SIZE.into_reactive(),
        padding: Insets::new(16.0, CONTROL_PADDING_Y, 16.0, CONTROL_PADDING_Y).into_reactive(),
        corner_radius: 6.0.into_reactive(),
        disabled: None,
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
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive();
        self
    }

    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    pub fn corner_radius(mut self, radius: impl IntoReactive<f64>) -> Self {
        self.corner_radius = radius.into_reactive();
        self
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Some(disabled.into_reactive());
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
            let disabled = self.disabled.take();
            let view = ButtonWidget {
                source: self,
                text,
                font_size: CONTROL_FONT_SIZE,
                padding: Insets::ZERO,
                corner_radius: 6.0,
                layout_changed: false,
                text_size: Size::ZERO,
            };
            match disabled {
                Some(disabled) => view.disabled_when(disabled).build(tree),
                None => view.build(tree),
            }
        };
        modifiers.apply(tree, id)
    }
}

impl View for ButtonWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for ButtonWidget {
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
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.text, self.font_size);
        // Height from the font's line box (not the label's glyphs) so every button with
        // the same font has the same height as `text_box` / `combo_box`.
        self.text_size.height = cx.measure_text("Ag", self.font_size).height;
        // MewUI contract: a leaf control never reports a desired size larger than the
        // constraints it was offered; painting clips the text to the arranged bounds
        // so the control can never ink outside them.
        constraints.constrain(Size::new(
            self.text_size.width + self.padding.x_value(),
            self.text_size.height + self.padding.y_value(),
        ))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let bg = if state.contains(NodeFlags::DISABLED) {
            theme.muted_text
        } else if state.contains(NodeFlags::PRESSED) {
            theme.accent_pressed
        } else if state.contains(NodeFlags::HOVERED) {
            theme.accent_hover
        } else {
            theme.accent
        };

        let rounded = RoundedRect::from_rect(bounds, self.corner_radius);
        cx.fill_rounded_rect(rounded, bg);
        cx.stroke_rounded_rect(rounded, theme.accent_pressed, 1.0);

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let focus_rect =
                RoundedRect::from_rect(bounds.inflate(2.0, 2.0), self.corner_radius + 2.0);
            cx.stroke_rounded_rect(focus_rect, theme.focus_ring, 2.0);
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
                theme.accent_text,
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
