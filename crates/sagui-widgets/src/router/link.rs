//! A link to a route.

use super::Router;
use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// The view made by [`link`].
pub struct Link<R: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    router: Router<R>,
    route: R,
}

/// Text that goes to `route` when clicked, or with Enter. It looks like a link and
/// screen readers announce one.
///
/// In a browser, with `App::routes`, a click with Ctrl (Command on a Mac) or with
/// the middle button opens the page in a new tab.
///
/// ```
/// use sagui_widgets::{link, router};
/// let router = router("home");
/// let view = link("All servers", router, "servers");
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn link<R: Clone + PartialEq + 'static>(
    text: impl IntoTextSource,
    router: Router<R>,
    route: R,
) -> Link<R> {
    Link {
        modifiers: Default::default(),
        text: text.into_text_source(),
        router,
        route,
    }
}

impl<R: Clone + PartialEq + 'static> Link<R> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<R: Clone + PartialEq + 'static> View for Link<R> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            LinkWidget {
                text: self.text,
                shown: String::new(),
                size: Size::ZERO,
                router: self.router,
                route: self.route,
                pressed: None,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

struct LinkWidget<R: 'static> {
    text: TextSource,
    shown: String,
    /// Of the text.
    size: Size,
    router: Router<R>,
    route: R,
    pressed: Option<MouseButton>,
}

impl<R: Clone + PartialEq + 'static> LinkWidget<R> {
    /// Where the words are, in a node that may be larger.
    fn words(&self, bounds: Rect) -> Rect {
        let width = self.size.width.min(bounds.width());
        let height = self.size.height.min(bounds.height());
        let top = bounds.y0 + (bounds.height() - height) / 2.0;
        Rect::new(bounds.x0, top, bounds.x0 + width, top + height)
    }

    fn follow(&self, beside: bool) {
        if !(beside && self.router.open_beside(&self.route)) {
            self.router.go(self.route.clone());
        }
    }
}

fn command(modifiers: Modifiers) -> bool {
    modifiers.intersects(Modifiers::CTRL | Modifiers::META)
}

impl<R: Clone + PartialEq + 'static> Widget for LinkWidget<R> {
    fn debug_name(&self) -> &'static str {
        "link"
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn hit_test_overlay(&self, bounds: Rect, position: Point) -> bool {
        self.words(bounds).contains(position)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (text, deps) = reactive::track_reads(|| self.text.eval());
        let changed = text != self.shown;
        self.shown = text;
        (changed, deps)
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        let style = cx.theme().typography.body;
        self.size = chrome::measure(cx, &self.shown, style);
        c.constrain(self.size)
    }

    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: Rect) {}

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let words = self.words(bounds);
        let style = theme.typography.body;
        let ink = if state.contains(NodeFlags::DISABLED) {
            theme.colors.disabled_text
        } else {
            theme.colors.accent
        };
        let middle = words.center().y;
        let line = (middle + f64::from(style.size) * 0.55).min(words.y1) - 0.5;
        cx.with_clip(words.inflate(1.0, 1.0), |cx| {
            chrome::text(cx, self.shown.clone(), words.x0, middle, style, ink);
            cx.draw_line(
                Point::new(words.x0, line),
                Point::new(words.x1, line),
                ink,
                1.0,
            );
        });
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, words.inflate(2.0, 1.0), theme.row.radius);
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
                button: button @ (MouseButton::Left | MouseButton::Middle),
                ..
            } if self.words(bounds).contains(pos) => self.pressed = Some(button),
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } if self.pressed == Some(button) => {
                self.pressed = None;
                if self.words(bounds).contains(pos) {
                    self.follow(button == MouseButton::Middle || command(modifiers));
                }
            }
            Event::PointerCancel if self.pressed.is_some() => self.pressed = None,
            Event::KeyDown {
                key: Key::Enter,
                modifiers,
            } if state.contains(NodeFlags::FOCUSED)
                && (modifiers.is_empty() || command(modifiers)) =>
            {
                self.follow(command(modifiers));
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Link);
        node.set_label(self.shown.clone());
        node.add_action(Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        state: NodeFlags,
    ) {
        if !state.contains(NodeFlags::DISABLED)
            && request.action == sagui_core::accesskit::Action::Click
        {
            self.follow(false);
        }
    }
}
