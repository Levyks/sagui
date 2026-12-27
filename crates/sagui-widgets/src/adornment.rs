//! Views at the start and end of a text field: icons, prefixes, suffixes, the app's
//! own controls, and the built-in clear and show buttons. They are child nodes of
//! the editor, so clicks, focus and semantics work as anywhere else. A press on a
//! decorative one bubbles to the editor.

use crate::label::{IntoTextSource, TextSource};
use crate::text_edit::Refocus;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::tree::{
    AnyView, CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;
use std::rc::Rc;

enum Item {
    View(AnyView),
    Icon(Icon),
    Text(TextSource),
}

/// What an app asked to put around the text.
#[derive(Default)]
pub(crate) struct Adornments {
    start: Vec<Item>,
    end: Vec<Item>,
}

impl Adornments {
    pub fn start(&mut self, view: AnyView) {
        self.start.push(Item::View(view));
    }
    pub fn end(&mut self, view: AnyView) {
        self.end.push(Item::View(view));
    }
    pub fn icon(&mut self, icon: Icon) {
        self.start.push(Item::Icon(icon));
    }
    pub fn prefix(&mut self, text: impl IntoTextSource) {
        self.start.push(Item::Text(text.into_text_source()));
    }
    pub fn suffix(&mut self, text: impl IntoTextSource) {
        self.end.push(Item::Text(text.into_text_source()));
    }

    /// Mounts the views, start ones first. `focused` tints the icons.
    pub fn build(
        self,
        tree: &mut UiTree,
        focused: RwSignal<bool>,
        built_in: Option<FieldButton>,
    ) -> (SmallVec<[NodeId; 8]>, Slots) {
        let mut children = SmallVec::new();
        let slots = Slots {
            start: self.start.len(),
            tight_end: built_in.is_some(),
            sizes: Vec::new(),
        };
        for item in self.start.into_iter().chain(self.end) {
            let decoration = match item {
                Item::View(view) => {
                    children.push(view.build(tree));
                    continue;
                }
                Item::Icon(icon) => Decoration::Icon(icon, focused, false),
                Item::Text(text) => Decoration::Text(text, String::new()),
            };
            children.push(tree.insert_widget(decoration, SmallVec::new()));
        }
        if let Some(button) = built_in {
            let visible = button.visible.clone();
            children.push(ViewExt::visible(button, visible).build(tree));
        }
        (children, slots)
    }
}

/// The builder methods of the fields that take adornments, given the path of
/// their [`Adornments`] in `self`.
macro_rules! adornment_methods {
    ($($around:ident).+) => {
        /// Puts a view before the text, inside the field. Views are real children:
        /// buttons and other controls take their own clicks and focus, and a
        /// press on anything else goes to the editor. Calls add up in order.
        #[inline(never)]
        pub fn start(mut self, view: impl sagui_core::tree::View + 'static) -> Self {
            self.$($around).+.start(sagui_core::tree::ViewExt::boxed(view));
            self
        }
        /// Like [`start`](Self::start), after the text.
        #[inline(never)]
        pub fn end(mut self, view: impl sagui_core::tree::View + 'static) -> Self {
            self.$($around).+.end(sagui_core::tree::ViewExt::boxed(view));
            self
        }
        /// A decorative icon before the text, accented while the field has focus.
        #[inline(never)]
        pub fn icon(mut self, icon: sagui_core::render::Icon) -> Self {
            self.$($around).+.icon(icon);
            self
        }
        /// Muted text before the value, such as a currency symbol.
        #[inline(never)]
        pub fn prefix(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.$($around).+.prefix(text);
            self
        }
        /// Muted text after the value, such as a unit.
        #[inline(never)]
        pub fn suffix(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.$($around).+.suffix(text);
            self
        }
    };
}
pub(crate) use adornment_methods;

/// Where the children of a field go: `start` of them before the text, the rest after.
#[derive(Default)]
pub(crate) struct Slots {
    start: usize,
    /// The last child is a button, which sits close to the edge.
    tight_end: bool,
    sizes: Vec<Size>,
}

impl Slots {
    /// Measures the children and returns the width taken at each side, padding
    /// included. A side without children takes nothing.
    pub fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        max: Size,
    ) -> (f64, f64) {
        let theme = cx.theme();
        let padding = f64::from(theme.input.padding_x);
        let tight = f64::from(theme.metrics.gap_label);
        let gap = tight * 2.0;
        self.sizes.clear();
        let (mut left, mut right) = (0.0, 0.0);
        for (index, &child) in children.iter().enumerate() {
            let size = if cx.participates(child) {
                cx.measure_child(child, BoxConstraints::loose(max))
            } else {
                Size::ZERO
            };
            self.sizes.push(size);
            if size.width > 0.0 {
                let side = if index < self.start {
                    &mut left
                } else {
                    &mut right
                };
                *side += size.width + gap;
            }
        }
        let end_padding = if self.tight_end && self.sizes.last().is_some_and(|s| s.width > 0.0) {
            tight
        } else {
            padding
        };
        (
            if left > 0.0 { left + padding } else { 0.0 },
            if right > 0.0 {
                right + end_padding
            } else {
                0.0
            },
        )
    }

    /// Places the children in `bounds`. `after_text` is extra room kept at the right.
    pub fn arrange(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        bounds: Rect,
        after_text: f64,
    ) {
        let theme = cx.theme();
        let padding = f64::from(theme.input.padding_x);
        let tight = f64::from(theme.metrics.gap_label);
        let gap = tight * 2.0;
        let middle = bounds.center().y;
        let place = |cx: &mut TreeLayoutCx<'_>, index: usize, x: f64| {
            let size = self.sizes[index];
            let height = size.height.min(bounds.height());
            let y = middle - height * 0.5;
            cx.arrange_child(children[index], Rect::new(x, y, x + size.width, y + height));
        };
        let mut x = bounds.x0 + padding;
        for (index, size) in self.sizes.iter().enumerate().take(self.start) {
            place(cx, index, x);
            if size.width > 0.0 {
                x += size.width + gap;
            }
        }
        let last_visible = self.sizes.last().is_some_and(|s| s.width > 0.0);
        let end_padding = if self.tight_end && last_visible {
            tight
        } else {
            padding
        };
        let mut x = bounds.x1 - end_padding - after_text;
        for index in (self.start..self.sizes.len()).rev() {
            x -= self.sizes[index].width;
            place(cx, index, x);
            if self.sizes[index].width > 0.0 {
                x -= gap;
            }
        }
    }
}

