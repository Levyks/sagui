//! The small button with a drawn mark that composed widgets put in a corner:
//! close, copy, back.

use crate::chrome;
use crate::label::TextSource;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, Widget};

/// Draws the mark in the middle of the button, for the theme's icon size.
pub(crate) type Mark = fn(&mut PaintCx<'_>, Point, f64, Color);

#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
pub(crate) struct IconPress {
    mark: Mark,
    message: Message,
    /// Said after the message, to tell buttons of the same kind apart.
    of: Option<TextSource>,
    name: String,
    word: String,
    /// Announced after a press, and its word.
    done: Option<(Message, String)>,
    /// The mark shows only while this is true, or the button is in use.
    reveal: Option<RwSignal<bool>>,
    press: BoxFn<dyn FnMut(&mut Cx<'_>)>,
}

impl IconPress {
    pub(crate) fn new(
        message: Message,
        mark: Mark,
        press: impl FnMut(&mut Cx<'_>) + 'static,
    ) -> Self {
        Self {
            mark,
            message,
            of: None,
            name: String::new(),
            word: String::new(),
            done: None,
            reveal: None,
            press: BoxFn::new(Box::new(press)),
        }
    }

    pub(crate) fn of(mut self, text: TextSource) -> Self {
        self.of = Some(text);
        self
    }

    pub(crate) fn revealed_by(mut self, shown: RwSignal<bool>) -> Self {
        self.reveal = Some(shown);
        self
    }

    /// Announces `message` after each press.
    pub(crate) fn then_say(mut self, message: Message) -> Self {
        self.done = Some((message, String::new()));
        self
    }

    fn run(&mut self, cx: &mut Cx<'_>) {
        (self.press)(cx);
        if let Some((_, said)) = &self.done {
            cx.announce(said.clone());
        }
    }

    fn rename(&mut self) -> bool {
        let next = match &self.of {
            Some(of) => format!("{}: {}", self.word, of.eval()),
            None => self.word.clone(),
        };
        let changed = next != self.name;
        self.name = next;
        changed
    }
}

impl Widget for IconPress {
    fn debug_name(&self) -> &'static str {
        "icon_press"
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.word = localization.message(self.message).to_string();
        if let Some((message, said)) = &mut self.done {
            *said = localization.message(*message).to_string();
        }
        self.rename();
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| self.rename())
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let side = f64::from(cx.theme().metrics.control_height);
        constraints.constrain(Size::new(side, side))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        // A finger cannot hover, so where controls are sized for it the mark stays.
        let shown = self.reveal.is_none_or(|shown| shown.get())
            || state.intersects(NodeFlags::HOVERED | NodeFlags::FOCUSED | NodeFlags::PRESSED)
            || theme.metrics.control_height >= 40.0;
        if state.intersects(NodeFlags::HOVERED | NodeFlags::PRESSED) {
            let fill = if state.contains(NodeFlags::PRESSED) {
                theme.colors.pressed
            } else {
                theme.colors.hover
            };
            cx.fill_rounded_rect(chrome::rounded(bounds, theme.button.radius), fill);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, bounds, theme.button.radius);
        }
        if shown {
            let size = f64::from(theme.metrics.icon_size);
            (self.mark)(cx, bounds.center(), size, theme.colors.muted);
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
                button: MouseButton::Left,
                ..
            } => {
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.run(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                modifiers,
            } if modifiers.is_empty() && state.contains(NodeFlags::FOCUSED) => {
                self.run(cx);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Button);
        node.set_label(self.name.clone());
        node.add_action(Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        state: NodeFlags,
    ) {
        if request.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
        {
            self.run(cx);
        }
    }
}
