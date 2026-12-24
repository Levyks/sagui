//! [`dialog`]: a modal layer inside the window.

use crate::label::{IntoTextSource, TextSource, label};
use crate::scroll::scroll_viewer;
use crate::stack::vstack;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::FontWeight;
use sagui_core::tree::{
    Cx, Dismiss, NodeFlags, PopupFocus, PopupHandle, PopupOptions, TreeLayoutCx, UiTree, View,
    Widget,
};
use smallvec::{SmallVec, smallvec};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// TODO(theme.scrim)
const SCRIM: Color = Color::rgba(0, 0, 0, 110);
/// Space kept between the dialog and the window edge.
const EDGE: f64 = 12.0;

type Action = Rc<RefCell<dyn FnMut(&mut Cx<'_>)>>;
type Guard = Rc<RefCell<dyn FnMut() -> bool>>;

thread_local! {
    /// Set while dialog content builds; holds the title a message box offers.
    static BUILDING: Cell<bool> = const { Cell::new(false) };
    static OFFERED: RefCell<Option<TextSource>> = const { RefCell::new(None) };
}

/// Called by views that draw their own card: inside a dialog they must not, and
/// their title names it. Returns whether a dialog is being built.
pub(crate) fn name_dialog(title: &TextSource) -> bool {
    let inside = BUILDING.get();
    if inside {
        OFFERED.with_borrow_mut(|t| t.get_or_insert_with(|| title.clone()).clone());
    }
    inside
}

#[derive(Clone, Default)]
struct Handlers {
    guard: Option<Guard>,
    default_action: Option<Action>,
    cancel: Option<Action>,
}

pub struct Dialog<V> {
    open: Binding<bool>,
    /// Lives as long as the scope that declared the dialog, and so `open`.
    alive: RwSignal<()>,
    content: Rc<dyn Fn() -> V>,
    title: Option<TextSource>,
    width: f64,
    handlers: Handlers,
}

/// A modal dialog inside the window, shown while `open` is true.
///
/// The rest of the window is dimmed and out of reach of the pointer, the keyboard and
/// accessibility. Focus moves to the first control inside, Tab stays inside, and focus
/// goes back where it was on close. Escape closes it, after
/// [`on_close_request`](Dialog::on_close_request) agrees; a press on the dimmed area
/// does nothing. The content is built each time the dialog opens and scrolls when the
/// window is too small for it.
///
/// The dialog takes no space where it is placed, and closes if that place is hidden.
///
/// ```ignore
/// dialog(open, move || button("Done").on_click(move || open.set(false)))
///     .title("Settings")
/// ```
pub fn dialog<V: View + 'static>(
    open: impl Bind<bool>,
    content: impl Fn() -> V + 'static,
) -> Dialog<V> {
    Dialog {
        open: open.bind(),
        alive: signal(()),
        content: Rc::new(content),
        title: None,
        width: 360.0,
        handlers: Handlers::default(),
    }
}

impl<V> Dialog<V> {
    /// Shown above the content and used as the dialog's accessible name.
    pub fn title(mut self, title: impl IntoTextSource) -> Self {
        self.title = Some(title.into_text_source());
        self
    }

    /// The width of the dialog's surface. Default 360, less in a narrower window.
    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    /// Asked when the user presses Escape. Return `false` to stay open, for example
    /// to confirm that unsaved changes may be lost. Closing by setting `open` to false
    /// does not ask.
    pub fn on_close_request(mut self, guard: impl FnMut() -> bool + 'static) -> Self {
        self.handlers.guard = Some(Rc::new(RefCell::new(guard)));
        self
    }

    /// Runs when Enter is pressed and the focused control does not use it. It closes
    /// the dialog only if it sets `open` to false.
    pub fn default_action(mut self, action: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.handlers.default_action = Some(Rc::new(RefCell::new(action)));
        self
    }

    /// Runs when Escape closes the dialog.
    pub fn cancel(mut self, action: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.handlers.cancel = Some(Rc::new(RefCell::new(action)));
        self
    }
}

impl<V: View + 'static> View for Dialog<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            Host {
                dialog: self,
                cached_open: false,
                handle: None,
            },
            SmallVec::new(),
        )
    }
}

/// Sits where the dialog was declared and opens its overlay.
struct Host<V> {
    dialog: Dialog<V>,
    cached_open: bool,
    handle: Option<PopupHandle>,
}