/// An icon or a short text that only decorates the field.
enum Decoration {
    Icon(Icon, RwSignal<bool>, bool),
    Text(TextSource, String),
}

impl Widget for Decoration {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| match self {
            Self::Icon(_, focus, on) => {
                let next = focus.get();
                std::mem::replace(on, next) != next
            }
            Self::Text(source, shown) => {
                let next = source.eval();
                let changed = *shown != next;
                *shown = next;
                changed
            }
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        constraints.constrain(match self {
            Self::Icon(..) => {
                let side = f64::from(theme.metrics.icon_size);
                Size::new(side, side)
            }
            Self::Text(_, text) => {
                let size = f64::from(theme.typography.body.size);
                cx.measure_text(text, size)
            }
        })
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let disabled = state.contains(NodeFlags::DISABLED);
        let muted = if disabled {
            theme.colors.disabled_text
        } else {
            theme.colors.muted
        };
        match self {
            Self::Icon(icon, _, focused) => {
                let color = if *focused && !disabled {
                    theme.colors.accent_ink
                } else {
                    muted
                };
                cx.draw_icon(*icon, bounds, color);
            }
            Self::Text(_, text) => {
                let size = f64::from(theme.typography.body.size);
                cx.draw_text(text.clone(), bounds.origin(), size, muted);
            }
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        match self {
            Self::Icon(..) => None,
            Self::Text(_, text) => {
                let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
                node.set_value(text.clone());
                Some(node)
            }
        }
    }
}

/// What a [`FieldButton`] shows.
#[derive(Clone, Copy)]
pub(crate) enum ButtonFace {
    /// The clear cross.
    Clear,
    /// "Show" or "Hide", following the flag.
    Reveal(RwSignal<bool>),
}

/// The built-in button inside a field. A press leaves the focus on the editor.
/// Show/Hide is also a tab stop; Clear is not.
pub(crate) struct FieldButton {
    face: ButtonFace,
    visible: ReactiveProp<bool>,
    press: BoxFn<dyn Fn()>,
    /// Makes the button a tab stop.
    pub refocus: Option<Rc<Refocus>>,
}

impl FieldButton {
    pub fn new(face: ButtonFace, press: impl Fn() + 'static) -> Self {
        Self {
            face,
            visible: ReactiveProp::Static(true),
            press: BoxFn::new(Box::new(press)),
            refocus: None,
        }
    }
    #[inline(never)]
    pub fn shown_when(mut self, visible: impl IntoReactive<bool>) -> Self {
        self.visible = visible.into_reactive();
        self
    }
}

impl View for FieldButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            FieldButtonWidget {
                locale: tree.localization().clone(),
                button: self,
                revealed: false,
                text_width: 0.0,
            },
            SmallVec::new(),
        )
    }
}

