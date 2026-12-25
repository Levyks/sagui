//! [`dialog`]: a modal layer inside the window.

use crate::label::{IntoTextSource, TextSource, label};
use crate::scroll::scroll_viewer;
use crate::stack::vstack;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Cx, Dismiss, NodeFlags, PopupFocus, PopupHandle, PopupOptions, TreeLayoutCx, UiTree, View,
    ViewTuple, Widget,
};
use smallvec::{SmallVec, smallvec};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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

/// A modal dialog inside the window. Made by [`dialog`], which has an example.
pub struct Dialog<V> {
    open: Binding<bool>,
    /// Lives as long as the scope that declared the dialog, and so `open`.
    alive: RwSignal<()>,
    content: Rc<dyn Fn() -> V>,
    title: Option<TextSource>,
    width: Option<f64>,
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
        width: None,
        handlers: Handlers::default(),
    }
}

impl<V> Dialog<V> {
    /// Shown above the content and used as the dialog's accessible name.
    pub fn title(mut self, title: impl IntoTextSource) -> Self {
        self.title = Some(title.into_text_source());
        self
    }

    /// The width of the dialog's surface. Default 360 at the comfortable density,
    /// less in a narrower window.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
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
    width: Option<f64>,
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
            let heading = self.title.clone().map(|t| label(t).heading());
            let metrics = tree.theme().metrics;
            let column = vstack((heading, Built(body)))
                .spacing(f64::from(metrics.gap_section))
                .padding(Insets::uniform(metrics.window_padding.into()));
            // The column's padding is wider than a scrollbar, which goes in it: a
            // tall dialog keeps the same room on both sides.
            let scroll = scroll_viewer(column).overlay_scrollbars(true).build(tree);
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
    width: Option<f64>,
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
        let theme = cx.theme();
        // Space kept between the dialog and the window edge.
        let edge = f64::from(theme.floating.padding) * 3.0;
        let width = self
            .width
            .unwrap_or_else(|| f64::from(theme.metrics.control_height) * 11.25)
            .min((window.width - 2.0 * edge).max(0.0));
        let height = (window.height - 2.0 * edge).max(0.0);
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
        cx.fill_rect(bounds, cx.theme().colors.scrim);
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

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::chrome::SHADOW, crate::chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        crate::chrome::floating(cx, bounds);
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

/// The footer of a dialog: `buttons` in a row against the trailing edge, the main one
/// last. Where they do not fit side by side they stack.
///
/// ```ignore
/// // A confirmation of something that cannot be undone.
/// dialog(open, move || {
///     vstack((
///         label("The device and its history are removed."),
///         dialog_buttons((
///             button("Cancel").on_click(move || open.set(false)),
///             button("Remove").danger().on_click(move || remove()),
///         )),
///     ))
///     .gap(16)
/// })
/// .title("Remove device?")
/// ```
pub fn dialog_buttons<T: ViewTuple>(buttons: T) -> DialogButtons<T> {
    DialogButtons {
        modifiers: Default::default(),
        buttons,
    }
}

/// The view made by [`dialog_buttons`].
pub struct DialogButtons<T> {
    modifiers: sagui_core::tree::Modifiers,
    buttons: T,
}

impl<T: ViewTuple> DialogButtons<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<T: ViewTuple> View for DialogButtons<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let children = self.buttons.build_all(tree);
        let id = tree.insert_widget(
            ButtonRow {
                sizes: SmallVec::new(),
                stacked: false,
            },
            children,
        );
        modifiers.apply(tree, id)
    }
}

struct ButtonRow {
    sizes: SmallVec<[Size; 3]>,
    stacked: bool,
}

impl Widget for ButtonRow {
    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let gap = f64::from(cx.theme().metrics.gap_label) * 2.0;
        self.sizes.clear();
        for &child in children {
            self.sizes
                .push(cx.measure_child(child, BoxConstraints::loose(c.max)));
        }
        let gaps = gap * self.sizes.len().saturating_sub(1) as f64;
        let side_by_side = self.sizes.iter().map(|s| s.width).sum::<f64>() + gaps;
        self.stacked = side_by_side > c.max.width;
        let (width, height) = if self.stacked {
            (
                self.sizes.iter().map(|s| s.width).fold(0.0, f64::max),
                self.sizes.iter().map(|s| s.height).sum::<f64>() + gaps,
            )
        } else {
            (
                side_by_side,
                self.sizes.iter().map(|s| s.height).fold(0.0, f64::max),
            )
        };
        let width = if c.max.width.is_finite() {
            c.max.width
        } else {
            width
        };
        c.constrain(Size::new(width, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let gap = f64::from(cx.theme().metrics.gap_label) * 2.0;
        // Laid out from the trailing edge, so the last button ends the row.
        let (mut right, mut bottom) = (bounds.x1, bounds.y1);
        for (&child, &size) in children.iter().zip(&self.sizes).rev() {
            let rect = Rect::new(right - size.width, bottom - size.height, right, bottom);
            cx.arrange_child(child, rect);
            if self.stacked {
                bottom -= size.height + gap;
            } else {
                right -= size.width + gap;
            }
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}