impl<V: View + 'static> Widget for Host<V> {
    fn is_collapsed(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.dialog.open.get());
        let changed = next != self.cached_open;
        self.cached_open = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !self.cached_open {
            tree.close_popup_for(self_id);
            return false;
        }
        if self.handle.is_some_and(|h| tree.is_popup_open(h)) {
            return false;
        }
        let (open, alive) = (self.dialog.open.clone(), self.dialog.alive);
        let options = PopupOptions::new()
            // Closed by anything else, such as its place being hidden.
            .on_close(move |_| {
                if alive.is_alive() && open.get() {
                    open.set(false);
                }
            })
            .modal()
            .fill_window()
            .focus(PopupFocus::MoveInside)
            .dismiss(Dismiss::Manual);
        let content = Content {
            open: self.dialog.open.clone(),
            content: self.dialog.content.clone(),
            title: self.dialog.title.clone(),
            width: self.dialog.width,
            handlers: self.dialog.handlers.clone(),
        };
        self.handle = Some(tree.show_popup(Some(self_id), Point::ORIGIN, options, content));
        true
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::ZERO)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

struct Content<V> {
    open: Binding<bool>,
    content: Rc<dyn Fn() -> V>,
    title: Option<TextSource>,
    width: f64,
    handlers: Handlers,
}

struct Built(NodeId);
impl View for Built {
    fn build(self, _: &mut UiTree) -> NodeId {
        self.0
    }
}

impl<V: View> View for Content<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let outer = BUILDING.replace(true);
            let outer_offer = OFFERED.take();
            let body = (self.content)().build(tree);
            BUILDING.set(outer);
            let offered = OFFERED.replace(outer_offer);
            let heading = self
                .title
                .clone()
                .map(|t| label(t).font_weight(FontWeight::Semibold).font_size(15.0));
            let column = vstack((heading, Built(body)))
                .spacing(14.0)
                .padding(Insets::uniform(18.0));
            let scroll = scroll_viewer(column).build(tree);
            let surface = tree.insert_widget(
                Surface {
                    title: self.title.or(offered),
                },
                smallvec![scroll],
            );
            tree.insert_widget(
                Backdrop {
                    open: self.open,
                    width: self.width,
                    handlers: self.handlers,
                    surface: Rect::ZERO,
                },
                smallvec![surface],
            )
        })
    }
}

/// The dimmed window behind the dialog, and the keys the dialog answers.
struct Backdrop {
    open: Binding<bool>,
    width: f64,
    handlers: Handlers,
    surface: Rect,
}

impl Widget for Backdrop {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let window = c.max;
        let width = self.width.min((window.width - 2.0 * EDGE).max(0.0));
        let height = (window.height - 2.0 * EDGE).max(0.0);
        let size = cx.measure_child(
            children[0],
            BoxConstraints::new(Size::new(width, 0.0), Size::new(width, height)),
        );
        self.surface = Rect::from_origin_size(Point::ORIGIN, size);
        window
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let size = self.surface.size();
        let origin = Point::new(
            bounds.x0 + ((bounds.width() - size.width) * 0.5).max(0.0),
            bounds.y0 + ((bounds.height() - size.height) * 0.5).max(0.0),
        );
        cx.arrange_child(children[0], Rect::from_origin_size(origin, size));
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.fill_rect(bounds, SCRIM);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let Event::KeyDown { key, modifiers } = *event else {
            return Propagation::Continue;
        };
        match key {
            Key::Escape => {
                let allowed = self
                    .handlers
                    .guard
                    .as_ref()
                    .is_none_or(|guard| (guard.borrow_mut())());
                if allowed {
                    if let Some(cancel) = &self.handlers.cancel {
                        (cancel.borrow_mut())(cx);
                    }
                    self.open.set(false);
                }
                Propagation::Stop
            }
            Key::Enter if modifiers.is_empty() => match &self.handlers.default_action {
                Some(action) => {
                    (action.borrow_mut())(cx);
                    Propagation::Stop
                }
                None => Propagation::Continue,
            },
            _ => Propagation::Continue,
        }
    }
}

struct Surface {
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    title: Option<TextSource>,
}

impl Widget for Surface {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        cx.measure_child(children[0], c)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let shape = RoundedRect::from_rect(bounds, 8.0);
        cx.fill_rounded_rect(shape, theme.surface_bg);
        cx.stroke_rounded_rect(shape, theme.border, 1.0);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::Dialog);
        node.set_modal();
        if let Some(title) = &self.title {
            node.set_label(title.eval());
        }
        Some(node)
    }
}