struct FieldButtonWidget {
    locale: Localization,
    button: FieldButton,
    revealed: bool,
    /// Width of the word on show.
    text_width: f64,
}

impl FieldButtonWidget {
    fn name(&self) -> &str {
        self.locale.message(match self.button.face {
            ButtonFace::Clear => Message::ClearText,
            ButtonFace::Reveal(_) if self.revealed => Message::PasswordHide,
            ButtonFace::Reveal(_) => Message::PasswordShow,
        })
    }
}

impl Widget for FieldButtonWidget {
    fn semantic_leaf(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
    }
    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }
    fn initial_flags(&self) -> NodeFlags {
        if self.button.refocus.is_some() {
            NodeFlags::FOCUSABLE
        } else {
            NodeFlags::empty()
        }
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| match self.button.face {
            ButtonFace::Clear => false,
            ButtonFace::Reveal(flag) => {
                let next = flag.get();
                std::mem::replace(&mut self.revealed, next) != next
            }
        })
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let inset = f64::from(theme.metrics.gap_label);
        let height = f64::from(theme.input.height) - inset * 2.0;
        let size = f64::from(theme.typography.caption.size);
        let width = match self.button.face {
            ButtonFace::Clear => height,
            // Wide enough for either word, so the text does not move.
            ButtonFace::Reveal(_) => [Message::PasswordShow, Message::PasswordHide]
                .into_iter()
                .map(|key| cx.measure_text(self.locale.message(key), size).width + inset * 2.0)
                .fold(height, f64::max),
        };
        self.text_width = cx.measure_text(self.name(), size).width;
        constraints.constrain(Size::new(width, height))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let c = theme.colors;
        let radius = theme.input.radius;
        let text = theme.typography.caption;
        let icon = f64::from(theme.metrics.icon_size);
        let disabled = state.contains(NodeFlags::DISABLED);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                crate::chrome::rounded(bounds, radius),
                c.focus_ring,
                f64::from(theme.button.focus_width),
            );
        }
        if state.contains(NodeFlags::PRESSED) {
            cx.fill_rounded_rect(crate::chrome::rounded(bounds, radius), c.pressed);
        } else if state.contains(NodeFlags::HOVERED) {
            cx.fill_rounded_rect(crate::chrome::rounded(bounds, radius), c.hover);
        }
        match self.button.face {
            ButtonFace::Clear => {
                let ink = if disabled { c.disabled_text } else { c.muted };
                crate::icons::draw_close_x(cx, bounds.center(), icon * 0.25, ink);
            }
            ButtonFace::Reveal(_) => {
                let size = f64::from(text.size);
                let ink = if disabled {
                    c.disabled_text
                } else {
                    c.accent_ink
                };
                let origin = Point::new(
                    bounds.center().x - self.text_width * 0.5,
                    bounds.center().y - size * 0.66,
                );
                cx.draw_text(self.name().to_owned(), origin, size, ink);
            }
        }
    }
    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                modifiers,
            } if modifiers.is_empty() && state.contains(NodeFlags::FOCUSED) => {
                (self.button.press)();
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                if let Some(refocus) = &self.button.refocus {
                    refocus.back.set(Some(!refocus.just_left.get()));
                    cx.focus(refocus.editor.get());
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if bounds.contains(pos) {
                    (self.button.press)();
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
        node.set_label(self.name().to_owned());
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
        if req.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
        {
            (self.button.press)();
            cx.request_paint();
        }
    }
}
