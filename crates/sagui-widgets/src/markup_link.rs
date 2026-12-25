//! A link of a `markup_text_block`: a node over the pieces of its run, which the
//! block draws. Only `Run::link` refers to this, so an application without links
//! does not carry it.

use std::cell::RefCell;
use std::rc::Rc;

use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, Widget};
use smallvec::SmallVec;

use crate::button::ClickHandler;

/// What the block tells the node of one link.
#[derive(Default)]
pub(crate) struct LinkPlace {
    pub(crate) name: RefCell<String>,
    pub(crate) on_click: RefCell<Option<Rc<RefCell<ClickHandler>>>>,
    /// The pieces drawn, one for each line, from the node's own corner, which is
    /// that of the first one. Later lines may start to the left of it.
    pub(crate) pieces: RefCell<Vec<Rect>>,
}

/// The link of a run.
pub(crate) struct Link {
    pub(crate) on_click: Rc<RefCell<ClickHandler>>,
    pub(crate) mount: fn(&mut UiTree, Rc<LinkPlace>) -> NodeId,
}

impl Link {
    pub(crate) fn new(on_click: ClickHandler) -> Self {
        Self {
            on_click: Rc::new(RefCell::new(on_click)),
            mount: |tree, place| {
                tree.mount(|tree| tree.insert_widget(LinkWidget(place), SmallVec::new()))
            },
        }
    }
}

struct LinkWidget(Rc<LinkPlace>);

impl LinkWidget {
    fn covers(&self, bounds: Rect, pos: Point) -> bool {
        let local = pos - bounds.origin().to_vec2();
        self.0.pieces.borrow().iter().any(|p| p.contains(local))
    }

    fn follow(&self, cx: &mut Cx<'_>) {
        let on_click = self.0.on_click.borrow().clone();
        // A link which follows itself again from its own handler does nothing.
        if let Some(on_click) = on_click
            && let Ok(mut on_click) = on_click.try_borrow_mut()
        {
            on_click(cx);
            cx.request_paint();
        }
    }
}

impl Widget for LinkWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    // The node is on the first line; the words of every line are the link.
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn hit_test_overlay(&self, bounds: Rect, position: Point) -> bool {
        self.covers(bounds, position)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.min
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        let origin = bounds.origin().to_vec2();
        self.0
            .pieces
            .borrow()
            .iter()
            .fold(bounds, |all, piece| all.union(*piece + origin))
            .inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let radius = cx.theme().row.radius;
            for piece in self.0.pieces.borrow().iter() {
                crate::chrome::focus_ring(cx, *piece + bounds.origin().to_vec2(), radius);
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
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.covers(bounds, pos) => Propagation::Stop,
            // Only what was pressed hears of the release.
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.covers(bounds, pos) => {
                self.follow(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.follow(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Link);
        node.set_label(self.0.name.borrow().trim().to_owned());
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
            self.follow(cx);
        }
    }
}
